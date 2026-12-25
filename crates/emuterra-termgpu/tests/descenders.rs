//! A cell is as tall as the face's **whole line**, so `g y p q` never reach the
//! next row (or overshoot a reverse-video background) by the 2-3 px the old `size × 1.13`
//! cell allowed. CPU path; the GPU path reads the same `RenderMetrics::glyph_px` and
//! `cell_height`.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::{cell_origin, RenderMetrics};
use emuterra_termgpu::pipeline::{Chrome, Faces};
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};

const FACES: [(&str, &[u8]); 3] = [
    (
        "Cascadia Mono",
        include_bytes!("../../../assets/fonts/CascadiaMono-Regular.ttf"),
    ),
    (
        "DejaVu Sans Mono",
        include_bytes!("../../../assets/fonts/DejaVuSansMono.ttf"),
    ),
    (
        "JetBrains Mono",
        include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
    ),
];

/// The cell holds the face's ascent, descent and line gap at the glyph size, rounded up.
#[test]
fn the_cell_height_holds_the_faces_whole_line() {
    for (name, bytes) in FACES {
        let font = load_font(bytes).expect("the face loads");
        let m = RenderMetrics::from_settings_and_font(&Settings::default(), &font);
        let line = font
            .horizontal_line_metrics(m.glyph_px())
            .expect("the face has line metrics");
        let whole = line.ascent - line.descent + line.line_gap;
        assert!(
            m.cell_height + 0.01 >= whole,
            "{name}: the cell ({}) is shorter than the face's line ({whole}) at {} px",
            m.cell_height,
            m.glyph_px()
        );
        assert!(
            m.cell_height < whole + 1.0,
            "{name}: the cell ({}) is more than a pixel taller than the line ({whole})",
            m.cell_height
        );
        // A zoom and a scale keep the rule.
        for pt in [9.0, 13.0, 24.0] {
            let z = m.with_font_pt(pt).with_scale(1.5);
            let line = font.horizontal_line_metrics(z.glyph_px()).unwrap();
            assert!(
                z.cell_height + 0.01 >= line.ascent - line.descent + line.line_gap,
                "{name} at {pt} pt: the cell is shorter than the line"
            );
        }
    }
}

/// `gypq` on row 0 leaves **no ink** on row 1: the descenders end inside their own cell.
#[test]
fn descenders_stay_inside_their_cell() {
    for (name, bytes) in FACES {
        let font = load_font(bytes).expect("the face loads");
        let m = RenderMetrics::from_settings_and_font(&Settings::default(), &font);
        let (cols, rows) = (8u16, 2u16);
        let mut chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, cols, rows);
        chrome.origin = (0.0, 0.0);
        let (w, h) = (
            (m.cell_width * f32::from(cols)).ceil() as u32,
            (m.cell_height * f32::from(rows)).ceil() as u32,
        );
        chrome.size = (w as f32, h as f32);
        let mut t = emuterra_termcore::Terminal::new(cols, rows);
        t.advance(b"gypq,;Q|");
        let snap = t.snapshot();
        let renderer = SoftwareRenderer::new(m, Faces::single(font.clone()));
        let frame = SoftwareFrame {
            size: (w, h),
            origin: chrome.origin,
            background: m.background,
            cursor_rects: &[],
        };
        let fb = renderer.render_window(&snap, &frame, &chrome);
        let bg = Framebuffer::bytes_of(m.background);
        let (_, y1) = cell_origin(0, 1, &m, chrome.origin);
        let mut ink_in_row0 = false;
        for y in 0..h {
            for x in 0..w {
                let lit = fb.pixel(x, y).is_some_and(|p| p != bg);
                if lit && (y as f32) < y1 {
                    ink_in_row0 = true;
                }
                // The cursor sits in column 8 of row 0 only when the grid is wider; here it
                // is on row 0, so row 1 must be untouched.
                assert!(
                    !(lit && (y as f32) >= y1),
                    "{name}: a glyph's ink reached row 1 at ({x}, {y}), row 1 starts at {y1}"
                );
            }
        }
        assert!(ink_in_row0, "{name}: nothing was drawn on row 0");
    }
}
