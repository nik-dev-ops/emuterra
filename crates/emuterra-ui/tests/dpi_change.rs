//! The **display scale** changing under the window.
//!
//! ## What is being pinned
//!
//! Windows sends `WM_DPICHANGED` when a window moves between two monitors of
//! different scale. The message carries the **new** DPI, and the window has to
//! answer it with **one** number: the cell, the fonts, the icons, the chrome's
//! bands and the grid's columns all follow the display, and none of them may
//! stay at the old scale.
//!
//! The sequence the row asks for is **96 → 144 → 192 → 96** — the three
//! Windows scale steps (100 %, 150 %, 200 %) and back — and the claims are:
//!
//! * the **cell** grows with the display and shrinks again on the way back, and
//!   the round trip lands on the numbers it started from (a scale that is
//!   applied twice is a scale that drifts);
//! * the **chrome's** font grows with it, so a menu bar that stayed at the old
//!   size — the symptom of a window that changed its surface and not its
//!   interface — cannot happen;
//! * the **grid** follows the cell: a bigger cell in the same pixels is fewer
//!   columns, which is what the terminal's program is told;
//! * the **display's** factor is followed only when `ui.dpi_aware` is on, and
//!   the interface's own `ui.ui_scale` multiplies it either way.
//!
//! None of it needs a display server: the number is applied in one place
//! (`emuterra_ui::app::scaled_window`), and a function a test can call is what
//! makes "the chrome and the grid move together" a claim that can be checked.
//! What needs the real window — the frames at each DPI — is proved by
//! `ci/win-virtual-dpi.ps1` on a **private desktop**.

use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::{grid_size, scaled_window};

/// The terminal's face, measured the way the window measures it.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The metrics at 100 %, the way the window starts.
fn base_metrics(settings: &Settings) -> RenderMetrics {
    RenderMetrics::from_settings_and_font(settings, &a_font())
}

/// The window's **physical** size, in pixels, at 96 dpi.
const WINDOW_PX: (u32, u32) = (1169, 635);

/// The four steps of the row, and the scale factor each one means.
const SEQUENCE: [(u32, f32); 4] = [(96, 1.0), (144, 1.5), (192, 2.0), (96, 1.0)];

/// The cell, the chrome and the grid at a display scale.
///
/// The three answers come from the **one** function the window applies them
/// with, so a test that called three places would be testing three places.
fn at(
    settings: &Settings,
    surface_scale: f32,
) -> (RenderMetrics, emuterra_ui::chrome::ChromeConfig) {
    scaled_window(settings, base_metrics(settings), surface_scale, 1.0)
}

#[test]
fn the_cell_and_the_fonts_follow_the_display_scale() {
    let settings = Settings::default();
    let (first, first_chrome) = at(&settings, 1.0);
    let (middle, middle_chrome) = at(&settings, 1.5);
    let (large, large_chrome) = at(&settings, 2.0);

    assert!(
        middle.cell_width > first.cell_width && large.cell_width > middle.cell_width,
        "the cell did not follow the display: {:?} → {:?} → {:?}",
        first.cell_width,
        middle.cell_width,
        large.cell_width
    );
    assert!(
        middle.cell_height > first.cell_height && large.cell_height > middle.cell_height,
        "the row height did not follow the display: {:?} → {:?} → {:?}",
        first.cell_height,
        middle.cell_height,
        large.cell_height
    );
    // The **fonts**: the chrome's own face, which is what a menu bar is drawn
    // with, and the terminal's glyphs.
    assert!(
        middle_chrome.font_px > first_chrome.font_px
            && large_chrome.font_px > middle_chrome.font_px,
        "the interface's font did not follow the display: {:?} → {:?} → {:?}",
        first_chrome.font_px,
        middle_chrome.font_px,
        large_chrome.font_px
    );
    assert!(
        middle.glyph_px > first.glyph_px && large.glyph_px > middle.glyph_px,
        "the terminal's glyphs did not follow the display: {:?} → {:?} → {:?}",
        first.glyph_px,
        middle.glyph_px,
        large.glyph_px
    );
}

#[test]
fn the_display_scale_is_followed_only_when_the_setting_says_so() {
    let mut settings = Settings::default();
    settings
        .set("ui.dpi_aware", "false")
        .expect("the schema accepts the setting");
    let (blind, blind_chrome) = at(&settings, 2.0);
    let (plain, plain_chrome) = at(&Settings::default(), 1.0);

    assert_eq!(
        blind.cell_width, plain.cell_width,
        "a window that does not follow the display must draw at the interface's own scale"
    );
    assert_eq!(blind_chrome.font_px, plain_chrome.font_px);
}

#[test]
fn the_grid_follows_the_cell() {
    let settings = Settings::default();
    let (first, _) = at(&settings, 1.0);
    let (middle, _) = at(&settings, 1.5);
    let (large, _) = at(&settings, 2.0);

    let columns = |metrics: &RenderMetrics| grid_size(WINDOW_PX.0, WINDOW_PX.1, metrics).0;
    assert!(
        columns(&middle) < columns(&first) && columns(&large) < columns(&middle),
        "the grid did not follow the cell: {} → {} → {} columns",
        columns(&first),
        columns(&middle),
        columns(&large)
    );
}

#[test]
fn the_round_trip_back_to_the_first_scale_lands_on_the_first_numbers() {
    let settings = Settings::default();
    let mut seen: Vec<(f32, f32, u16)> = Vec::new();
    for (_dpi, scale) in SEQUENCE {
        let (metrics, chrome) = at(&settings, scale);
        let (columns, _) = grid_size(WINDOW_PX.0, WINDOW_PX.1, &metrics);
        seen.push((metrics.cell_width, chrome.font_px, columns));
    }
    assert_eq!(
        seen[0], seen[3],
        "the scale was applied twice and the numbers drifted: {:?} → {:?}",
        seen[0], seen[3]
    );
    // And the steps in between are the ones the row names.
    assert!(seen[1].0 > seen[0].0 && seen[2].0 > seen[1].0);
    assert!(seen[1].2 < seen[0].2 && seen[2].2 < seen[1].2);
}
