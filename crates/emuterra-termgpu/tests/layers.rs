//! The chrome's **layers**: a floating thing is drawn over the window it floats
//! above, and over it **completely**.
//!
//! ## The defect this file exists for
//!
//! The renderer used to draw a frame in three batches — every **rectangle**,
//! then every **icon**, then every **label** — so a panel's rectangle was drawn
//! *before* the window's labels, and the words of the toolbar and the sidebar
//! came back **through** the panel.
//!
//! ## Why the **CPU** path
//!
//! Because a claim about pixels needs pixels, and the CPU renderer needs **no
//! GPU**: the test runs on a machine with no adapter at all, which is the
//! machine the fallback exists for. The GPU path draws the same order — one
//! batch of rectangles, one of icons and one of labels, per layer — and
//! `tests/software.rs` compares the two paths against each other.
//!
//! ## The mutation
//!
//! Draw every layer's labels **after** every layer's rectangles — the old
//! order — and the first test goes red: the base layer's words are back on
//! top of the overlay's plate.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, FaceId, Faces, Label, Rect};
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};

/// The face the chrome's labels are drawn with.
fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

/// The metrics — the same object both renderers are handed.
fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings_and_font(&Settings::default(), &face())
}

/// The window's size in pixels.
const W: u32 = 320;
const H: u32 = 96;

/// The base layer's label: bright, and **under** the overlay.
const LABEL_COLOUR: [f32; 4] = [0.95, 0.95, 0.95, 1.0];

/// The overlay's plate: a colour nothing else in the frame uses, so a pixel
/// that is not this colour inside the plate is a pixel something else drew.
const OVERLAY_COLOUR: [f32; 4] = [0.60, 0.10, 0.10, 1.0];

/// Where the base label's ink is: the rectangle the overlay covers.
///
/// The label is at `y = 20` and the line box is the label's own height, so the
/// ink is between `y = 20` and `y = 36`; the plate covers from `10` to `50`,
/// which is over the ink and over some space around it.
const PLATE: (f32, f32, f32, f32) = (0.0, 10.0, W as f32, 40.0);

/// The chrome of the test: a label in the base layer, and — when asked for —
/// an overlay layer whose plate covers it.
fn chrome(m: &RenderMetrics, overlay: bool) -> Chrome {
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 2);
    c.size = (W as f32, H as f32);
    c.origin = (0.0, 0.0);
    c.font_px = m.cell_height;
    // The **base** layer's label.
    c.labels.push(Label::new(
        10.0,
        20.0,
        "MMMM",
        LABEL_COLOUR,
        FaceId::UI,
        13.0,
    ));
    if overlay {
        // A **new layer**, and the plate in it.
        c.push_layer();
        c.rects.push(Rect::solid(
            PLATE.0,
            PLATE.1,
            PLATE.2,
            PLATE.3,
            OVERLAY_COLOUR,
        ));
    }
    c
}

/// The frame, on the CPU path.
fn render(m: &RenderMetrics, chrome: &Chrome) -> emuterra_termgpu::software::Framebuffer {
    let renderer = SoftwareRenderer::new(*m, Faces::single(face()));
    let snap = emuterra_termcore::Snapshot::of(&emuterra_termcore::Grid::new(20, 2));
    let frame = SoftwareFrame {
        size: (W, H),
        origin: chrome.origin,
        background: m.background,
        // **No caret**: the caret would be a second thing drawn in the plate's
        // area, and this file is about the plate and the words under it.
        cursor_rects: &[],
    };
    renderer.render_window(&snap, &frame, chrome)
}

/// The pixels of the plate's rectangle, as `[u8; 4]`.
fn plate_pixels(fb: &emuterra_termgpu::software::Framebuffer) -> Vec<[u8; 4]> {
    let (x, y, w, h) = PLATE;
    let mut out = Vec::new();
    for py in y as u32..(y + h) as u32 {
        for px in x as u32..(x + w) as u32 {
            out.push(fb.pixel(px, py).expect("inside the framebuffer"));
        }
    }
    out
}

/// The base layer's words are **under** the overlay's plate.
///
/// The claim is about a **difference**, not a brightness: every pixel of the
/// plate must be the plate's own colour, and the base layer's label is bright
/// white — so a pixel of the plate that is not the plate's colour is a pixel
/// the label drew, which is the defect.
#[test]
fn an_overlay_covers_the_words_under_it() {
    let m = metrics();
    let fb = render(&m, &chrome(&m, true));
    let plate = emuterra_termgpu::software::Framebuffer::bytes_of(OVERLAY_COLOUR);
    let pixels = plate_pixels(&fb);
    let wrong = pixels.iter().filter(|p| **p != plate).count();
    assert_eq!(
        wrong,
        0,
        "{} of {} pixels inside the overlay's plate are not the plate's colour: \
         the words under it came back through it",
        wrong,
        pixels.len()
    );
}

/// The control: without the overlay, the label's ink **is** on the screen.
///
/// Without this the first test could pass for the wrong reason — a label that
/// was never drawn at all would leave the plate the only thing in the frame.
#[test]
fn the_words_under_the_overlay_are_there_to_cover() {
    let m = metrics();
    let fb = render(&m, &chrome(&m, false));
    let background = emuterra_termgpu::software::Framebuffer::bytes_of(m.background);
    let lit = plate_pixels(&fb)
        .iter()
        .filter(|p| **p != background)
        .count();
    assert!(
        lit > 0,
        "the base layer's label drew nothing at all: the overlay's plate had \
         nothing to cover"
    );
}

/// The base layer's label is in the **base** layer and the plate is in the
/// **overlay** layer — the structure the renderer reads.
///
/// The pixel test above is the claim about what a person sees; this one is the
/// claim about what the description says, and it is what makes the mutation
/// above meaningful: a renderer that ignored the layers would draw the plate
/// and the words in one batch and the pixels would come out wrong.
#[test]
fn the_plate_is_in_a_layer_of_its_own() {
    let m = metrics();
    let c = chrome(&m, true);
    let layers = c.layers();
    assert_eq!(
        layers.len(),
        2,
        "a chrome with one overlay has two layers: the base and the overlay"
    );
    // The label is the base layer's, and the plate is the overlay's.
    assert_eq!(layers[0].labels, 0..1, "the label is in the base layer");
    assert!(
        layers[0].rects.is_empty(),
        "the base layer of this fixture has no rectangles at all"
    );
    assert_eq!(layers[1].rects, 0..1, "the plate is in the overlay layer");
    assert!(
        layers[1].labels.is_empty(),
        "the overlay has no words of its own in this fixture"
    );
}
