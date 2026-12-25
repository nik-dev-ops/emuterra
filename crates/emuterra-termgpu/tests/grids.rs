//! **Any number of grids in one frame** — the split list the quad needs.
//!
//! ## Why this file exists
//!
//! The window used to fall back to the one-grid renderer for three or four
//! panes: the renderer's inner loop was already a list, but the only public
//! doors were one grid and two, so a 2×2 quad drew one pane and left the other
//! three showing whatever the surface held. The doors this test covers are the
//! list ones (`render_chrome_grids` on the GPU, `render_window_grids` here);
//! the window's own draw asks them for every split of two or more panes.
//!
//! The test is the **software** renderer because it needs no display and no
//! adapter, and it asks the question a person would: every pane's cells left
//! ink in its own corner. The UI-level `split_clip.rs` asks the sharper cell
//! question — which cell rectangles the drawer hands over — with the window's
//! own clipped drawings.

use emuterra_session::Settings;
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, Faces, GridDraw};
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};

fn face() -> fontdue::Font {
    load_font(include_bytes!("../../../assets/fonts/mono-test.ttf"))
        .expect("the bundled test font loads")
}

/// Four grids, one per quadrant, every one with text in it.
#[test]
fn four_grids_are_all_painted_in_one_frame() {
    let face = face();
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &face);
    let renderer = SoftwareRenderer::new(m, Faces::single(face));

    let text = ["AAAA", "BBBB", "CCCC", "DDDD"];
    let snapshots: Vec<emuterra_termcore::Snapshot> = text
        .iter()
        .map(|word| {
            let mut grid = emuterra_termcore::Grid::new(8, 2);
            for c in word.chars() {
                grid.print(c);
            }
            emuterra_termcore::Snapshot::of(&grid)
        })
        .collect();
    let origins = [(4.0f32, 4.0f32), (104.0, 4.0), (4.0, 54.0), (104.0, 54.0)];
    let draws: Vec<GridDraw<'_>> = snapshots
        .iter()
        .zip(origins)
        .map(|(snapshot, at)| GridDraw::plain(snapshot, at))
        .collect();

    let frame = SoftwareFrame {
        size: (200, 100),
        origin: (0.0, 0.0),
        background: m.background,
        cursor_rects: &[],
    };
    let chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, 8, 2);
    let fb = renderer.render_window_grids(&draws, &frame, &chrome);

    let background = Framebuffer::bytes_of(m.background);
    for (index, (x, y)) in origins.iter().enumerate() {
        let mut lit = 0usize;
        let right = x + 8.0 * m.cell_width;
        let bottom = y + 2.0 * m.cell_height;
        for py in *y as u32..bottom as u32 {
            for px in *x as u32..right as u32 {
                if fb.pixel(px, py) != Some(background) {
                    lit += 1;
                }
            }
        }
        assert!(
            lit > 0,
            "pane {index} at ({x}, {y}) left no ink: the quad drew fewer than four grids"
        );
    }
}

/// An empty list is a frame with nothing in it, not a panic.
#[test]
fn an_empty_grid_list_draws_the_background_and_nothing_else() {
    let face = face();
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &face);
    let renderer = SoftwareRenderer::new(m, Faces::single(face));
    let frame = SoftwareFrame {
        size: (32, 32),
        origin: (0.0, 0.0),
        background: m.background,
        cursor_rects: &[],
    };
    let chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, 1, 1);
    let fb = renderer.render_window_grids(&[], &frame, &chrome);
    assert_eq!(
        fb.lit_pixels(Framebuffer::bytes_of(m.background)),
        0,
        "no grids, no cells"
    );
}
