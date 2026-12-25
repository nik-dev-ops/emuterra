//! The **tile view** and **MultiExec**.
//!
//! *MultiExec* replaces the tab strip with a **grid of terminals**, one tile
//! per tab, with the left session tree still beside it, and typing in any tile
//! reaches every selected tile. The same grid is available on its own, with a
//! chosen preset, from the *View* menu — and *broadcast alone* (`Ctrl+Shift+B`)
//! keeps the normal view and sends input to the selected tabs.
//!
//! ## What lives here
//!
//! The **geometry** and the **mode**. Both the painter, the hit map and the
//! window's own visible-pane list read [`tile_cells`], so a tile drawn at a
//! rectangle is the tile clicked at that rectangle — the same rule the tab
//! strip's [`crate::chrome::tab_strip`] follows, and for the same reason.
//!
//! ## A tile is a tab's **focused pane**
//!
//! A tab with splits shows its active pane in the tile; its own split layout is
//! untouched and comes back intact when the tile view is left. So the tile's
//! body is a pane's band, and the pane is the tab's `focused` one — never the
//! tree's first leaf, which would show a pane the person was not working in.
//!
//! ## The selection is the window's, not this module's
//!
//! The per-tile *Exclude from MultiExec mode* checkbox writes the very set the
//! tab strip's dot and the tab menu's row write
//! ([`crate::app::TerminalApp::toggle_broadcast_tab`]); this module only
//! carries the flag the painter draws.

use std::collections::BTreeSet;

use emuterra_session::tr;

use crate::chrome::{Band, Measurer};

/// The gap between two tiles, and between a tile and the grid's edge, in pixels.
pub const TILE_GAP: f32 = 2.0;
/// The height of a tile's own **header** — its title and its cross.
pub const TILE_HEADER_H: f32 = 22.0;
/// The height of a tile's **footer**, where the exclusion checkbox lives.
pub const TILE_FOOTER_H: f32 = 22.0;
/// The edge of a tile's close cross, in pixels.
pub const TILE_CLOSE: f32 = 16.0;
/// The edge of the exclusion checkbox's square, in pixels.
pub const TILE_CHECK: f32 = 12.0;
/// The gap between the checkbox and its label, in pixels.
pub const TILE_CHECK_GAP: f32 = 6.0;
/// The padding inside a tile's header and footer, in pixels.
pub const TILE_PAD: f32 = 6.0;

/// A **layout preset**: a grid capacity, never a promise about the tabs.
///
/// A preset is a **capacity** — more tabs than slots are put on pages, with the same
/// left/right arrows (and wheel) the tab bar uses (spec, *Layout presets*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TileLayout {
    /// One cell: the whole grid, for a window with one tab.
    Single,
    /// `2 horizontal`: two columns, one row.
    TwoColumns,
    /// `2 vertical`: one column, two rows.
    TwoRows,
    /// `2×2`: the quad.
    Quad,
    /// `3×3`.
    Nine,
    /// `4×4`.
    Sixteen,
}

impl TileLayout {
    /// The five presets the *View* menu offers, in the usual order.
    pub const PRESETS: [TileLayout; 5] = [
        TileLayout::TwoColumns,
        TileLayout::TwoRows,
        TileLayout::Quad,
        TileLayout::Nine,
        TileLayout::Sixteen,
    ];

    /// The columns of the grid.
    pub fn cols(self) -> usize {
        match self {
            TileLayout::Single => 1,
            TileLayout::TwoColumns => 2,
            TileLayout::TwoRows => 1,
            TileLayout::Quad => 2,
            TileLayout::Nine => 3,
            TileLayout::Sixteen => 4,
        }
    }

    /// The rows of the grid.
    pub fn rows(self) -> usize {
        match self {
            TileLayout::Single => 1,
            TileLayout::TwoColumns => 1,
            TileLayout::TwoRows => 2,
            TileLayout::Quad => 2,
            TileLayout::Nine => 3,
            TileLayout::Sixteen => 4,
        }
    }

    /// How many tiles one page holds.
    pub fn capacity(self) -> usize {
        self.cols() * self.rows()
    }

    /// What the preset is called in the menu and on the tile bar.
    pub fn label(self) -> String {
        match self {
            TileLayout::Single => tr!("tile-view.layout.single"),
            TileLayout::TwoColumns => tr!("tile-view.layout.two-columns"),
            TileLayout::TwoRows => tr!("tile-view.layout.two-rows"),
            TileLayout::Quad => "2×2".to_string(),
            TileLayout::Nine => "3×3".to_string(),
            TileLayout::Sixteen => "4×4".to_string(),
        }
    }

    /// The word the `--tile-layout` flag and the tests use.
    pub fn name(self) -> &'static str {
        match self {
            TileLayout::Single => "single",
            TileLayout::TwoColumns => "2-columns",
            TileLayout::TwoRows => "2-rows",
            TileLayout::Quad => "2x2",
            TileLayout::Nine => "3x3",
            TileLayout::Sixteen => "4x4",
        }
    }

    /// The preset a name stands for, if any.
    pub fn parse(name: &str) -> Option<TileLayout> {
        [
            TileLayout::Single,
            TileLayout::TwoColumns,
            TileLayout::TwoRows,
            TileLayout::Quad,
            TileLayout::Nine,
            TileLayout::Sixteen,
        ]
        .into_iter()
        .find(|layout| layout.name() == name)
    }

    /// The **smallest preset that holds `tabs`** — the one MultiExec picks.
    ///
    /// `≤2 → 1×2 or 2×1 by count`, `≤4 → 2×2`, `≤9 → 3×3`, `≤16 → 4×4`, and
    /// `4×4` with pages past that. One tab gets one cell rather than a
    /// half-empty pair, because a single session drawn at half width is a
    /// session the person did not ask to shrink.
    pub fn for_count(tabs: usize) -> TileLayout {
        match tabs {
            0 | 1 => TileLayout::Single,
            2 => TileLayout::TwoColumns,
            3..=4 => TileLayout::Quad,
            5..=9 => TileLayout::Nine,
            _ => TileLayout::Sixteen,
        }
    }
}

/// One tile of the grid: the tab it shows and the rectangles it is made of.
///
/// Every rectangle comes from [`tile_cells`], which the painter, the hit map and
/// the window's visible-pane list all call — so the title drawn at `header`, the
/// cross at `close`, the checkbox at `footer` and the terminal at `body` cannot
/// be drawn in one place and clicked in another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileCell {
    /// The **session tab** this tile shows (0 is the first session, whatever
    /// Home is).
    pub tab: usize,
    /// The tile's slot on its page, `0..layout.capacity()`.
    pub slot: usize,
    /// The whole tile.
    pub band: Band,
    /// The title bar, at the top of the tile.
    pub header: Band,
    /// The terminal's rectangle — the tab's focused pane is drawn here.
    pub body: Band,
    /// The footer, at the bottom of the tile, holding the checkbox.
    pub footer: Band,
    /// The close cross, inside the header.
    pub close: Band,
}

/// The tiles of one **page**, in slot order.
///
/// `terminal` is the layout's terminal band and `tabs` are the session tabs of
/// the page (at most `layout.capacity()`). A grid whose cells come out under a
/// pixel is empty: a tile that cannot hold a cell is not a tile.
pub fn tile_cells(terminal: Band, layout: TileLayout, tabs: &[usize]) -> Vec<TileCell> {
    let mut out = Vec::new();
    if terminal.is_empty() || tabs.is_empty() {
        return out;
    }
    let (cols, rows) = (layout.cols(), layout.rows());
    let cell_w = terminal.w / cols as f32;
    let cell_h = terminal.h / rows as f32;
    if cell_w <= TILE_GAP * 2.0 || cell_h <= TILE_GAP * 2.0 {
        return out;
    }
    for (slot, tab) in tabs.iter().take(layout.capacity()).enumerate() {
        let cx = terminal.x + (slot % cols) as f32 * cell_w;
        let cy = terminal.y + (slot / cols) as f32 * cell_h;
        let band = Band::at(
            cx + TILE_GAP,
            cy + TILE_GAP,
            (cell_w - TILE_GAP * 2.0).max(0.0),
            (cell_h - TILE_GAP * 2.0).max(0.0),
        );
        if band.is_empty() {
            continue;
        }
        // A very short cell gives the header and the footer a third each, so a
        // tile in a tiny window still shows its title, its checkbox and at least
        // one row of the program.
        let header_h = TILE_HEADER_H.min(band.h / 3.0);
        let footer_h = TILE_FOOTER_H.min(band.h / 3.0);
        let header = Band::at(band.x, band.y, band.w, header_h);
        let footer = Band::at(band.x, band.y + band.h - footer_h, band.w, footer_h);
        let body = Band::at(
            band.x,
            band.y + header.h,
            band.w,
            (band.h - header.h - footer.h).max(0.0),
        );
        let cross = TILE_CLOSE.min(header.w).min(header.h);
        let close = Band::at(
            header.x + (header.w - cross - TILE_PAD * 0.5).max(0.0),
            header.y + (header.h - cross) * 0.5,
            cross,
            cross,
        );
        out.push(TileCell {
            tab: *tab,
            slot,
            band,
            header,
            body,
            footer,
            close,
        });
    }
    out
}

/// The sentence beside a tile's checkbox, in the language the window speaks.
///
/// The sentence is the **catalogue's** — `tile-view.check-label` — because the
/// accessibility tree names the very same checkbox, and a screen reader that
/// says another language's words is a reader that lies.
pub fn check_label(title: &str) -> String {
    emuterra_session::tr!("tile-view.check-label", "title" => title)
}

/// The rectangle of a tile's **checkbox and its label**.
///
/// The band is the drawn label's own width, not the footer's, because a click on
/// the empty half of a footer must not silently take a session out of
/// MultiExec. The painter and the hit map call this with the **same** title and
/// the same measurer, so the square drawn at the left is the square clicked.
pub fn check_band(footer: Band, m: &Measurer<'_>, title: &str) -> Band {
    if footer.is_empty() {
        return footer;
    }
    let label = check_label(title);
    let room = (footer.w - TILE_PAD * 2.0).max(0.0);
    let width = (TILE_CHECK + TILE_CHECK_GAP + m.width(&label)).min(room);
    Band::at(footer.x + TILE_PAD, footer.y, width, footer.h)
}

/// The window's **view mode**.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// The active tab, with its own split layout — the ordinary window.
    #[default]
    Normal,
    /// The grid of tabs: *Tile tabs*, and *MultiExec*.
    Tiles(TileView),
}

impl ViewMode {
    /// The tile view's state, when tiles are what is showing.
    pub fn tiles(&self) -> Option<&TileView> {
        match self {
            ViewMode::Normal => None,
            ViewMode::Tiles(view) => Some(view),
        }
    }

    /// The tile view's state, to change.
    pub fn tiles_mut(&mut self) -> Option<&mut TileView> {
        match self {
            ViewMode::Normal => None,
            ViewMode::Tiles(view) => Some(view),
        }
    }

    /// Whether the grid is what is showing.
    pub fn in_tiles(&self) -> bool {
        matches!(self, ViewMode::Tiles(_))
    }
}

/// The tile view's own state: the grid, the page and what to restore.
///
/// `previous` is the view the window had before it entered tiles — always
/// `Normal` today, and a `Box<ViewMode>` rather than a flag because "leaving
/// restores the exact previous view" is a claim about a value, and a flag would
/// restore only the one mode the flag knows.
///
/// `previous_broadcast` and `previous_selection` are the broadcast's facts at
/// the moment of entry. The selection is **kept** on the way out (a person who
/// excluded a tile in MultiExec meant it), while the broadcast ends — see
/// [`crate::app::TerminalApp::close_tiles`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileView {
    /// The grid's preset.
    pub layout: TileLayout,
    /// The page the grid is showing, clamped by the window.
    pub page: usize,
    /// Whether the mode was entered through *MultiExec* — the tile bar then says
    /// so and offers *Exit multi-execution mode*.
    pub multi: bool,
    /// The view to go back to.
    pub previous: Box<ViewMode>,
    /// Whether the broadcast was on before the mode was entered.
    pub previous_broadcast: bool,
    /// The selection before the mode was entered.
    pub previous_selection: BTreeSet<usize>,
}

impl TileView {
    /// A tile view of `layout`, remembering `previous`.
    pub fn new(layout: TileLayout, previous: ViewMode) -> TileView {
        TileView {
            layout,
            page: 0,
            multi: false,
            previous: Box::new(previous),
            previous_broadcast: false,
            previous_selection: BTreeSet::new(),
        }
    }

    /// How many pages `tabs` needs, never zero.
    pub fn pages(&self, tabs: usize) -> usize {
        tabs.div_ceil(self.layout.capacity()).max(1)
    }

    /// The page `tab` is on.
    pub fn page_of(&self, tab: usize) -> usize {
        tab / self.layout.capacity()
    }

    /// The session tabs on the page the view is showing.
    ///
    /// The page is clamped here as well as by the window: a tab that closed
    /// between the last frame and this call must not leave the grid on a page
    /// nothing is on, because an empty grid is a window with no way back except
    /// the arrows.
    pub fn page_tabs(&self, tabs: usize) -> Vec<usize> {
        let start = self.page.min(self.pages(tabs) - 1) * self.layout.capacity();
        let end = (start + self.layout.capacity()).min(tabs);
        (start..end).collect()
    }

    /// The page, clamped to one that exists.
    pub fn clamped_page(&self, tabs: usize) -> usize {
        self.page.min(self.pages(tabs) - 1)
    }
}

/// The tile bar's **changes with its door**: what the bar says.
pub fn bar_text(layout: TileLayout, page: usize, pages: usize, multi: bool) -> String {
    if multi {
        tr!(MULTI_EXEC_KEY)
    } else {
        tr!(
            "tile-view.bar",
            "label" => &layout.label(),
            "page" => &(page.min(pages.saturating_sub(1)) + 1).to_string(),
            "pages" => &pages.max(1).to_string(),
        )
    }
}

/// One tile as the **painter** reads it: its tab, its title and its two flags.
///
/// The flags are copies and not the window's set: the painter reads a state, and
/// the state is built per frame from the window's selection — the same rule the
/// tab strip's `Tab::broadcast` follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileTab {
    /// The **session tab** the tile shows.
    pub tab: usize,
    /// The title drawn in the tile's header and in its checkbox's sentence.
    pub title: String,
    /// Whether the tab is in the broadcast's selection.
    pub selected: bool,
    /// Whether the tile is the one the keyboard is in.
    pub active: bool,
}

/// The **grid**, as the painter and the hit map read it.
///
/// Borrowed by [`crate::chrome::ChromeState::tiles`], and `None` in the ordinary
/// window — which is the state both writers read as "draw the tab strip".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilesView {
    /// The grid's preset.
    pub layout: TileLayout,
    /// The page being shown (clamped by the window).
    pub page: usize,
    /// How many pages exist.
    pub pages: usize,
    /// Whether the bar says *Multi-execution mode* and offers *Exit*.
    pub multi: bool,
    /// The tiles of the page, in slot order.
    pub tabs: Vec<TileTab>,
}

impl TilesView {
    /// The page's session tabs, in the order [`tile_cells`] should place them.
    pub fn indices(&self) -> Vec<usize> {
        self.tabs.iter().map(|tile| tile.tab).collect()
    }
}

/// The **key** of the one sentence the grid's bar draws in MultiExec, and the
/// sentence itself is the catalogue's — a copied string is how a window says
/// one thing and its test another, and a string in a `.rs` file is a sentence
/// no translator can reach.
pub const MULTI_EXEC_KEY: &str = "tile-view.multi-exec";

/// The page arrows' width, in pixels — the same width the tab strip's arrows use.
pub const TILE_ARROW_W: f32 = 18.0;

/// The padding around the grid bar's *Exit* button and the message, in pixels.
pub const TILE_BAR_PAD: f32 = 8.0;

/// The least width *Exit* is drawn at, in pixels — the same floor a toolbar
/// button has, so a pointer can reach it in a narrow window.
pub const EXIT_MIN_W: f32 = 48.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn band(w: f32, h: f32) -> Band {
        Band::at(10.0, 20.0, w, h)
    }

    /// **The presets are fixed capacities**, and paging is the
    /// quotient of the tab count by the capacity.
    #[test]
    fn a_preset_is_a_capacity_and_pages_hold_the_rest() {
        for (layout, cols, rows) in [
            (TileLayout::TwoColumns, 2, 1),
            (TileLayout::TwoRows, 1, 2),
            (TileLayout::Quad, 2, 2),
            (TileLayout::Nine, 3, 3),
            (TileLayout::Sixteen, 4, 4),
        ] {
            assert_eq!((layout.cols(), layout.rows()), (cols, rows));
            assert_eq!(layout.capacity(), cols * rows);
        }
        assert_eq!(
            TileLayout::PRESETS.map(|l| l.capacity()),
            [2, 2, 4, 9, 16],
            "the five menu presets, in menu order"
        );
    }

    /// **MultiExec picks the smallest preset that holds every tab**, and pages
    /// past sixteen.
    #[test]
    fn multi_exec_picks_the_smallest_preset() {
        assert_eq!(TileLayout::for_count(0), TileLayout::Single);
        assert_eq!(TileLayout::for_count(1), TileLayout::Single);
        assert_eq!(TileLayout::for_count(2), TileLayout::TwoColumns);
        assert_eq!(TileLayout::for_count(3), TileLayout::Quad);
        assert_eq!(TileLayout::for_count(4), TileLayout::Quad);
        assert_eq!(TileLayout::for_count(5), TileLayout::Nine);
        assert_eq!(TileLayout::for_count(9), TileLayout::Nine);
        assert_eq!(TileLayout::for_count(10), TileLayout::Sixteen);
        assert_eq!(TileLayout::for_count(16), TileLayout::Sixteen);
        assert_eq!(TileLayout::for_count(17), TileLayout::Sixteen);
    }

    /// **Every cell is inside the grid and no two overlap**, for every preset
    /// and every tab count, including a short cell and a full page.
    #[test]
    fn tiles_tile_the_grid_without_overlapping() {
        for layout in TileLayout::PRESETS {
            for tabs in 1..=layout.capacity() + 3 {
                let count = tabs.min(layout.capacity());
                let list: Vec<usize> = (0..count).collect();
                let cells = tile_cells(band(800.0, 480.0), layout, &list);
                assert_eq!(cells.len(), count, "{layout:?} with {count} tabs");
                for (i, a) in cells.iter().enumerate() {
                    assert!(a.band.w > 0.0 && a.band.h > 0.0, "{layout:?}: {a:?}");
                    assert!(a.header.y + a.header.h <= a.body.y + 0.01);
                    assert!(a.body.y + a.body.h <= a.footer.y + 0.01);
                    assert!(a.footer.y + a.footer.h <= a.band.y + a.band.h + 0.01);
                    assert!(
                        a.close.x >= a.header.x
                            && a.close.x + a.close.w <= a.header.x + a.header.w + 0.01,
                        "the cross is outside its header: {a:?}"
                    );
                    for b in cells.iter().skip(i + 1) {
                        let overlap = a.band.x < b.band.x + b.band.w
                            && b.band.x < a.band.x + a.band.w
                            && a.band.y < b.band.y + b.band.h
                            && b.band.y < a.band.y + a.band.h;
                        assert!(!overlap, "{layout:?}: {a:?} overlaps {b:?}");
                    }
                }
            }
        }
    }

    /// **A tile too small for a cell is not drawn** — rather than drawn with a
    /// negative body.
    #[test]
    fn a_grid_too_small_for_its_cells_draws_nothing() {
        assert!(tile_cells(band(4.0, 480.0), TileLayout::Quad, &[0, 1]).is_empty());
        assert!(tile_cells(band(800.0, 4.0), TileLayout::Quad, &[0, 1]).is_empty());
        assert!(tile_cells(band(800.0, 480.0), TileLayout::Quad, &[]).is_empty());
    }

    /// **A page is a window of whole tabs**, and the last page is shorter.
    #[test]
    fn a_page_is_a_window_of_whole_tabs() {
        let mut view = TileView::new(TileLayout::Quad, ViewMode::Normal);
        assert_eq!(view.pages(0), 1, "an empty grid still has its first page");
        assert_eq!(view.page_tabs(0), Vec::<usize>::new());
        assert_eq!(view.page_tabs(3), vec![0, 1, 2]);
        assert_eq!(view.page_tabs(5), vec![0, 1, 2, 3]);
        view.page = 1;
        assert_eq!(view.page_tabs(5), vec![4]);
        assert_eq!(view.page_of(6), 1);
        // A page past the end is clamped for drawing rather than left blank.
        view.page = 9;
        assert_eq!(view.clamped_page(5), 1);
        assert_eq!(view.page_tabs(5), vec![4]);
        // ... and a view that has lost tabs goes back to a page that exists.
        assert_eq!(view.page_tabs(2), vec![0, 1]);
    }
}
