//! A character the terminal face lacks is drawn from the fallback chain, not as
//! the face's `.notdef` box.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, Faces, GridDraw};
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::Fallback;

const DEJAVU: &[u8] = include_bytes!("../../../assets/fonts/DejaVuSansMono.ttf");
const JETBRAINS: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf");

fn terminal_face() -> fontdue::Font {
    load_font(include_bytes!("../../../assets/fonts/mono-test.ttf")).expect("test font loads")
}

fn faces_with(fallback: Fallback) -> Faces {
    let mut faces = Faces::single(terminal_face());
    faces.fallback = fallback;
    faces
}

/// The pixels of a one-cell frame showing `text`.
fn render(text: &str, fallback: Fallback) -> (Vec<u8>, usize) {
    let face = terminal_face();
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &face);
    let renderer = SoftwareRenderer::new(m, faces_with(fallback));
    let mut grid = emuterra_termcore::Grid::new(4, 1);
    for c in text.chars() {
        grid.print(c);
    }
    let snap = emuterra_termcore::Snapshot::of(&grid);
    let draws = [GridDraw::plain(&snap, (0.0, 0.0))];
    let frame = SoftwareFrame {
        size: (4 * m.cell_width as u32, m.cell_height as u32),
        origin: (0.0, 0.0),
        background: m.background,
        cursor_rects: &[],
    };
    let chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, 4, 1);
    let fb = renderer.render_window_grids(&draws, &frame, &chrome);
    let bg = Framebuffer::bytes_of(m.background);
    let mut px = Vec::new();
    let mut lit = 0;
    for y in 0..fb.height {
        for x in 0..fb.width {
            let p = fb.pixel(x, y).unwrap();
            if p != bg {
                lit += 1;
            }
            px.extend_from_slice(&p);
        }
    }
    (px, lit)
}

fn chain() -> Fallback {
    let f = |b: &[u8]| load_font(b).unwrap();
    Fallback::from_fonts(vec![f(JETBRAINS), f(DEJAVU)])
}

#[test]
fn the_heavy_check_mark_is_no_longer_notdef() {
    let (without, _) = render("\u{2714}", Fallback::none());
    let (with, lit) = render("\u{2714}", chain());
    assert_ne!(without, with, "U+2714 is still the face's .notdef");
    assert!(lit > 0, "the fallback tick left no ink");
}

#[test]
fn braille_is_drawn_without_any_face() {
    let (without, _) = render("\u{2801}", Fallback::none());
    let (_, lit) = render("\u{2801}\u{2803}\u{2807}", Fallback::none());
    assert!(lit > 0, "braille left no ink");
    let (one, one_lit) = render("\u{2801}", Fallback::none());
    assert_eq!(without, one);
    assert!(lit > one_lit, "three braille cells draw more than one");
}

#[test]
fn a_blank_braille_cell_draws_nothing() {
    let (_, lit) = render("\u{2800}", Fallback::none());
    assert_eq!(lit, 0);
}

#[test]
fn the_fallback_faces_are_read_only_when_a_glyph_is_missing() {
    let loads = Arc::new(AtomicUsize::new(0));
    let counter = loads.clone();
    let fallback = Fallback::lazy(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        vec![DEJAVU.to_vec()]
    });
    // Building the renderer and drawing text the face has reads nothing.
    let (_, lit) = render("AB", fallback.clone());
    assert!(lit > 0);
    assert_eq!(
        loads.load(Ordering::SeqCst),
        0,
        "loaded without a missing glyph"
    );
    assert!(!fallback.is_loaded());
    // The first missing glyph loads it, once.
    render("\u{2714}\u{2714}", fallback.clone());
    render("\u{2714}", fallback.clone());
    assert_eq!(loads.load(Ordering::SeqCst), 1);
}

#[test]
fn the_bundled_face_covers_check_marks_and_box_drawing() {
    let jb = load_font(JETBRAINS).unwrap();
    for c in ['\u{2713}', '\u{2717}', '\u{2500}'] {
        assert_ne!(jb.lookup_glyph_index(c), 0, "{c:?}");
    }
    let dv = load_font(DEJAVU).unwrap();
    assert_ne!(dv.lookup_glyph_index('\u{2714}'), 0);
}
