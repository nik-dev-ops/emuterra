use super::*;

/// A rectangle of the window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Band {
    /// Whether this band is **not worth drawing**.
    ///
    /// An empty band is a feature, not an accident: every height in the schema can
    /// be 0, and "hide the toolbar" is `ui.toolbar_height = 0`. A `w` or `h` that
    /// came out negative because the window is smaller than the chrome is also
    /// empty, and drawing a negative-height rectangle would put a quad somewhere
    /// nobody intended.
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub(crate) fn at(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Whether `at` is inside this rectangle.
    ///
    /// Half-open, `x <= at.0 < x + w`, for the reason [`hit_map`]'s own note gives:
    /// a zero-width band at `x = 0` must not swallow the point where it starts.
    pub fn contains(&self, at: (f32, f32)) -> bool {
        at.0 >= self.x && at.0 < self.x + self.w && at.1 >= self.y && at.1 < self.y + self.h
    }
}

/// Where every band of the window goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub window: Band,
    pub menu_bar: Band,
    pub toolbar: Band,
    /// The strip of side tabs at `x = 0`, full content height.
    pub side_tabs: Band,
    /// The sidebar's **header** band, at the top of the sidebar and as wide as it:
    /// the search box on the Sessions tab, the tab's name on the others.
    ///
    /// Still named `quick_connect` after the field it once held, which the one
    /// sidebar box replaced; `ui.quick_connect_height` is its height.
    pub quick_connect: Band,
    /// The session tree, below the header band.
    pub sidebar: Band,
    /// The sidebar's right edge as a drag handle, `ui.splitter_hit_px` wide and
    /// **centred** on that edge — so half of it is over the sidebar and half over the
    /// terminal column.
    pub splitter: Band,
    pub tab_bar: Band,
    pub status_bar: Band,
    /// Where the terminal grid goes. Everything else is arranged around this.
    pub terminal: Band,
}
impl Layout {
    /// Every band, one per line, as `name x=… y=… w=… h=…`.
    ///
    /// ## Why this exists
    ///
    /// `ci/mouse-demo.sh` has to click **inside the terminal**, and it used to do it at a
    /// hard-coded coordinate — `700 500` — read off a screenshot of the layout as it was.
    ///
    /// So the script asks the **same** [`layout`] the window draws from, at the size the
    /// window actually is. Rounded to whole pixels, because it is a click position and a
    /// script that needed the tenth of a pixel would be reading something a person could
    /// not act on.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        for (name, b) in [
            ("window", self.window),
            ("menu_bar", self.menu_bar),
            ("toolbar", self.toolbar),
            ("side_tabs", self.side_tabs),
            ("quick_connect", self.quick_connect),
            ("sidebar", self.sidebar),
            ("splitter", self.splitter),
            ("tab_bar", self.tab_bar),
            ("status_bar", self.status_bar),
            ("terminal", self.terminal),
        ] {
            out.push_str(&format!(
                "{name} x={:.0} y={:.0} w={:.0} h={:.0}\n",
                b.x, b.y, b.w, b.h
            ));
        }
        out
    }
}

/// The narrowest a sidebar is shrunk to when the window is small.
pub const SIDEBAR_SHRUNK_MIN: f32 = 180.0;
/// Below this window width the sidebar collapses by itself.
pub const SIDEBAR_AUTO_COLLAPSE: f32 = 480.0;

/// Decides the geometry. No contents, no GPU, no window.
pub fn layout(size: (u32, u32), cfg: &ChromeConfig) -> Layout {
    let w = size.0 as f32;
    let h = size.1 as f32;

    // A band that starts below the window's bottom edge is **zero tall**, not
    // negative and not "as tall as the settings said".
    //
    // This is not a tidy-up. `winit` sends a `Resized` event with the size the
    // window is being mapped at, and a compositor can momentarily report 1x1.
    // A menu bar of 22 px in a 1 px window is a rectangle that runs off the
    // surface: wgpu clips it, but the **renderer** does not know that, and a quad
    // past the edge is how a pass turns into a validation error. Clipping here
    // makes "smaller than the chrome" a normal case instead of a special one.
    //
    // The **origin** is clipped too, not only the size, and L2's
    // `terminal.padding_px` is why that became necessary: an inset of 6 px on each
    // side puts the terminal's left edge at `x = 6` in a 1 px window, and a band
    // whose origin is outside the window is a rectangle drawn off the surface —
    // the exact thing this closure exists to prevent. A band clamped to the window
    // with no room left is empty, and an empty band is a normal, tested state
    // (`Band::is_empty`, and `a_height_of_zero_hides_the_band_and_gives_its_room_to_the_terminal`).
    let clip = |mut b: Band| {
        b.x = b.x.clamp(0.0, w);
        b.y = b.y.clamp(0.0, h);
        b.h = b.h.min((h - b.y).max(0.0));
        b.w = b.w.min((w - b.x).max(0.0));
        b
    };

    let menu_bar = clip(Band::at(0.0, 0.0, w, cfg.menu_bar_height));
    let toolbar = clip(Band::at(0.0, menu_bar.h, w, cfg.toolbar_height));
    // **The full-width quick-connect row is gone**. It used to sit here, across the
    // whole window, and the field it drew was as wide as the window it was searching for
    // a host in. It is now below the sidebar's search row, as wide as the sidebar.: the
    // separate search row above it is gone with the field: the header band holds the one
    // search box.
    let content_top = menu_bar.h + toolbar.h;

    // The strip of side tabs, full content height, at `x = 0`.
    let side_tab_w = cfg.side_tab_width.max(0.0);
    let content_h = (h - content_top).max(0.0);
    let side_tabs = clip(Band::at(0.0, content_top, side_tab_w, content_h));

    // The sidebar cannot be wider than the window, and it must not eat the whole
    // width: a window narrower than `sidebar_width + one cell` has no terminal at
    // all, and a grid of zero columns divides by zero in the renderer.
    //
    // ## The fraction is a **key**, and was a literal
    //
    // The key exists now (`defaults.rs`), and the number that decides how much of a window
    // the sidebar may take is [`crate::splitter::sidebar_limits`] — the **same function**
    // the drag's clamp uses, so "how wide may the sidebar be drawn" and "how wide may it be
    // dragged to" cannot disagree, which is how a person ends up dragging an edge past
    // where it will stop.
    //
    // The reader is `tests/layout_shell.rs::a_window_too_narrow_collapses_the_sidebar_\
    // instead_of_the_grid`, which asserts against `sidebar_width` and not against a
    // fraction, and `tests/splitter.rs::the_max_fraction_is_a_setting_and_not_a_literal`,
    // which is what holds this one.
    //
    // **Only the upper bound is applied here.** The lower bound belongs to the drag — a
    // window whose `ui.sidebar_width` is below 160 is corrected by `Settings::set` before
    // it ever reaches here, and applying the minimum in the layout would make a narrow
    // window's sidebar refuse to give way.
    let (_sidebar_min, sidebar_max) = crate::splitter::sidebar_limits(
        w,
        cfg.sidebar_width_min,
        cfg.sidebar_width_max,
        cfg.sidebar_max_fraction,
    );
    let mut sidebar_w = cfg.sidebar_width.min(sidebar_max).max(0.0);
    // The sidebar shrinks with a small window — at most 40 % of it, but never
    // below SIDEBAR_SHRUNK_MIN — and gives way entirely below SIDEBAR_AUTO_COLLAPSE.
    if w < SIDEBAR_AUTO_COLLAPSE {
        sidebar_w = 0.0;
    } else {
        sidebar_w = sidebar_w.min((w * 0.4).max(SIDEBAR_SHRUNK_MIN));
    }

    // A collapsed sidebar is nothing at all — the side tabs stay, and the terminal takes
    // the whole left column's worth of room. It is applied **here**, before anything is
    // placed, for the same reason the narrow-window rule below is: a band laid out at 320
    // px and then shrunk is a band whose neighbours no longer add up.
    if cfg.sidebar_collapsed {
        sidebar_w = 0.0;
    }

    // "A window narrower than the side tabs plus the minimum sidebar plus one cell
    // collapses the sidebar instead of giving the terminal zero columns".
    //
    // The **sidebar** gives way, never the grid — and the test that says so is
    // `a_window_too_narrow_collapses_the_sidebar_instead_of_the_grid`. The order is
    // deliberate: the check happens before anything is placed, because after placement
    // the bands have to be told the width, and a band that was laid out at 320 px and
    // then shrunk is a band whose neighbours no longer add up to the window.
    //
    // The margin is **inside** the sum, and leaving it out was measured rather than
    // argued: the grid is inset by `terminal.padding_px` on each side, so a window that
    // can hold one cell and nothing else cannot put that cell inside itself. Without
    // the `2 × pad`, a 95 px window kept a 57 px sidebar — `95 × 0.6` — and left the
    // grid **zero** columns, which is the exact failure the rule exists to stop.
    let min_terminal_w = cfg.min_terminal_w.max(0.0);
    let grid_needs = min_terminal_w + 2.0 * cfg.terminal_padding.max(0.0);
    if w < side_tab_w + sidebar_w + grid_needs {
        sidebar_w = 0.0; // the grid keeps its column; the sidebar gives way
    }

    let sidebar_x = side_tab_w;
    let quick_connect = clip(Band::at(
        sidebar_x,
        content_top,
        sidebar_w,
        cfg.quick_connect_height,
    ));
    let tree_height = if cfg.tree_visible_rows == 0 {
        (content_h - quick_connect.h).max(0.0)
    } else {
        ((content_h - quick_connect.h).max(0.0))
            .min(cfg.tree_row_pitch * cfg.tree_visible_rows as f32)
    };
    let sidebar = clip(Band::at(
        sidebar_x,
        content_top + quick_connect.h,
        sidebar_w,
        tree_height,
    ));

    // The splitter, **centred** on the sidebar's right edge rather than beside it. The
    // edge itself is the boundary between two bands, and a drag zone that starts there
    // is a zone a pointer reaches only after it has left the sidebar.
    let edge_x = sidebar_x + sidebar_w;
    let splitter = clip(Band::at(
        edge_x - cfg.splitter_hit_px * 0.5,
        content_top,
        cfg.splitter_hit_px,
        content_h,
    ));

    let right_x = edge_x;
    let right_w = (w - right_x).max(0.0);
    // The tab strip stays at the content top, opposite the sidebar's header band.
    let tab_bar = clip(Band::at(right_x, content_top, right_w, cfg.tab_bar_height));

    // `ui.status_bar` is the **switch** and `ui.status_bar_height` is the height. A
    // false switch gives the band **no height** — the band is empty, nothing is painted
    // in it, and the terminal below gets the space — and the height itself is left as
    // the person set it, so turning the strip back on restores the width and height it
    // had. The default is not repeated here: `status_bar` was already resolved by
    // `ChromeConfig::build`.
    let status_h = if cfg.status_bar {
        cfg.status_bar_height
    } else {
        0.0
    };
    let status_bar = clip(Band::at(
        right_x,
        (h - status_h).max(content_top),
        right_w,
        status_h,
    ));

    // The terminal gets what is left, and **never** a negative height: the bands
    // above and the strip below can add up to more than a small window.
    //
    // Then it is inset by `terminal.padding_px` on all four sides.
    //
    // The inset happens **here** rather than in a painter because this band is the
    // single source of three things: the grid's origin (`l.terminal.x`, which
    // `Chrome.origin` hands the renderer), the grid's size
    // (`app::terminal_grid` → `grid_size(l.terminal.w, l.terminal.h, …)`), and
    // where the chrome may draw. Insetting one of them and not the others is how a
    // window gets 12 px of margin with 100 columns underneath it.
    //
    // The width and the height clamp at **zero** rather than going negative: a
    // padding of 6 in a window 8 px wide would otherwise produce a band of `-4`,
    // and `(w / cell_width).floor()` on a negative width is a negative column
    // count — a grid that cannot be built.
    let pad = cfg.terminal_padding.max(0.0);
    let terminal = clip(Band::at(
        right_x + pad,
        content_top + tab_bar.h + pad,
        (right_w - 2.0 * pad).max(0.0),
        (content_h - tab_bar.h - status_h - 2.0 * pad).max(0.0),
    ));

    Layout {
        window: Band::at(0.0, 0.0, w, h),
        // `window` is the only band that is deliberately not clipped: it is the
        // window, and clipping it to itself is a no-op that reads as a mistake.
        menu_bar,
        toolbar,
        side_tabs,
        quick_connect,
        sidebar,
        splitter,
        tab_bar,
        status_bar,
        terminal,
    }
}

/// The **handle** of a collapsed sidebar (Files redesign, part 8): a small
/// tab on the left edge of the terminal column, centred vertically, that says
/// the sidebar is there and brings it back with a click. Empty while the
/// sidebar is open.
///
/// A sidebar that collapses on its own at a narrow window used to leave
/// nothing on the screen but the side tabs.
pub fn sidebar_handle(l: &Layout, cfg: &ChromeConfig) -> Band {
    if !cfg.sidebar_collapsed || l.splitter.is_empty() {
        return Band::at(0.0, 0.0, 0.0, 0.0);
    }
    let w = cfg.units(4.0) * cfg.scale;
    let h = (cfg.units(12.0) * cfg.scale).min(l.splitter.h);
    let edge_x = l.side_tabs.x + l.side_tabs.w;
    Band::at(edge_x, l.splitter.y + (l.splitter.h - h) * 0.5, w, h)
}

// ---------------------------------------------------------------------------
// L9: the terminal's scrollbar, and the pill that says output arrived (F7)
// ---------------------------------------------------------------------------

/// What the terminal's scrollbar is drawn from, in **lines**.
///
/// Four numbers and a flag, and every one of them is the grid's own answer rather than a
/// counter this window keeps beside the grid: `history` is
/// [`Grid::scrollback_len`](emuterra_termcore::Grid::scrollback_len), `viewport_top` is
/// [`viewport_top`](emuterra_termcore::Grid::viewport_top) and `unseen` is
/// [`unseen_lines`](emuterra_termcore::Grid::unseen_lines).
///
/// ## Why this is a struct and not four arguments of `paint`
///
/// Because three consumers read it and they must not disagree: the painter, the hit map
/// (which is where a click on the bar is decided) and the tests. One value built once per
/// frame by `TerminalApp::frame_parts` is the only way "the bar is drawn here" and "the bar
/// is clickable here" stay the same statement — the reason [`HitMap`] exists at all. One
/// divider between two panes of a split, in the form the **chrome** needs.
///
/// ## Why the chrome has its own struct and not [`crate::split::Divider`]
///
/// Because the two answer different questions. [`crate::split::Divider`] knows the
/// **parent** rectangle, which is what cutting and dragging need; the chrome needs
/// the finished **hit band** and the pane index, which is what painting and hit
/// testing need. Both are three words and a `f32`, and neither can derive the other
/// without the window's config in hand — which a painter does not read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneDivider {
    /// The pane that **owns** the cut — the first pane of its first half.
    ///
    /// **Not** the value of [`Hit::PaneDivider`]: that names the divider by its
    /// **index** in the window's list of dividers, because a tree's two cuts can
    /// share an owner and two targets that carry the same value are one target to
    /// a person.
    pub pane: usize,
    pub axis: crate::split::SplitAxis,
    /// The line's position along `axis`, in window pixels.
    pub at: f32,
    /// `ui.splitter_hit_px` wide and **centred** on `at`, which is the same rule the
    /// sidebar's own splitter is laid out by.
    pub band: Band,
}

/// One visible pane's rectangle, and whether the keyboard is in it.
///
/// ## Why the chrome needs it and not [`crate::split::Divider`]
///
/// Because it answers a different question: where a pane's **scrollbar** goes. A
/// split's active pane can be either half, and the bar has to be drawn against the
/// half it scrolls.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneBand {
    /// The window's pane index.
    pub pane: usize,
    /// The rectangle this pane's grid is laid out in.
    pub band: Band,
    /// Whether this is the pane the keyboard and the caret are in.
    pub active: bool,
    /// The pane's **identity header**, when the tab holds more than one
    /// pane.
    ///
    /// `None` for a single-pane tab and for a tile: there is nothing to tell
    /// apart, and a header would take a row of the grid for nothing.
    pub header: Option<PaneHeader>,
}

/// The strip **above** a split pane's grid that says which session it is.
///
/// ## Why the text is built by the window and not here
///
/// Because the identity is a fact about the **session** — the alias and user a
/// host was dialled with, the shell a local pane runs, the device a serial pane
/// holds — and the painter has no session. The window builds the string once
/// ([`crate::app::TerminalApp::pane_headers`]) and the painter draws it verbatim,
/// so the picture, the accessibility name and the test's expectation are one
/// string and cannot drift.
///
/// The active pane's marker is **part of the text** (a leading `»`), not only a
/// colour: a picture in one colour still says which pane has the keyboard.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneHeader {
    /// The window's pane index — the same index [`PaneBand::pane`] carries.
    pub pane: usize,
    /// The strip's own rectangle, directly above the pane's grid.
    pub band: Band,
    /// The words drawn in it, marker and disconnected note included.
    pub text: String,
    /// Whether the session behind this pane is not connected.
    pub disconnected: bool,
}

/// The terminal's own scrollbar, and what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Scrollbar {
    /// Lines in the scrollback. `0` means there is nothing to scroll.
    pub history: usize,
    /// The grid's rows — how much of the content is on screen at once.
    pub rows: usize,
    /// How far the viewport is from the live bottom, in lines.
    pub viewport_top: usize,
    /// Lines that arrived while the view was away.
    pub unseen: usize,
    /// Whether the bar is drawn **now**, from `terminal.scrollbar` and the fade clock.
    ///
    /// Carried rather than computed here so that a `ChromeState` a test builds says
    /// whether its window draws the bar, exactly as the window's own state does.
    pub visible: bool,
}
impl Scrollbar {
    /// The thumb's `(y, height)` in the track, or `None` when nothing is drawn.
    ///
    /// The one call every consumer makes: [`scroll_thumb`] for the arithmetic and this
    /// for the two questions in front of it — is the bar on screen, and is there anything
    /// to scroll.
    pub fn thumb(&self, track_h: f32, min_thumb: f32) -> Option<(f32, f32)> {
        if !self.visible {
            return None;
        }
        scroll_thumb(
            self.history,
            self.rows,
            self.viewport_top,
            track_h,
            min_thumb,
        )
    }
}

/// The thumb's `(y, height)` **in the track**, in pixels. `None` when there is nothing to
/// scroll.
///
/// `history` is the scrollback, `rows` the grid, `viewport_top` how far the view is from
/// the live bottom, `track_h` the track's height and `min_thumb` the smallest thumb worth
/// drawing.
///
/// ## The two halves, and they are not the same arithmetic
///
/// The **height** is the fraction of the content on screen — `rows / (history + rows)` of
/// the track — clamped at `min_thumb` from below and at the track from above. The
/// **position** is the fraction of the way through the *scroll range*, which is `history`
/// lines and not `history + rows`: at `viewport_top = 0` the thumb is at the bottom of the
/// track, and at `viewport_top = history` it is at the top, one line apart being the whole
/// of the last line's travel.
///
/// Using the content fraction for both would make the thumb sit at
/// `rows / (history + rows)` of the travel above the bottom **in a window that is not
/// scrolled back at all**, which is the state a terminal spends nearly all its time in.
///
/// ## Why `min_thumb` exists, and 50 000 is the number that proves it
///
/// `terminal.scrollback_lines` defaults to 50 000 and 24 rows of that on a 300 px track is
/// **0.19 px**: a thumb thinner than a pixel, which cannot be seen and cannot be grabbed.
/// The minimum is what keeps the bar a control when the history is worth using, and it is
/// the reason [`viewport_for_track_y`] takes the same number.
pub fn scroll_thumb(
    history: usize,
    rows: usize,
    viewport_top: usize,
    track_h: f32,
    min_thumb: f32,
) -> Option<(f32, f32)> {
    if history == 0 || rows == 0 || track_h <= 0.0 {
        return None;
    }
    let content = (history + rows) as f32;
    let thumb = (track_h * rows as f32 / content)
        .max(min_thumb.max(0.0))
        .min(track_h);
    let travel = (track_h - thumb).max(0.0);
    let scrolled_back = viewport_top.min(history);
    // `(history - scrolled_back) / history`, and **not** `viewport_top / content`: at the
    // live bottom this is `1.0` — the bottom of the track — which is what the name says.
    let y = travel * (history - scrolled_back) as f32 / history as f32;
    Some((y, thumb))
}

/// The `viewport_top` a pointer at `y` **in the track** asks for.
///
/// The exact inverse of [`scroll_thumb`], and the pointer's position is the **centre** of
/// the thumb rather than its top edge, which is what makes grabbing a thumb feel like
/// grabbing it: the thumb follows the pointer and its middle stays under the finger.
///
/// `min_thumb` is the same number [`scroll_thumb`] is given, and it has to be: the travel
/// is `track_h - thumb`, so a function that computed the thumb *without* the minimum would
/// map a `y` onto a shorter travel and land on a different line than the thumb it is
/// answering for. That is only visible where the minimum is in force — a large history —
/// which is why `dragging_the_thumb_to_the_top_reaches_the_oldest_line` checks 50 000
/// lines and not only 400.
///
/// A pointer outside the track is clamped to its nearest end, because a pointer can leave
/// a 6 px band mid-drag and the answer has to stay the end it left towards.
pub fn viewport_for_track_y(
    history: usize,
    rows: usize,
    y: f32,
    track_h: f32,
    min_thumb: f32,
) -> usize {
    if history == 0 {
        return 0;
    }
    let thumb = match scroll_thumb(history, rows, 0, track_h, min_thumb) {
        // `scroll_thumb` only answers `None` for a zero history (handled above) or an
        // empty track, and an empty track cannot be dragged — so this arm is the
        // "nothing to scroll" answer rather than a guess.
        None => return 0,
        Some((_, thumb)) => thumb,
    };
    let travel = (track_h - thumb).max(0.0);
    if travel <= 0.0 {
        // A thumb that fills the track is the whole of the scrollback on screen: the view
        // is either at the bottom or nowhere else, and the nowhere else is the top.
        return history;
    }
    let top = (y - thumb * 0.5).clamp(0.0, travel);
    let fraction = top / travel;
    // **Rounded, and the rounding is the risk.** The tree scrollbar once
    // left one session of 81 unreachable because the last whole row was 892 px away from
    // 892.5, so the clamp floored it out of existence. `f32::round` rather than `floor`:
    // the nearest line is the one a person pointing at a thumb means, and the extreme is
    // reached exactly at both ends of the track.
    let offset = (fraction * history as f32)
        .round()
        .clamp(0.0, history as f32) as usize;
    history - offset
}

/// Whether the terminal's bar is drawn now.
///
/// `mode` is `terminal.scrollbar` as the schema spells it, `scrolled_back` whether the
/// view is away from the live bottom, `ms_since_scroll` the age of the last scroll gesture
/// and `fade_ms` `terminal.scrollbar_fade_ms`.
///
/// | mode | at the bottom | scrolled back |
/// |---|---|---|
/// | `auto` | for `fade_ms` after a scroll | always |
/// | `always` | always | always |
/// | `never` | never | never |
///
/// **`auto` is an overlay bar**, which is the whole reason this function exists rather
/// than a boolean in the painter: a reader who is not scrolled back has no use for the
/// bar, and a 6 px stripe sitting over the right-hand margin of a grid is a stripe
/// somebody eventually screenshots and asks about.
///
/// A scrolled-back view keeps it **whatever the clock says**. A bar that faded out under a
/// reader who is ten screens up is the one case where the bar was needed.
///
/// Anything the schema does not list falls through to `auto`: the schema is a constrained
/// enum, so a mode that is not one of the three can only come from a hand-edited file, and
/// the shipping behaviour is a better answer than no bar.
pub fn scrollbar_visible(
    mode: &str,
    scrolled_back: bool,
    ms_since_scroll: u64,
    fade_ms: u64,
) -> bool {
    match mode {
        "always" => true,
        "never" => false,
        _ => scrolled_back || ms_since_scroll < fade_ms,
    }
}

/// The terminal's bar: the **right-hand padding** of the terminal band.
///
/// ## Why the padding and not over the grid
///
/// `l.terminal` is already inset by `terminal.padding_px` on all four sides, so the strip
/// between its right edge and the tab strip's is exactly the margin L2 put there. The bar
/// goes **in the margin**: a scrollbar drawn over the grid covers the last column of text,
/// which is the column a long command line ends in.
///
/// `min(cfg.scrollbar_width, cfg.terminal_padding)` is what enforces that. A person who
/// sets `ui.scrollbar_width = 16` with the default 6 px of padding gets 6 px, and the
/// reason is written down here rather than left as a surprise: the padding is what the bar
/// is allowed to occupy, and there is no second place for it to go.
///
/// A window with `terminal.padding_px = 0` therefore has **no bar**, and an empty band is
/// the tested way to say so — the same way a zero-height band is.
pub fn scrollbar_track(l: &Layout, cfg: &ChromeConfig) -> Band {
    scrollbar_track_in(l.terminal, cfg)
}

/// [`scrollbar_track`] against `band` rather than against the whole terminal band.
///
/// `None` (no pane, the Home tab) falls back to the whole band, which is what it was
/// before.
pub fn scrollbar_track_in(band: Band, cfg: &ChromeConfig) -> Band {
    let w = cfg
        .scrollbar_width
        .max(0.0)
        .min(cfg.terminal_padding.max(0.0));
    Band::at(band.x + band.w, band.y, w, band.h)
}

/// The band the **active** pane's grid is drawn in, or the whole terminal band.
///
/// The one place that decides, so the painter, the hit map and the pill cannot be
/// looking at three different rectangles.
pub fn active_pane_band(state: &ChromeState<'_>, l: &Layout) -> Band {
    state
        .pane_bands
        .iter()
        .find(|p| p.active)
        .map_or(l.terminal, |p| p.band)
}

/// A list's **scrollbar thumb** in its track: a stadium whose length is the
/// share of the rows that is shown and whose place is the share above it.
/// Nothing is drawn when every row fits.
pub(super) fn paint_list_thumb(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    track: Band,
    total: usize,
    shown: usize,
    first: usize,
) {
    if track.is_empty() || shown == 0 || total <= shown {
        return;
    }
    let thumb = (track.h * shown as f32 / total as f32)
        .max(cfg.tree_row_height)
        .min(track.h);
    let travel = (track.h - thumb).max(0.0);
    let y = travel * first.min(total - shown) as f32 / (total - shown) as f32;
    c.rects.push(
        Rect::solid(track.x, track.y + y, track.w, thumb, cfg.text_muted).rounded(track.w * 0.5),
    );
}

/// Draws the terminal's scrollbar and the *↓ N new lines* pill.
///
/// ## The bar is a **thumb and nothing else**
///
/// There is no track rectangle, because the strip the bar lives in is the window's own
/// `surface_2` (the padding L2 left is not filled by anything) and a `surface_2` track
/// would be invisible. The tree's bar does draw a track, over `surface_1`.
///
/// ## Three colours, all of them roles that are audited against the surface they sit on
///
/// `text_muted` at rest — the pair `themes.rs` holds at 4.5:1 on `surface_2` —
/// `text_primary` under the pointer, and `accent` while the thumb is held, which is the
/// one place a dragged thumb is `accent` in the window and the reason it is worth having:
/// the bar is the only control in this window whose **drag** is invisible otherwise.
///
/// The pill is `accent_muted` with `text_on_accent` on it. On hover it takes `accent`,
/// which is the second audited `text_on_accent` pair; pressed, it takes the ordinary
/// [`surface_for`] answer so a held pill reads as held. Draws the line between two panes.
///
/// ## The same four lines of drawing the sidebar's splitter gets
///
/// The look is deliberately identical to [`paint_sidebar`]'s splitter line. Two edges
/// that drag the same way and look the same are two instances of one design; a cut that
/// looked like a different control would be read as something else to click on.
///
/// The line is `cfg.border_px` wide and **centred on `at`**, not filling the hit
/// band, for the reason the sidebar's is: the band is `ui.splitter_hit_px` wide so
/// that a 6 px target is reachable, and drawing a 6 px line would put a grey stripe
/// down the middle of the window.
pub(super) fn paint_pane_dividers(c: &mut Chrome, cfg: &ChromeConfig, state: &ChromeState<'_>) {
    if cfg.border_px <= 0.0 {
        return;
    }
    let w = cfg.border_px;
    // The **index in the list**, and not the pane that owns the cut: the hit map
    // names a divider by that index (the two can share an owner), and the painter
    // must ask the same question the hit map answered.
    for (index, d) in state.dividers.iter().enumerate() {
        if d.band.is_empty() {
            continue;
        }
        let held = state.pressed == Some(Hit::PaneDivider(index));
        let on_it = held || state.hovered == Some(Hit::PaneDivider(index));
        let line = match d.axis {
            crate::split::SplitAxis::Vertical => Band::at(d.at - w * 0.5, d.band.y, w, d.band.h),
            crate::split::SplitAxis::Horizontal => Band::at(d.band.x, d.at - w * 0.5, d.band.w, w),
        };
        fill(c, &line, if on_it { cfg.accent } else { cfg.border });
    }
}

pub(super) fn paint_scrollbar(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    let pane_band = active_pane_band(state, l);
    let track = scrollbar_track_in(pane_band, cfg);
    // Nothing to scroll, or `terminal.scrollbar` says it is not on screen now. `thumb`
    // answers both, which is why it is the one call: a painter that asked the two
    // questions separately could draw a thumb the click handler does not know about.
    if let Some((y, h)) = state.scrollbar.thumb(track.h, cfg.tree_row_height) {
        if !track.is_empty() {
            let i = crate::look::interaction_of(&Hit::Scrollbar, state, true);
            let color = match i {
                crate::look::Interaction::Pressed => cfg.accent,
                crate::look::Interaction::Rest => cfg.text_muted,
                // Hover, and `Focused` — which a mouse never reaches and the bar does not
                // draw. Both are the brighter text, which is the whole of the difference.
                _ => cfg.text_primary,
            };
            c.rects.push(
                Rect::solid(track.x, track.y + y, track.w, h, color)
                    // **Half the width**, so the thumb is a **stadium**: a 6 px bar with
                    // rounded ends reads as a scrollbar, and a square one reads as a
                    // misaligned rectangle. `rounded_coverage`'s doc says why the radius
                    // is not clamped to half the smaller side — a radius *larger* than that
                    // is the stadium every rounded-rect implementation draws.
                    .rounded(cfg.scrollbar_width * 0.5),
            );
        }
    }

    // The pill, over the grid's bottom-right corner, only when there is something to
    // say. Over the **active pane's** corner, for the same reason the track moved: the
    // pill jumps the view it belongs to.
    let mut pane_layout = *l;
    pane_layout.terminal = pane_band;
    let Some(band) = new_lines_pill(&pane_layout, cfg, m, state.scrollbar.unseen) else {
        return;
    };
    let i = crate::look::interaction_of(&Hit::JumpToBottom, state, true);
    let (fill, text) = match i {
        crate::look::Interaction::Hover | crate::look::Interaction::Focused => {
            (cfg.accent, cfg.text_on_accent)
        }
        crate::look::Interaction::Pressed => (cfg.sunken, cfg.text_primary),
        crate::look::Interaction::Rest | crate::look::Interaction::Disabled => {
            (cfg.accent_muted, cfg.text_on_accent)
        }
    };
    c.rects
        .push(Rect::solid(band.x, band.y, band.w, band.h, fill).rounded(cfg.corner_radius));
    let label = new_lines_label(state.scrollbar.unseen).unwrap_or_default();
    c.labels.push(Label {
        x: text_x(&band, m.width(&label)),
        y: text_y(&band, m),
        text: label,
        color: text,
        face: FaceId::UI,
        px: m.px,
    });
}
