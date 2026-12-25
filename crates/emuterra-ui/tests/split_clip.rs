//! **A split pane's text does not cross into its neighbour**.
//!
//! ## The cause, and what is tested
//!
//! The programs of a split are deliberately **not** resized while its divider is
//! dragged: the `SIGWINCH` is sent once, on the release. So a pane whose band
//! has just become narrower still has the old, wider grid, and the renderer —
//! which clips to the grid it is handed — paints the extra columns over the
//! other pane.
//!
//! [`TerminalApp::pane_drawings`] is the drawer's own source of snapshots and
//! origins, and it hands the renderer a snapshot **clipped to the pane's band**
//! ([`emuterra_termcore::Snapshot::clipped`]). These tests ask the cells that
//! drawing holds — the instances the renderer walks — rather than a screenshot:
//! every painted cell's pixel rectangle is inside the pane's own band, the
//! neighbour's band receives none of them, and the cell at the clipped edge is
//! inside while the column past it is absent.
//!
//! The programs stay at their old size during the drag, which is asserted too:
//! the fix is a clip, not an early resize.

use emuterra_ui::app::{clip_highlights, selection_highlights, PaneDrawing, TerminalApp};
use emuterra_ui::chrome::{Band, ChromeConfig};
use emuterra_ui::split::SplitAxis;

/// The window the geometry is measured in: the screenshot size.
const WINDOW: (u32, u32) = (816, 639);

/// Small minima, so a drag can narrow a pane to a handful of columns or rows.
fn settings() -> emuterra_session::Settings {
    let mut s = emuterra_session::Settings::default();
    s.set("ui.split_min_cols", "4")
        .expect("ui.split_min_cols is a number");
    s.set("ui.split_min_rows", "2")
        .expect("ui.split_min_rows is a number");
    s
}

fn an_app() -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let s = settings();
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
}

/// Fills a pane's grid with a line of text, as a program's output would.
///
/// The window's active pane is the one `active_session_mut` reaches, so the
/// focus is moved first. The bytes go straight into the terminal — no shell and
/// no pty — because this test is about what the drawer is handed, not about
/// what a program prints.
fn fill(app: &mut TerminalApp, pane: usize, text: &str) {
    let _ = app.focus_pane(pane);
    assert_eq!(
        app.active_pane_index(),
        Some(pane),
        "the pane {pane} has the focus"
    );
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(text.as_bytes());
}

/// The pane's band, from the window's own layout.
fn band_of(app: &TerminalApp, pane: usize) -> Band {
    app.pane_bands(WINDOW)
        .into_iter()
        .find(|(p, _)| *p == pane)
        .map(|(_, band)| band)
        .expect("the pane is drawn")
}

/// The drawing of one pane.
fn drawing_of(drawings: &[PaneDrawing], pane: usize) -> PaneDrawing {
    drawings
        .iter()
        .find(|d| d.pane == pane)
        .cloned()
        .expect("the pane is drawn")
}

/// Every cell's pixel rectangle from a drawing.
///
/// This is the instance list the renderer walks: `(column, row, x, y)`, with the
/// cell size the window draws with. A cell the drawing does not hold is a cell
/// the renderer cannot paint.
fn painted_cells(drawing: &PaneDrawing, cell: (f32, f32)) -> Vec<(usize, usize, f32, f32)> {
    let mut out = Vec::new();
    for (row, line) in drawing.snapshot.lines.iter().enumerate() {
        for (col, _cell) in line.cells.iter().enumerate() {
            out.push((
                col,
                row,
                drawing.at.0 + col as f32 * cell.0,
                drawing.at.1 + row as f32 * cell.1,
            ));
        }
    }
    out
}

/// No painted cell of `drawing` leaves `band`.
fn assert_inside(drawing: &PaneDrawing, band: Band, cell: (f32, f32), what: &str) {
    for (col, row, x, y) in painted_cells(drawing, cell) {
        assert!(
            x + cell.0 <= band.x + band.w + 0.001,
            "{what}: cell ({col}, {row}) ends at {} and the band ends at {}",
            x + cell.0,
            band.x + band.w
        );
        assert!(
            y + cell.1 <= band.y + band.h + 0.001,
            "{what}: cell ({col}, {row}) ends at {} and the band ends at {}",
            y + cell.1,
            band.y + band.h
        );
        assert!(
            x >= band.x - 0.001 && y >= band.y - 0.001,
            "{what}: cell ({col}, {row}) starts at ({x}, {y}) before the band ({}, {})",
            band.x,
            band.y
        );
    }
}

/// No painted cell of `first` lies in `second`'s band.
fn assert_not_in(first: &PaneDrawing, second: Band, cell: (f32, f32), what: &str) {
    for (col, row, x, y) in painted_cells(first, cell) {
        let overlaps_x = x + cell.0 > second.x + 0.001 && x < second.x + second.w - 0.001;
        let overlaps_y = y + cell.1 > second.y + 0.001 && y < second.y + second.h - 0.001;
        assert!(
            !(overlaps_x && overlaps_y),
            "{what}: cell ({col}, {row}) at ({x}, {y}) is painted in the neighbour's band {second:?}"
        );
    }
}

/// Drag the divider to `along`, without releasing it.
fn drag_divider(app: &mut TerminalApp, along: f32, across: f32) {
    let divider = app.split_dividers(WINDOW)[0].at;
    app.on_button_pressed((divider, across));
    app.on_pointer_moved(along, across);
}

#[test]
fn a_narrow_pane_paints_nothing_past_its_column_edge_and_nothing_in_the_neighbour() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);

    let cell = app.cell_size();
    let band = app.layout_for(WINDOW).terminal;
    let left_grid = app.pane_sizes()[0].0;
    assert!(
        left_grid > 10,
        "the fixture's left grid is {left_grid} wide"
    );
    fill(&mut app, 0, &"L".repeat(usize::from(left_grid) * 2));
    fill(&mut app, 1, &"R".repeat(usize::from(left_grid) * 2));

    // The left band is made about eleven columns wide **without a release**, so
    // its program is still at the split's own, wider size.
    let y = band.y + band.h / 2.0;
    let pad = padding();
    drag_divider(&mut app, band.x + 2.0 * pad + 11.0 * cell.0, y);
    assert_eq!(
        app.pane_sizes()[0].0,
        left_grid,
        "the program is not resized during the drag"
    );

    let left_band = band_of(&app, 0);
    let right_band = band_of(&app, 1);
    assert!(
        left_band.w < right_band.w,
        "the fixture's drag narrowed the left half: {left_band:?} against {right_band:?}"
    );

    let drawings = app.pane_drawings(WINDOW);
    let left = drawing_of(&drawings, 0);
    let right = drawing_of(&drawings, 1);

    assert!(
        left.snapshot.cols < left_grid,
        "the drawing is clipped: {} columns of the program's {left_grid}",
        left.snapshot.cols
    );
    assert_inside(&left, left_band, cell, "the narrowed left pane");
    assert_not_in(&left, right_band, cell, "the narrowed left pane");
    assert_inside(&right, right_band, cell, "the right pane");
    assert_not_in(&right, left_band, cell, "the right pane");

    // The column at the clipped edge is inside the band; the cell one past it is
    // not in the drawing at all.
    let last = left
        .snapshot
        .lines
        .iter()
        .filter_map(|line| line.cells.len().checked_sub(1))
        .max()
        .expect("the fixture's lines hold cells");
    assert!(
        left.at.0 + (last + 1) as f32 * cell.0 <= left_band.x + left_band.w + 0.001,
        "the clipped edge is inside the band"
    );
    let fit = ((left_band.w - 2.0 * pad) / cell.0).floor() as usize;
    assert!(
        last < fit,
        "the drawing keeps at most the columns that fit ({fit}): it kept {}",
        last + 1
    );

    app.on_button_released();
    // The release resizes the program, and the grid then fits its band.
    let after = app.pane_sizes()[0].0;
    assert!(
        f32::from(after) * cell.0 <= left_band.w + 2.0,
        "the release gave the program the narrower size: {after} columns"
    );
}

#[test]
fn a_narrow_pane_paints_nothing_past_its_row_edge() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Horizontal), "the cut was made");
    app.refresh_hits(WINDOW);

    let cell = app.cell_size();
    let pad = padding();
    let band = app.layout_for(WINDOW).terminal;
    let top_grid_rows = app.pane_sizes()[0].1;
    assert!(
        top_grid_rows > 4,
        "the fixture's top grid has {top_grid_rows} rows"
    );
    fill(
        &mut app,
        0,
        &(0..usize::from(top_grid_rows) * 2)
            .map(|i| format!("row {i}\r\n"))
            .collect::<String>(),
    );

    // Three rows of band, without a release.
    let divider = app.split_dividers(WINDOW)[0].at;
    app.on_button_pressed((band.x + band.w / 2.0, divider));
    app.on_pointer_moved(band.x + band.w / 2.0, band.y + 2.0 * pad + 3.0 * cell.1);
    assert_eq!(
        app.pane_sizes()[0].1,
        top_grid_rows,
        "the program is not resized during the drag"
    );

    let top_band = band_of(&app, 0);
    let bottom_band = band_of(&app, 1);
    let drawings = app.pane_drawings(WINDOW);
    let top = drawing_of(&drawings, 0);
    let bottom = drawing_of(&drawings, 1);

    assert!(
        top.snapshot.rows < top_grid_rows,
        "the drawing is clipped: {} rows of the program's {top_grid_rows}",
        top.snapshot.rows
    );
    assert_inside(&top, top_band, cell, "the narrowed top pane");
    assert_not_in(&top, bottom_band, cell, "the narrowed top pane");
    assert_inside(&bottom, bottom_band, cell, "the bottom pane");
    assert_not_in(&bottom, top_band, cell, "the bottom pane");

    let fit = ((top_band.h - 2.0 * pad) / cell.1).floor() as usize;
    assert!(
        top.snapshot.lines.len() <= fit,
        "the drawing keeps at most the rows that fit ({fit}): it kept {}",
        top.snapshot.lines.len()
    );
    assert!(
        top.at.1 + top.snapshot.lines.len() as f32 * cell.1 <= top_band.y + top_band.h + 0.001,
        "the last kept row ends inside the band"
    );

    app.on_button_released();
}

#[test]
fn a_quad_paints_each_pane_inside_its_own_band() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(
        app.run_chrome_action_value("View", emuterra_ui::chrome::ChromeAction::SplitIntoFour),
        "the View row made the quad"
    );
    app.refresh_hits(WINDOW);
    assert_eq!(app.pane_count(), 4, "four panes");

    let cell = app.cell_size();
    let pad = padding();
    let band = app.layout_for(WINDOW).terminal;
    let sizes = app.pane_sizes();
    // A line long enough to fill the top-left pane and leave its cursor past
    // the column the narrowed band will keep.
    for (pane, size) in sizes.iter().enumerate().take(4) {
        let text: String =
            std::iter::repeat_n(char::from(b'A' + pane as u8), usize::from(size.0) * 2 + 20)
                .collect();
        fill(&mut app, pane, &text);
    }
    let before_drag = app.pane_sizes();

    // The vertical spine of the quad is narrowed without a release: the two
    // left panes keep their old, wider grids.
    let divider = app
        .split_dividers(WINDOW)
        .into_iter()
        .find(|d| d.axis == SplitAxis::Vertical)
        .expect("the quad has a vertical spine");
    let y = band.y + band.h / 4.0;
    app.on_button_pressed((divider.at, y));
    let target = band.x + 2.0 * pad + 13.0 * cell.0;
    app.on_pointer_moved(target, y);
    assert_eq!(
        app.pane_sizes(),
        before_drag,
        "the programs are not resized during the drag"
    );

    let bands: Vec<Band> = (0..4).map(|pane| band_of(&app, pane)).collect();
    let drawings = app.pane_drawings(WINDOW);
    assert_eq!(drawings.len(), 4, "every pane is drawn");

    // Every pane's painted cells are inside its own band, and no pane's cell is
    // inside another's — the quad's four bands, not a two-pane pair.
    for drawing in &drawings {
        assert_inside(
            drawing,
            bands[drawing.pane],
            cell,
            &format!("quad pane {}", drawing.pane),
        );
    }
    for (i, first) in drawings.iter().enumerate() {
        for (j, second) in drawings.iter().enumerate() {
            if i != j {
                assert_not_in(
                    first,
                    bands[second.pane],
                    cell,
                    &format!("quad pane {} against pane {}", first.pane, second.pane),
                );
            }
        }
    }

    // The left column is the narrow one, and its drawings are clipped in
    // **columns**: the grid still has the pre-drag width.
    let mid = band.x + band.w / 2.0;
    let left: Vec<&PaneDrawing> = drawings
        .iter()
        .filter(|d| bands[d.pane].x + bands[d.pane].w <= mid + 1.0)
        .collect();
    assert_eq!(left.len(), 2, "two panes are on the left: {bands:?}");
    for drawing in &left {
        assert!(
            drawing.snapshot.cols < before_drag[drawing.pane].0,
            "pane {} is clipped: {} columns of its {}",
            drawing.pane,
            drawing.snapshot.cols,
            before_drag[drawing.pane].0
        );
    }

    // The cursor that was past the kept columns is not painted; a cursor that
    // survived the clip is inside it.
    let top_left = drawing_of(&drawings, 0);
    assert!(
        top_left.snapshot.cursor.col >= top_left.snapshot.cols,
        "the fixture's cursor is outside the clip: col {} of {} kept",
        top_left.snapshot.cursor.col,
        top_left.snapshot.cols
    );
    assert!(
        !top_left.snapshot.cursor.visible,
        "a cursor outside the clipped rectangle is not drawn in the neighbour"
    );
    for drawing in &drawings {
        assert!(
            !drawing.snapshot.cursor.visible
                || (drawing.snapshot.cursor.col < drawing.snapshot.cols
                    && drawing.snapshot.cursor.row < drawing.snapshot.rows),
            "pane {} paints a cursor outside its clipped grid",
            drawing.pane
        );
    }

    // The selection is asked of the full grid (the model knows the text), and
    // clipped to the drawing: every override it produces is a cell the pane's
    // band holds.
    assert!(app.focus_pane(0), "the top-left pane has the focus");
    app.select_all();
    assert_eq!(app.selection_pane(), Some(0));
    let selection = app.selection().expect("the selection exists");
    let grid = app
        .active_session()
        .expect("the focused pane's session")
        .terminal()
        .grid();
    let overrides = selection_highlights(grid, &selection, [0.0, 0.0, 0.0, 1.0]);
    assert!(
        overrides
            .iter()
            .any(|h| { h.row >= top_left.snapshot.rows || h.end > top_left.snapshot.cols }),
        "the fixture's selection reaches past the clipped rectangle"
    );
    let clipped = clip_highlights(&overrides, top_left.snapshot.cols, top_left.snapshot.rows);
    assert!(
        !clipped.is_empty(),
        "the clipped selection still paints cells"
    );
    for highlight in &clipped {
        assert!(
            highlight.row < top_left.snapshot.rows
                && highlight.start < top_left.snapshot.cols
                && highlight.end <= top_left.snapshot.cols,
            "an override paints outside the clipped grid: {highlight:?}"
        );
    }

    app.on_button_released();

    // The release gives every pane (the quad's too) a grid that fits its own
    // inset band — the same rectangle the drawing is clipped to.
    let after = app.pane_sizes();
    for (pane, size) in after.iter().enumerate() {
        let pane_band = band_of(&app, pane);
        assert!(
            f32::from(size.0) * cell.0 <= (pane_band.w - 2.0 * pad).max(0.0) + 1.0,
            "pane {pane} is {} columns of {cell:?} in a band of {}: the program \
             does not fit the rectangle it is drawn in",
            size.0,
            pane_band.w
        );
        assert_eq!(
            size.1, before_drag[pane].1,
            "the vertical drag did not change pane {pane}'s rows"
        );
    }
}

#[test]
fn a_drag_outwards_draws_the_grid_and_leaves_the_new_area_empty_until_release() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);

    let cell = app.cell_size();
    let band = app.layout_for(WINDOW).terminal;
    let left_grid = app.pane_sizes()[0];
    fill(&mut app, 0, &"X".repeat(usize::from(left_grid.0) * 2));

    // Pull the divider far to the right: the left band becomes much wider than
    // the program's grid.
    let y = band.y + band.h / 2.0;
    drag_divider(&mut app, band.x + band.w - 20.0, y);

    let left_band = band_of(&app, 0);
    assert!(
        left_band.w > f32::from(left_grid.0) * cell.0 + 40.0,
        "the band is wider than the grid: {left_band:?} for {} columns",
        left_grid.0
    );
    let drawings = app.pane_drawings(WINDOW);
    let left = drawing_of(&drawings, 0);
    assert_eq!(
        (left.snapshot.cols, left.snapshot.rows),
        (left_grid.0, left_grid.1),
        "an outward drag draws the grid it has; no cell is invented for the new area"
    );
    for (col, line) in left.snapshot.lines.iter().enumerate() {
        assert!(
            line.cells.len() <= usize::from(left_grid.0),
            "row {col} holds {} cells for a {} column grid",
            line.cells.len(),
            left_grid.0
        );
    }
    assert_inside(&left, left_band, cell, "the widened left pane");
    assert_not_in(&left, band_of(&app, 1), cell, "the widened left pane");
    app.on_button_released();
}

#[test]
fn every_step_of_a_multi_step_drag_keeps_the_cells_inside_the_band() {
    let mut app = an_app();
    app.refresh_hits(WINDOW);
    assert!(app.split_pane(SplitAxis::Vertical), "the cut was made");
    app.refresh_hits(WINDOW);

    let cell = app.cell_size();
    let band = app.layout_for(WINDOW).terminal;
    let grid = app.pane_sizes()[0];
    fill(&mut app, 0, &"S".repeat(usize::from(grid.0) * 2));

    let divider = app.split_dividers(WINDOW)[0].at;
    let y = band.y + band.h / 2.0;
    app.on_button_pressed((divider, y));
    for step in [10.0f32, 20.0, 10.0, -30.0] {
        app.on_pointer_moved(divider + step, y);
        let left_band = band_of(&app, 0);
        let right_band = band_of(&app, 1);
        let drawings = app.pane_drawings(WINDOW);
        let left = drawing_of(&drawings, 0);
        let right = drawing_of(&drawings, 1);
        assert_inside(
            &left,
            left_band,
            cell,
            &format!("step {step} of the multi-step drag"),
        );
        assert_not_in(
            &left,
            right_band,
            cell,
            &format!("step {step} of the multi-step drag"),
        );
        assert_inside(
            &right,
            right_band,
            cell,
            &format!("step {step} of the multi-step drag"),
        );
    }
    app.on_button_released();
}

/// `terminal.padding_px`, the inset each split half carries.
///
/// The same `ChromeConfig::from_settings` the window was built with, so the test
/// and the drawer cannot disagree about where the grid's first column starts.
fn padding() -> f32 {
    ChromeConfig::from_settings(&settings())
        .terminal_padding
        .max(0.0)
}
