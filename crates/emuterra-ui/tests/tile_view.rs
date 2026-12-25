//! The **tile view** and **MultiExec**.
//!
//! *MultiExec* replaces the tab strip with a **grid of one tile per tab**, each
//! tile being that tab's focused pane, and a command typed in any tile reaches
//! every selected tile. The same grid is available without MultiExec with a
//! chosen preset, and the per-tile *Exclude "title" from MultiExec mode* checkbox
//! writes the very set the tab strip's dot and the tab menu's row write.
//!
//! The shells are **real** (`Session::spawn_local`) wherever a test says "the
//! command reached that tile", for the reason `tests/tabs_broadcast.rs` gives: a
//! mock would answer about the call rather than about the program.

use emuterra_termcore::Key;
use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::chrome::{Band, ChromeConfig, Hit};
use emuterra_ui::split::SplitAxis;
use emuterra_ui::tile_view::{self, TileLayout};
use emuterra_ui::transport::{Transport, TransportExit};
use std::{
    io,
    time::{Duration, Instant},
};

/// The window the geometry is measured in: the screenshot size.
const WINDOW: (u32, u32) = (816, 639);
/// A window small enough that the tiles are narrower/shorter than the grids the
/// programs still have (the resize has not been released yet).
const NARROW: (u32, u32) = (470, 360);

fn settings() -> emuterra_session::Settings {
    let mut s = emuterra_session::Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise:
    // the window here is 816 px wide, below the working width, so the rule would
    // close the sidebar on the second frame and move the terminal's band under the
    // test's feet — the tiles are measured against a band that must not move. The
    // same switch is off in the other fixtures that measure geometry.
    s.set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    s
}

/// An application with `tabs` local shells in `tabs` tabs, with one frame drawn.
fn an_app(tabs: usize) -> TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    );
    for _ in 1..tabs {
        assert!(app.open_local_tab(), "a local shell could not be opened");
    }
    app.refresh_hits(WINDOW);
    app
}

struct QuietTransport;

impl Transport for QuietTransport {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::WouldBlock.into())
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        true
    }
}

fn fake_app(tabs: usize) -> TerminalApp {
    let settings = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "web-1",
        emuterra_ui::session::Session::from_transport(Box::new(QuietTransport), 80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    for _ in 1..tabs {
        app.add_pane(
            emuterra_ui::session::Session::from_transport(Box::new(QuietTransport), 80, 24),
            "web-1".to_string(),
        );
    }
    app
}

/// `Ctrl+Shift+B`, the schema's `terminal.broadcast_key`.
fn broadcast_chord() -> Key {
    let mut mods = winit::keyboard::ModifiersState::empty();
    mods.insert(winit::keyboard::ModifiersState::CONTROL);
    mods.insert(winit::keyboard::ModifiersState::SHIFT);
    emuterra_ui::app::key_from(winit::keyboard::Key::Character("b".into()), mods)
}

fn press_and_apply(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Gives `pane` `deadline`'s worth of turns to print `text`, and says whether it did.
fn pane_prints(app: &mut TerminalApp, pane: usize, text: &str, deadline: Duration) -> bool {
    let until = Instant::now() + deadline;
    while Instant::now() < until {
        app.tick();
        if app.pane_contains(pane, text) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn write(app: &mut TerminalApp, text: &str) {
    crate::shell_ready::wait_for_shell_ready("all local tile shells", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.apply(Action::Write(text.as_bytes().to_vec()));
}

/// Whether two rectangles overlap.
fn overlaps(a: Band, b: Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The centre of a spot, as a click would use it.
fn centre(band: Band) -> (f32, f32) {
    (band.x + band.w * 0.5, band.y + band.h * 0.5)
}

/// Click the spot whose hit is `hit`, through the window's own map.
fn click(app: &mut TerminalApp, size: (u32, u32), hit: Hit) {
    let map = app.refresh_hits(size);
    let spot = map
        .tiles
        .iter()
        .chain(map.tile_checks.iter())
        .chain(map.tile_closes.iter())
        .chain(map.tile_page_left.iter())
        .chain(map.tile_page_right.iter())
        .chain(map.tile_exit.iter())
        .find(|spot| spot.hit == hit)
        .unwrap_or_else(|| panic!("{hit:?} is not in the map: {map:?}"));
    let (x, y) = centre(spot.band);
    assert_eq!(
        app.click_at(x, y),
        hit,
        "the click landed on another target"
    );
}

/// **Normal → Tiles with 2, 3, 4 and 9 tabs**: the bands tile with no overlap,
/// every tile is the tab's focused pane, and leaving restores the exact window,
/// split layout included.
#[test]
fn the_bands_tile_and_every_tab_is_a_tile() {
    for count in [2usize, 3, 4, 9] {
        let mut app = an_app(count);
        let layout = TileLayout::for_count(count);
        assert!(app.open_tiles(layout), "the grid opened");
        assert!(app.in_tiles());
        assert_eq!(app.tile_layout(), Some(layout));
        let map = app.refresh_hits(WINDOW);
        assert!(map.tabs.is_empty(), "the tab strip is hidden in the grid");
        assert!(map.tile_exit.is_some(), "the grid has its Exit button");

        let panes = app.visible_panes(WINDOW);
        assert_eq!(panes.len(), count, "{count} tabs, {count} tiles");
        let terminal = app.layout_for(WINDOW).terminal;
        for (i, vp) in panes.iter().enumerate() {
            assert!(vp.tile.is_some(), "a tile in the grid: {vp:?}");
            assert!(
                vp.band.x >= terminal.x - 0.01
                    && vp.band.y >= terminal.y - 0.01
                    && vp.band.x + vp.band.w <= terminal.x + terminal.w + 0.01
                    && vp.band.y + vp.band.h <= terminal.y + terminal.h + 0.01,
                "{layout:?}: tile {i} is outside the terminal band: {:?} in {terminal:?}",
                vp.band
            );
            for other in panes.iter().skip(i + 1) {
                assert!(
                    !overlaps(vp.band, other.band),
                    "{layout:?}: tiles {i} and {} overlap",
                    other.pane
                );
            }
        }
        assert_eq!(
            panes.iter().map(|vp| vp.pane).collect::<Vec<_>>(),
            app.broadcast_target_panes(),
            "a tile is its tab's focused pane, in strip order"
        );
    }
}

/// **Leaving the grid restores the exact window** — the tab bar, the tabs, and a
/// split tab's own layout — and nothing about a session moves.
#[test]
fn leaving_the_grid_restores_the_tab_bar_and_the_split_layout() {
    let mut app = an_app(3);
    // Cut the first session tab in two, so the restore has a real layout to keep.
    let home = usize::from(app.home_tab());
    assert!(app.select_tab(home), "the first session tab is showing");
    assert!(app.split_pane(SplitAxis::Vertical), "the tab is split");
    let before = app.pane_bands(WINDOW);
    let before_ids: Vec<_> = (0..app.pane_count()).map(|i| app.pane_id(i)).collect();
    let active = app.active_tab();
    app.refresh_hits(WINDOW);

    assert!(app.open_tiles(TileLayout::Quad));
    assert!(app.in_tiles());
    click(&mut app, WINDOW, Hit::TileExit);
    assert!(!app.in_tiles(), "Exit left the grid");
    assert_eq!(
        app.active_tab(),
        active,
        "the tab the person was on is back"
    );
    assert_eq!(app.pane_bands(WINDOW), before, "the split layout is back");
    let after_ids: Vec<_> = (0..app.pane_count()).map(|i| app.pane_id(i)).collect();
    assert_eq!(after_ids, before_ids, "no session moved");
    let map = app.refresh_hits(WINDOW);
    assert!(!map.tabs.is_empty(), "the tab bar is back");
    assert!(map.tile_exit.is_none(), "the grid's Exit is gone");
}

/// **MultiExec opens every tab, selected, and typing reaches every selected tile
/// and no excluded one**.
#[test]
fn multi_exec_types_to_every_selected_tile_and_no_excluded_one() {
    let mut app = an_app(3);
    assert!(app.open_multi_exec(), "the mode opened");
    assert!(app.multi_exec());
    assert_eq!(app.broadcast_tabs(), vec![0, 1, 2], "every tab is selected");
    assert!(app.broadcast_is_on(), "the mode is a broadcast");
    assert_eq!(
        app.write_targets_for(b"echo TILES\r"),
        vec![0, 1, 2],
        "a keystroke reaches every selected tile"
    );

    click(&mut app, WINDOW, Hit::TileCheck(0));
    assert_eq!(
        app.broadcast_tabs(),
        vec![1, 2],
        "the checkbox toggled exactly that tab"
    );
    // The measured rule is about *other* tiles: typing in an included tile
    // reaches the included ones only. Focus tile 1 and ask from there.
    click(&mut app, WINDOW, Hit::TileBody(1));
    assert_eq!(
        app.active_pane_index(),
        Some(1),
        "the click focused the included tile"
    );
    assert_eq!(
        app.write_targets_for(b"echo TILES\r"),
        vec![1, 2],
        "the excluded tile receives nothing when the source is included"
    );
    // And `Ctrl+C` reaches every included tile too.
    assert_eq!(app.write_targets_for(b"\x03"), vec![1, 2]);

    // A real command: the two included shells print it, the excluded one does not.
    write(&mut app, "echo TILE-OK\r");
    let deadline = Duration::from_secs(20);
    for pane in [1usize, 2] {
        assert!(
            pane_prints(&mut app, pane, "TILE-OK", deadline),
            "the included pane {pane} never printed the command"
        );
    }
    std::thread::sleep(Duration::from_millis(200));
    app.tick();
    assert!(
        !app.pane_contains(0, "TILE-OK"),
        "an excluded tile received a keystroke"
    );
}

/// **Exiting MultiExec restores the view, turns the broadcast off and keeps the
/// selection** — including the tile the person excluded.
#[test]
fn leaving_multi_exec_turns_the_broadcast_off_and_keeps_the_selection() {
    let mut app = an_app(3);
    let active = app.active_tab();
    let before = app.pane_bands(WINDOW);
    assert!(app.open_multi_exec());
    click(&mut app, WINDOW, Hit::TileCheck(1));
    assert_eq!(app.broadcast_tabs(), vec![0, 2]);

    click(&mut app, WINDOW, Hit::TileExit);
    assert!(!app.in_tiles(), "the grid is gone");
    assert!(!app.multi_exec());
    assert!(!app.broadcast_is_on(), "MultiExec's own broadcast ended");
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 2],
        "the selection is kept, exclusion included"
    );
    assert_eq!(app.active_tab(), active, "the tab is restored");
    assert_eq!(app.pane_bands(WINDOW), before, "the layout is restored");
    assert!(!app.tab_titles()[usize::from(app.home_tab()) + 1].broadcast);
}

/// **The tile view without MultiExec** hides the tab bar, opens with the
/// broadcast off, and shares its checkboxes with the tabs' own selection.
#[test]
fn tiles_without_multi_exec_start_with_the_broadcast_off() {
    let mut app = an_app(3);
    press_and_apply(&mut app, broadcast_chord());
    assert!(
        app.broadcast_is_on(),
        "the broadcast was on before the grid"
    );

    assert!(app.open_tiles(TileLayout::Quad));
    assert!(
        !app.broadcast_is_on(),
        "the plain grid opens without a broadcast"
    );
    assert!(!app.multi_exec());
    assert_eq!(
        app.write_targets_for(b"x"),
        vec![app.active_pane_index().unwrap()]
    );

    // The checkbox is the tab's dot: one set, written from two places.
    let home = usize::from(app.home_tab());
    click(&mut app, WINDOW, Hit::TileCheck(1));
    assert!(!app.broadcast_tab_selected(1));
    assert!(
        !app.tab_titles()[home + 1].broadcast,
        "the title's dot follows the tile's checkbox"
    );

    // `Ctrl+Shift+B` turns the broadcast on **without leaving the grid**.
    press_and_apply(&mut app, broadcast_chord());
    assert!(app.in_tiles(), "the broadcast did not change the view");
    assert!(app.broadcast_is_on());
    assert_eq!(
        app.write_targets_for(b"x"),
        vec![0, 2],
        "the excluded tab receives nothing"
    );
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(2),
        "the status counts the selected tabs"
    );

    // Leaving restores the broadcast the plain grid found (it was on).
    assert!(app.close_tiles());
    assert!(app.broadcast_is_on());
}

/// Caret-only damage belongs to one grid origin, so it cannot be replayed over
/// every independently placed grid in MultiExec. Every tile stays inside its
/// body before and after a resize and a broadcast interrupt.
#[test]
fn four_multi_exec_tiles_keep_grid_and_caret_damage_inside_each_body() {
    let mut app = fake_app(4);
    app.set_window_size((1920, 1129));
    assert!(app.open_multi_exec());
    let metrics = app.cell_size();

    let assert_tile_geometry = |app: &mut TerminalApp, size: (u32, u32)| {
        let panes = app.visible_panes(size);
        let drawings = app.pane_drawings(size);
        assert_eq!(panes.len(), 4);
        assert_eq!(drawings.len(), 4);
        for (pane, drawing) in panes.iter().zip(&drawings) {
            assert_eq!(pane.pane, drawing.pane);
            let cols = f32::from(drawing.snapshot.cols);
            let rows = f32::from(drawing.snapshot.rows);
            let right = drawing.at.0 + cols * metrics.0;
            let bottom = drawing.at.1 + rows * metrics.1;
            assert!(drawing.at.0 >= pane.band.x && drawing.at.1 >= pane.band.y);
            assert!(
                right <= pane.band.x + pane.band.w && bottom <= pane.band.y + pane.band.h,
                "tile {} grid {:?} exceeds its body {:?}",
                pane.pane,
                drawing,
                pane.band
            );
        }
    };

    assert_tile_geometry(&mut app, (1920, 1129));
    assert!(matches!(
        app.frame_damage_for((1920, 1129)),
        emuterra_termcore::DamageRegion::Full
    ));
    let caret_clip = app.caret_only_clip((1920, 1129));
    assert!(
        caret_clip.pixels.is_empty(),
        "a tile frame must not reuse one pane's pixel clip for every grid: {caret_clip:?}"
    );
    assert!(
        matches!(caret_clip.cells, emuterra_termcore::DamageRegion::Full),
        "a tiled caret frame must redraw every grid: {caret_clip:?}"
    );

    app.apply(Action::Write(vec![3]));
    app.set_window_size((1600, 900));
    assert_tile_geometry(&mut app, (1600, 900));
    assert!(matches!(
        app.frame_damage_for((1600, 900)),
        emuterra_termcore::DamageRegion::Full
    ));
    assert!(app.close_tiles());
    assert!(!app.multi_exec());
    let ordinary = app.caret_only_clip((1600, 900));
    let ordinary_grid = app.pane_drawings((1600, 900));
    assert_eq!(ordinary_grid.len(), 1);
    for clip in &ordinary.pixels {
        let drawing = &ordinary_grid[0];
        assert!(clip.x0 as f32 >= drawing.at.0);
        assert!(clip.y0 as f32 >= drawing.at.1);
        assert!(clip.x1 as f32 <= drawing.at.0 + f32::from(drawing.snapshot.cols) * metrics.0);
        assert!(clip.y1 as f32 <= drawing.at.1 + f32::from(drawing.snapshot.rows) * metrics.1);
    }
    assert!(app.open_tiles(TileLayout::Quad));
    assert_tile_geometry(&mut app, (1600, 900));
    let plain_tile_clip = app.caret_only_clip((1600, 900));
    assert!(plain_tile_clip.pixels.is_empty());
    assert!(matches!(
        plain_tile_clip.cells,
        emuterra_termcore::DamageRegion::Full
    ));
}

/// **The page arrows and the wheel reach every tab** when the preset holds fewer
/// tiles than the window has tabs, and entering the grid shows the active tab.
#[test]
fn paging_reaches_every_tab() {
    let mut app = an_app(9);
    assert!(app.open_tiles(TileLayout::TwoColumns));
    assert_eq!(app.tile_pages(), Some(5));
    // The window opened its last tab, so the grid opened on the last page.
    assert_eq!(app.tile_page(), Some(4));
    assert_eq!(app.tile_page_tabs(), vec![8]);

    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tile_page_left.is_some() && map.tile_page_right.is_some(),
        "the page arrows appear when the tabs do not fit"
    );
    assert!(app.set_tile_page(0), "the first page");
    assert_eq!(app.tile_page_tabs(), vec![0, 1]);

    // Walk the pages with the same function the arrow and the wheel call.
    let mut seen: Vec<usize> = app.tile_page_tabs();
    while app.page_tiles_by(1) {
        seen.extend(app.tile_page_tabs());
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, (0..9).collect::<Vec<_>>(), "every tab is reachable");

    // The right arrow's click moves one page, and its hold repeats.
    let map = app.refresh_hits(WINDOW);
    let left = map.tile_page_left.expect("the left arrow").band;
    let (x, y) = centre(left);
    app.click_at(x, y);
    assert_eq!(
        app.tile_page(),
        Some(3),
        "the left arrow went back one page"
    );
    std::thread::sleep(Duration::from_millis(140));
    app.tick();
    assert_eq!(app.tile_page(), Some(2), "a held arrow repeats");
    app.on_button_released();
}

/// **A click on a tile focuses that tab and keeps the grid showing.**
#[test]
fn a_tile_click_focuses_that_tab_and_stays_in_tiles() {
    let mut app = an_app(3);
    assert!(app.open_tiles(TileLayout::Quad));
    let map = app.refresh_hits(WINDOW);
    let second = app.visible_panes(WINDOW)[1].clone();
    let spot = map
        .tiles
        .iter()
        .find(|spot| spot.hit == Hit::TileBody(second.tab))
        .expect("the second tile")
        .band;
    let (x, y) = centre(spot);
    assert_eq!(app.click_at(x, y), Hit::TileBody(second.tab));
    assert!(app.in_tiles(), "focusing a tile did not leave the grid");
    assert_eq!(app.active_tab(), usize::from(app.home_tab()) + second.tab);
    assert_eq!(
        app.visible_panes(WINDOW)
            .into_iter()
            .map(|vp| vp.pane)
            .collect::<Vec<_>>(),
        app.broadcast_target_panes(),
        "the tiles still show each tab's focused pane"
    );
}

/// **The checkbox does not move the focus**, and a tile's cross closes that tab
/// through the ordinary close.
#[test]
fn the_checkbox_keeps_the_focus_and_the_cross_closes_its_tab() {
    let mut app = an_app(3);
    assert!(app.open_tiles(TileLayout::Quad));
    let focus_before = app.active_tab();
    click(&mut app, WINDOW, Hit::TileCheck(0));
    assert!(!app.broadcast_tab_selected(0));
    assert_eq!(
        app.active_tab(),
        focus_before,
        "the checkbox moved the focus"
    );
    click(&mut app, WINDOW, Hit::TileCheck(0));
    assert!(
        app.broadcast_tab_selected(0),
        "a second click selected it again"
    );

    // Closing tab 1 leaves the tab that took its place and keeps the grid.
    click(&mut app, WINDOW, Hit::TileClose(1));
    assert_eq!(app.pane_count(), 2, "the tab closed");
    assert!(app.in_tiles(), "closing a tile left the grid");
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 1],
        "the selection followed the close"
    );
}

/// **A tile narrower than its grid draws no cell outside the tile** — the same
/// painted-cell test the split-clipping bug left behind.
#[test]
fn the_tile_overflow_is_clipped() {
    let mut app = an_app(2);
    assert!(app.open_tiles(TileLayout::TwoColumns));
    // The window shrinks; the programs keep the grid they had until the release,
    // exactly as a split's do during a drag.
    app.refresh_hits(NARROW);
    let cell = app.cell_size();
    let panes = app.visible_panes(NARROW);
    assert_eq!(panes.len(), 2);
    let drawings = app.pane_drawings(NARROW);
    assert_eq!(drawings.len(), 2);
    for vp in &panes {
        let drawing = drawings
            .iter()
            .find(|d| d.pane == vp.pane)
            .expect("the tile is drawn");
        let mut painted = 0;
        for (row, line) in drawing.snapshot.lines.iter().enumerate() {
            for (col, _) in line.cells.iter().enumerate() {
                painted += 1;
                let x = drawing.at.0 + col as f32 * cell.0;
                let y = drawing.at.1 + row as f32 * cell.1;
                assert!(
                    x + cell.0 <= vp.band.x + vp.band.w + 0.01
                        && y + cell.1 <= vp.band.y + vp.band.h + 0.01
                        && x >= vp.band.x - 0.01
                        && y >= vp.band.y - 0.01,
                    "tile {}: cell ({col}, {row}) at ({x}, {y}) is outside its tile {:?}",
                    vp.tab,
                    vp.band
                );
            }
        }
        assert!(painted > 0, "tile {} painted nothing", vp.tab);
    }
    // **Non-vacuous**: each tile is narrower or shorter than the grid it still has,
    // so the clip is what keeps the cells inside — the same condition the split
    // bug was measured in.
    let cell = app.cell_size();
    for vp in &panes {
        let _ = app.focus_pane(vp.pane);
        let grid = app
            .active_session()
            .expect("the pane has a session")
            .terminal()
            .grid();
        assert!(
            f32::from(grid.cols()) * cell.0 > vp.band.w + 0.01
                || f32::from(grid.rows()) * cell.1 > vp.band.h + 0.01,
            "tile {} is {}x{} px and its grid is {}x{} cells of {cell:?} — nothing to clip",
            vp.tab,
            vp.band.w,
            vp.band.h,
            grid.cols(),
            grid.rows()
        );
    }

    // And the neighbour's columns are absent from the first tile's drawing.
    let first = panes[0].clone();
    let second = panes[1].clone();
    let drawing = drawings
        .iter()
        .find(|d| d.pane == first.pane)
        .expect("the first tile is drawn");
    for (col, _) in drawing
        .snapshot
        .lines
        .first()
        .map(|line| line.cells.iter().enumerate().collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let x = drawing.at.0 + col as f32 * cell.0;
        assert!(
            x < second.band.x,
            "the first tile's column {col} starts at {x}, inside the second tile at {}",
            second.band.x
        );
    }
}

/// **The grid's bar says the mode and the Exit leaves it** — the header the
/// measurement describes.
#[test]
fn the_grids_bar_says_the_mode_and_exit_leaves() {
    let mut app = an_app(2);
    assert!(app.open_multi_exec());
    let view = app.tiles_view().expect("the grid is showing");
    assert!(view.multi, "the bar is MultiExec's");
    assert_eq!(
        tile_view::bar_text(view.layout, view.page, view.pages, view.multi),
        emuterra_session::tr!(tile_view::MULTI_EXEC_KEY),
        "the multi-execution sentence"
    );
    // The **English wording**, pinned literally.
    //
    // The catalogue lookup above cannot fail for a wrong English wording: it
    // compares the window with the catalogue. This line compares the window
    // with **the sentence the window drew before the catalogue existed**, so a
    // change to that sentence is a visible diff here and not a silent one.
    assert_eq!(
        tile_view::bar_text(view.layout, view.page, view.pages, view.multi),
        "Multi-execution mode: commands are typed to all terminals",
        "the English wording the window draws today"
    );
    let map = app.refresh_hits(WINDOW);
    let exit = map.tile_exit.expect("the Exit button").band;
    assert!(
        exit.x + exit.w <= WINDOW.0 as f32 + 0.01,
        "Exit is inside the window"
    );
    let (x, y) = centre(exit);
    app.click_at(x, y);
    assert!(!app.in_tiles(), "Exit did not leave the mode");
}

/// **A narrow window still gets whole tiles and a way out.**
#[test]
fn a_narrow_window_still_has_tiles_and_exit() {
    let mut app = an_app(3);
    assert!(app.open_tiles(TileLayout::Quad));
    let map = app.refresh_hits(NARROW);
    assert!(
        map.tile_exit.is_some(),
        "Exit is reachable in a small window"
    );
    assert_eq!(app.visible_panes(NARROW).len(), 3);
    for vp in app.visible_panes(NARROW) {
        assert!(vp.band.w > 0.0 && vp.band.h > 0.0, "{vp:?}");
    }
}

/// **A tab that closes while its tile is the only one on the last page does not
/// leave the grid on an empty page.**
#[test]
fn a_closed_tab_does_not_leave_the_grid_on_an_empty_page() {
    let mut app = an_app(5);
    assert!(app.open_tiles(TileLayout::TwoColumns));
    assert_eq!(app.tile_page(), Some(2));
    // Close the last tab: the page the window was on no longer exists.
    assert!(app.close_pane(app.pane_count() - 1));
    app.refresh_hits(WINDOW);
    let page = app.tile_page().expect("still in the grid");
    assert!(page < app.tile_pages().unwrap(), "the page exists");
    assert!(
        !app.tile_page_tabs().is_empty(),
        "the page has a tab on it: {page}"
    );
    let active_session = app.active_tab() - usize::from(app.home_tab());
    assert!(
        app.tile_page_tabs().contains(&active_session),
        "the tab that took the closed one's place is on the visible page"
    );
}

/// **A split tab is one tile and one broadcast target** in the grid, while the
/// ordinary window still broadcasts into all of its panes.
#[test]
fn a_split_tab_is_one_tile_and_the_normal_broadcast_keeps_every_pane() {
    let mut app = an_app(2);
    let home = usize::from(app.home_tab());
    assert!(app.select_tab(home));
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the first tab is split"
    );
    assert_eq!(app.pane_count(), 3, "two panes in tab 0, one in tab 1");
    let splits_panes = app.broadcast_target_panes();
    assert_eq!(
        splits_panes.len(),
        3,
        "the ordinary window's reach is every pane"
    );
    app.refresh_hits(WINDOW);

    assert!(app.open_multi_exec());
    assert_eq!(
        app.tile_target_panes().len(),
        2,
        "one tile per tab, so one target per tab"
    );
    let targets = app.write_targets_for(b"x");
    assert_eq!(targets, app.tile_target_panes());
    let sibling = splits_panes
        .iter()
        .find(|pane| !targets.contains(pane))
        .copied()
        .expect("the split's other pane is not a tile");
    assert!(
        !targets.contains(&sibling),
        "the tile's sibling received the keystroke: {targets:?}"
    );
    // The tile for tab 0 is the tab's **focused** pane, not the sibling.
    assert!(
        app.visible_panes(WINDOW)
            .iter()
            .any(|vp| vp.tab == 0 && vp.pane != sibling),
        "the tile shows the tab's focused pane"
    );

    // Leaving restores the ordinary window, whose broadcast still walks every pane.
    assert!(app.close_tiles());
    press_and_apply(&mut app, broadcast_chord());
    assert_eq!(
        app.write_targets_for(b"x").len(),
        3,
        "the ordinary window broadcasts to every pane of the selected tabs"
    );
}

/// **Typing in an excluded tile reaches it and every included one** — the second half
/// of the measured rule: the source is always a target, and only *other* excluded tiles
/// are silent.
#[test]
fn typing_in_an_excluded_tile_reaches_it_and_the_selected_tiles() {
    let mut app = an_app(3);
    assert!(app.open_multi_exec());
    click(&mut app, WINDOW, Hit::TileCheck(0));
    assert_eq!(app.broadcast_tabs(), vec![1, 2]);
    // Focus the **excluded** tile and type there.
    click(&mut app, WINDOW, Hit::TileBody(0));
    assert_eq!(
        app.active_pane_index(),
        Some(0),
        "the excluded tile is focused"
    );
    let mut targets = app.write_targets_for(b"echo SOURCE-TOO\r");
    targets.sort_unstable();
    assert_eq!(
        targets,
        vec![0, 1, 2],
        "the tile typed in receives, beside every included tile"
    );
    // The bar counts the sessions a keystroke reaches, source included.
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(3),
        "the source is counted with the selected tabs"
    );

    // On three real shells: all three print the command, the excluded source
    // included.
    write(&mut app, "echo SOURCE-TOO\r");
    let deadline = Duration::from_secs(20);
    for pane in [0usize, 1, 2] {
        assert!(
            pane_prints(&mut app, pane, "SOURCE-TOO", deadline),
            "pane {pane} never printed the command typed in the excluded tile"
        );
    }

    // A **second** excluded tile is silent while the source and the selected tab
    // still receive: only the tile typed in is an extra target.
    click(&mut app, WINDOW, Hit::TileCheck(2));
    assert_eq!(app.broadcast_tabs(), vec![1]);
    let mut targets = app.write_targets_for(b"x");
    targets.sort_unstable();
    assert_eq!(
        targets,
        vec![0, 1],
        "the source and the selected tab, and not the other excluded tile"
    );
}

/// After a host is picked in the sidebar,
/// a click into a **tile** must give up the tree's selection, or every `Enter` typed
/// into the tiles opens a new session to the selected host instead of reaching
/// the terminals. A click into a tile gives the selection up, like a click into
/// the shell.
#[test]
fn a_click_into_a_tile_gives_the_trees_selection_up() {
    let rows = vec![emuterra_ui::chrome::TreeRow {
        depth: 0,
        label: "web-1".to_string(),
        kind: emuterra_ui::chrome::RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    let mut app = an_app(3).with_tree(rows, "hosts".to_string());
    assert!(app.select_row(0), "a host is selected in the sidebar");
    assert!(app.open_multi_exec());
    assert_eq!(app.selected_row(), Some(0));
    click(&mut app, WINDOW, Hit::TileBody(1));
    assert_eq!(
        app.selected_row(),
        None,
        "the click into the tile took the keyboard back from the tree"
    );
    let enter = emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        winit::keyboard::ModifiersState::empty(),
    );
    assert!(
        !app.tree_press(enter),
        "`Enter` is the terminals' again, not the tree's"
    );
}
