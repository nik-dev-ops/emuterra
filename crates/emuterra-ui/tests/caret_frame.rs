//! **The caret's blink is a cell, not a surface**.
//!
//! ## What went wrong, and what it cost
//!
//! The caret blinks, and the blink is the only reason an idle window asks for a
//! frame. The frame it asked for repainted the **whole surface**, twice a second,
//! for a bar that is **one cell** wide. The budget's own row named the cause —
//! *"the residual is **two full-surface blink frames a second** on the software
//! rasteriser"* — and the bound (`gui_idle_cpu_1_session`, 1.5 %) was missed by
//! more than twice over: **3.467 %** measured.
//!
//! Measured on this tree, the **chrome's rectangles alone** were **10.26 ms** of
//! an **11.3 ms** frame: the frame was not slow because the window was busy, it
//! was slow because it drew a window-sized picture for a cell-sized change.
//!
//! ## The two halves
//!
//! * the **clip**: the frame carries the **caret's cell** as its damage — a
//!   `DamageRegion::Rect` and not `Full` — and the pixels outside it keep
//!   what they had;
//! * the **chrome**: a frame that changed one cell does not **rebuild** the
//!   chrome, the hit map and the accessibility tree. They are the last frame's,
//!   and building them again is a cost such a frame does not need to pay.
//!
//! ## What is proved here, and how each proof can go red
//!
//! * `a_caret_only_frame_reuses_the_chrome` — the **counter** of chrome
//!   builds does not move, and the reused chrome has the same instances.
//!   *Mutation:* make `frame_parts_cached` always build the parts.
//! * `a_frame_that_is_not_the_caret_s_alone_rebuilds_the_chrome` — the
//!   counter **does** move, so the counter is not stuck at zero.
//!   *Mutation:* make the counter never move.
//! * `the_clock_rebuilds_the_chrome` — the strip's time is **in** the
//!   chrome, so a frame that shows a new second must build it again.
//!   *Mutation:* drop the clock from the reuse condition.
//! * `a_caret_only_frame_carries_the_caret_s_cell` — the clip's cells are
//!   the caret's cell and not `Full`.
//!   *Mutation:* make the clip's cells `Full`.
//! * `the_caret_s_cell_is_clipped_where_the_caret_is` — the clip's pixels
//!   are the cell's own rectangle, in the **pane the caret is in**.
//!   *Mutation:* compute the clip from the chrome's origin instead of the
//!   pane's.
//!
//! The **pixels** of the partial frame — that the clip really keeps the
//! writes inside — are proved in `crates/emuterra-termgpu/tests/partial_frame.rs`,
//! where the framebuffer is a `Vec<u8>` and every claim is a comparison of
//! bytes.

use emuterra_termcore::DamageRegion;
use emuterra_termgpu::pipeline::ClipRect;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::split::SplitAxis;

/// The size the window is at in these tests — the screenshot size.
const SIZE: (u32, u32) = (816, 639);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "caret",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

/// The metrics the app was built with — the same object, so the test and the
/// window cannot disagree about where a cell is.
fn metrics() -> emuterra_termgpu::RenderMetrics {
    emuterra_termgpu::RenderMetrics::for_test()
}

#[test]
fn a_caret_only_frame_reuses_the_chrome() {
    let mut app = an_app();
    // The first frame has no chrome to reuse: it builds one.
    let first = app.frame_parts_for(SIZE, false, "12:00:00");
    assert!(
        !first.reused,
        "the first frame reused a chrome that was never built"
    );
    let builds = app.chrome_builds();
    assert_eq!(builds, 1, "the first frame built the chrome once");

    // The caret's frame: one cell changed, nothing else.
    let second = app.frame_parts_for(SIZE, true, "12:00:00");

    assert!(
        second.reused,
        "the frame that changes one cell did not reuse the chrome: the chrome, the hit map and \
         the tree were built again for a frame that changed one cell"
    );
    assert_eq!(
        app.chrome_builds(),
        builds,
        "the chrome was rebuilt for a frame that changed one cell: the counter moved"
    );
    assert_eq!(
        second.instances, first.instances,
        "the reused chrome is not the same chrome: it carries a different number of instances"
    );
}

#[test]
fn a_frame_that_is_not_the_caret_s_alone_rebuilds_the_chrome() {
    let mut app = an_app();
    app.frame_parts_for(SIZE, false, "12:00:00");
    let builds = app.chrome_builds();

    // A frame that something else asked for: the chrome is built again, and
    // the counter says so.
    let loud = app.frame_parts_for(SIZE, false, "12:00:00");

    assert!(
        !loud.reused,
        "an ordinary frame reused the chrome instead of building it: the window's own state may \
         have changed, and the chrome is that state's picture"
    );
    assert_eq!(
        app.chrome_builds(),
        builds + 1,
        "the counter of chrome builds did not move: the counter cannot tell a reused chrome from \
         a rebuilt one, and the proof above would pass for the wrong reason"
    );
}

#[test]
fn the_clock_rebuilds_the_chrome() {
    let mut app = an_app();
    app.frame_parts_for(SIZE, false, "12:00:00");
    let builds = app.chrome_builds();

    // The **same** second: the chrome is reused.
    let same = app.frame_parts_for(SIZE, true, "12:00:00");
    assert!(
        same.reused,
        "a frame that shows the same second did not reuse the chrome"
    );

    // A **new** second: the strip's time is in the chrome, so the chrome has
    // to be built again — otherwise the strip would freeze on the second
    // before last.
    let newer = app.frame_parts_for(SIZE, true, "12:00:01");

    assert!(
        !newer.reused,
        "the frame that shows a new second reused the chrome: the strip's time is in the chrome, \
         and the clock on the screen would stay on the old second"
    );
    assert_eq!(
        app.chrome_builds(),
        builds + 1,
        "the chrome was not built for the frame that shows a new second"
    );
}

/// The clip holds the caret's cell and reaches **one cell** past it on every side — no
/// more (the frame is cheap because it is small) and no less (a glyph's descenders
/// overhang the row below, and the clip's background clear wipes them).
fn assert_contains_within_a_cell(clip: &ClipRect, caret: &ClipRect) {
    let (cw, ch) = (caret.x1 - caret.x0, caret.y1 - caret.y0);
    assert!(
        clip.x0 <= caret.x0 && clip.y0 <= caret.y0 && clip.x1 >= caret.x1 && clip.y1 >= caret.y1,
        "the clip {clip:?} does not hold the caret's cell {caret:?}: the caret is drawn there and \
         in a split the panes are drawn at their own origins"
    );
    assert!(
        clip.x1 - clip.x0 <= 3 * cw && clip.y1 - clip.y0 <= 3 * ch,
        "the clip {clip:?} is more than the caret's cell {caret:?} and one cell on every side"
    );
}

#[test]
fn a_caret_only_frame_carries_the_caret_s_cell() {
    let mut app = an_app();
    let clip = app.caret_only_clip(SIZE);

    match clip.cells {
        DamageRegion::Rect(r) => {
            // The caret's cell and the ring of cells whose ink can reach the clip
            // (descenders overhang the row below): five by five at most, never
            // the grid.
            assert!(
                r.x1 - r.x0 <= 5 && r.y1 - r.y0 <= 5,
                "the clip's damage is {}x{} cells: more than the caret's neighbourhood",
                r.x1 - r.x0,
                r.y1 - r.y0
            );
            let caret = app.pane_drawings(SIZE);
            let caret = &caret[0].snapshot.cursor;
            assert!(
                r.x0 <= caret.col && caret.col < r.x1 && r.y0 <= caret.row && caret.row < r.y1,
                "the clip's damage {r:?} does not hold the caret's cell"
            );
        }
        other => panic!(
            "the clip's damage is {other:?}, and not the caret's cell: a frame that changes one \
             cell must not claim the whole grid"
        ),
    }
    assert_eq!(
        clip.pixels.len(),
        1,
        "the clip names {} regions and not one: the pixels outside them keep what they had, and \
         the frame the blink asks for changes one cell",
        clip.pixels.len()
    );
}

#[test]
fn the_caret_s_cell_is_clipped_where_the_caret_is() {
    let mut app = an_app();
    let clip = app.caret_only_clip(SIZE);
    let drawings = app.pane_drawings(SIZE);
    let active = app.active_pane_index().expect("a pane with the keyboard");
    let drawing = drawings
        .iter()
        .find(|d| d.pane == active)
        .expect("the pane with the keyboard is drawn");
    let expected = ClipRect::of_cell(
        drawing.snapshot.cursor.col,
        drawing.snapshot.cursor.row,
        &metrics(),
        drawing.at,
    );

    assert_contains_within_a_cell(&clip.pixels[0], &expected);
}

#[test]
fn the_caret_s_cell_is_clipped_in_the_pane_the_caret_is_in() {
    let mut app = an_app();
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    // The keyboard moves to the **second** pane: the caret is in the pane the
    // keyboard is in, and in a split every pane is drawn at its own origin.
    //
    // The cut leaves the new half active, so the call is a **request** and not
    // an order: it answers `false` when the pane already has the keyboard.
    let _ = app.focus_pane(1);
    assert_eq!(
        app.active_pane_index(),
        Some(1),
        "the second pane has the keyboard"
    );

    let clip = app.caret_only_clip(SIZE);
    let drawings = app.pane_drawings(SIZE);
    let active = app.active_pane_index().expect("a pane with the keyboard");
    let drawing = drawings
        .iter()
        .find(|d| d.pane == active)
        .expect("the pane with the keyboard is drawn");
    let expected = ClipRect::of_cell(
        drawing.snapshot.cursor.col,
        drawing.snapshot.cursor.row,
        &metrics(),
        drawing.at,
    );

    assert_contains_within_a_cell(&clip.pixels[0], &expected);
}

#[test]
fn a_caret_clip_on_a_surface_smaller_than_the_grid_is_clamped_away() {
    let mut app = an_app();
    app.set_window_size(SIZE);
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the split panes are present"
    );
    let _ = app.focus_pane(1);
    let size = (17, 9);
    let clip = app.caret_only_clip(size);

    assert!(
        clip.pixels.is_empty(),
        "the caret lies outside the tiny surface"
    );
    assert!(
        clip.cells.is_empty(),
        "a clipped-away caret must skip its grid draw"
    );
}
