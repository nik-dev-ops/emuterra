//! The caret: four shapes, a blink phase, and the rectangles that draw them.
//!
//! # Why this is a file of pure functions
//!
//! The cursor is the one thing in the terminal that changes **on its own**. Every
//! other element is drawn because something happened — output arrived, the window
//! resized, the pointer moved — and the cursor changes twice a second while
//! nothing at all happens. Two consequences, and both are why this module exists
//! separately from `app.rs`:
//!
//! * The decision ("four rectangles, a bar and an outline") has to be testable
//!   **without a display server**, or every rule in it is a rule only a person
//!   with a window can check.
//! * The **cost** of getting the redraw wrong is measured, so "when does the
//!   cursor ask for a frame" is a function with an answer, not a branch somebody
//!   reads once.
//!
//! # What is decided here and what is not
//!
//! [`cursor_rects`] decides the **shape** and the **visibility phase**;
//! [`blink_on`] decides whether this instant is a lit one. The window owns the two
//! facts neither can see: when the last keystroke arrived, and whether the window
//! has the keyboard. [`CursorConfig`] is the schema's half of the answer, handed
//! over by `main.rs` for the reason every other value is.
//!
//! # The thickness
//!
//! `thickness` is a parameter and not a constant, and the window passes
//! `terminal.decor_thickness_px` — the schema's own "how thick a drawn rule is".
//! A bar cursor **is** a rule standing on end and an underline cursor **is** a
//! rule on its side, so the number that already governs underlines and strikeouts
//! governs them, and a person who wants a fatter caret already has the key.
//! Nothing here divides the cell by a number of its own.

use std::time::Duration;

use emuterra_session::Settings;

/// The four shapes `terminal.cursor_style` allows.
///
/// `ALL` exists so the enum and the schema's `allowed` list can be compared by a
/// test rather than by eye: they are the same fact written in two crates, and
/// `every_cursor_style_in_the_schema_draws_a_different_shape` is what says they
/// agree. Adding a variant without adding it to `defaults.rs` fails there; adding
/// a name to `defaults.rs` without a shape fails there too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorShape {
    /// A filled cell — the usual, and the schema's default since.
    ///
    /// It **covers the character**, which is why an unfocused window stops drawing
    /// it: a block over the last thing somebody typed, while they are typing
    /// somewhere else, reads as the program having eaten the keystroke.
    Block,
    /// A vertical bar down the left edge — what `tmux` and most editors draw.
    Bar,
    /// A rule under the cell.
    Underline,
    /// The outline, with nothing in the middle: the character stays visible.
    ///
    /// This is the shape the window substitutes **when it loses the keyboard**,
    /// whatever the style says, and it is the only one of the four that does not
    /// hide the glyph under it.
    Hollow,
}

impl CursorShape {
    /// Every shape, in the schema's own order.
    pub const ALL: [CursorShape; 4] = [
        CursorShape::Block,
        CursorShape::Bar,
        CursorShape::Underline,
        CursorShape::Hollow,
    ];

    /// The name `terminal.cursor_style` writes for this shape.
    pub const fn key(self) -> &'static str {
        match self {
            CursorShape::Block => "block",
            CursorShape::Bar => "bar",
            CursorShape::Underline => "underline",
            CursorShape::Hollow => "hollow",
        }
    }

    /// The shape a `terminal.cursor_style` value names.
    ///
    /// `None` for a name this enum has no shape for, which is the case the tests
    /// care about: a value that **validates** in `settings.toml` and then draws
    /// something else is a silent fault, so the lookup is `Option` rather than a
    /// silent `Block`.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == name)
    }

    /// How many rectangles [`cursor_rects`] returns for this shape.
    ///
    /// On the enum and not only in a test, because it is a **property of the
    /// shape** — a hollow outline is four bars whatever the cell is, and one that
    /// stopped being four would be a different shape wearing the same name.
    pub const fn rect_count(self) -> usize {
        match self {
            CursorShape::Block | CursorShape::Bar | CursorShape::Underline => 1,
            CursorShape::Hollow => 4,
        }
    }
}

/// One rectangle, `(x, y, width, height)`, in pixels.
///
/// A named alias for the tuple, not a newtype, and the reason is that the
/// rectangles travel between three crates — `cursor_rects` builds them,
/// `Renderer::set_cursor_rects` draws them and a test compares them — and
/// `Vec<(f32, f32, f32, f32)>` in a signature is a `clippy::type_complexity`
/// finding waiting to happen at every hand-off.
pub type CursorRect = (f32, f32, f32, f32);

/// The rectangles that draw the cursor in one cell, **relative to that cell's
/// top-left**, in pixels. `(x, y, width, height)`.
///
/// Empty when `visible_phase` is false — the cursor is in its off blink phase,
/// and this is where "not drawn" is decided rather than "drawn in the background
/// colour", which would put a caret-coloured rectangle in every frame's pixels and
/// make `distinct_colours` in a capture count a caret nobody can see.
///
/// ## The unfocused rule
///
/// `focused == false` draws [`CursorShape::Hollow`] **whatever `shape` says**.
/// This is the one rule here that overrides the person's setting, and it is the
/// reason a person can tell at a glance whether the window they are typing into
/// has the keyboard. It is here rather than in `TerminalApp` because a decision
/// that needs three facts and returns four rectangles is a function, and a
/// function a test can call.
///
/// ## The thickness is bounded
///
/// `thickness` is clamped to half the **smaller** side of the cell, and to at
/// least one pixel. The hollow outline needs the first bound — two vertical bars
/// `thickness` apart in a cell `thickness` wide would cross, and the shape would
/// stop being an outline. The raster grid needs the second: a rule narrower than
/// a pixel is not drawn at all, so `decor_thickness_px = 0` would make a bar
/// cursor **vanish** rather than become thin. Clamping once for all four rather
/// than per shape is deliberate — one number in, one rule out.
pub fn cursor_rects(
    shape: CursorShape,
    focused: bool,
    visible_phase: bool,
    cell: (f32, f32),
    thickness: f32,
) -> Vec<CursorRect> {
    if !visible_phase {
        return Vec::new();
    }
    let (w, h) = cell;
    let shape = if focused { shape } else { CursorShape::Hollow };
    let t = if w.is_finite() && h.is_finite() {
        // Two bounds, and both are the raster grid rather than a preference.
        //
        // **No thinner than one pixel**: a rule narrower than a pixel is not
        // drawn at all, so `decor_thickness_px = 0` would make a bar cursor
        // vanish rather than become thin — and a caret that is not drawn is a
        // caret that has gone missing.
        //
        // **No thicker than half the smaller side**: the hollow outline is two
        // vertical bars that would cross, and four rectangles that overlap are
        // not an outline.
        //
        // A one-pixel cell therefore draws a *filled* one pixel, which is the only
        // thing a one-pixel cell can draw, and the `min`/`max` order says so
        // rather than producing a negative extent.
        let half = (w.min(h) * 0.5).max(MIN_RULE_PX);
        thickness.clamp(MIN_RULE_PX, half)
    } else {
        MIN_RULE_PX
    };
    match shape {
        CursorShape::Block => vec![(0.0, 0.0, w.max(0.0), h.max(0.0))],
        CursorShape::Bar => vec![(0.0, 0.0, t, h.max(0.0))],
        CursorShape::Underline => vec![(0.0, (h - t).max(0.0), w.max(0.0), t)],
        CursorShape::Hollow => vec![
            (0.0, 0.0, w.max(0.0), t),
            (0.0, (h - t).max(0.0), w.max(0.0), t),
            (0.0, 0.0, t, h.max(0.0)),
            ((w - t).max(0.0), 0.0, t, h.max(0.0)),
        ],
    }
}

/// The narrowest rule this module will draw, in pixels.
///
/// **One**, and it is not a tunable: it is the raster grid. A rectangle narrower
/// than a pixel is not rendered at all, so a "thickness" below this is not a thin
/// cursor, it is no cursor. A rule this thin *is* a value a person chose
/// (`decor_thickness_px`), and honouring it by drawing something is the honest
/// reading.
const MIN_RULE_PX: f32 = 1.0;

/// Whether the cursor is lit `elapsed_ms` after the last keystroke.
///
/// **Always lit for the first whole period.** A caret that blinks out while
/// somebody is typing reads as "the shell stopped taking input", which is the one
/// thing a person watching a terminal cannot verify — so the lit run after a
/// keystroke is a full `period_ms`, and the blink starts only after that.
///
/// ## The rule is one division
///
/// `(elapsed / period) % 2 == 0`, which puts every change exactly on a multiple
/// of the period — and that is what makes [`next_blink_edge`] land on the instant
/// the state flips rather than a millisecond beside it. Writing
/// `((elapsed - period) / period) % 2 == 0` to make `elapsed == period` still lit
/// would mean the first "edge" is not one: `next_blink_edge`
/// walked to 530 ms where nothing had changed, and its own unit test caught it.
///
/// ## The two degenerate periods
///
/// `blink == false` and `period_ms == 0` both answer `true` and neither divides
/// by anything. A zero period cannot be typed (`terminal.cursor_blink_ms`'s range
/// starts at 50 ms) but a `CursorConfig` can be built with one, and "the caret
/// went dark because somebody set the period to zero" is the worst of the three
/// possible answers.
pub fn blink_on(elapsed_ms: u64, period_ms: u64, blink: bool) -> bool {
    if !blink || period_ms == 0 {
        return true;
    }
    (elapsed_ms / period_ms).is_multiple_of(2)
}

/// Whether a **blink edge** has passed since the last frame drew `last_lit`.
///
/// The window asks this once per wakeup, and the answer is the redraw request —
/// so it must be exactly [`blink_on`] compared with the previous frame's answer.
pub fn blink_edge_due(elapsed_ms: u64, period_ms: u64, blink: bool, last_lit: bool) -> bool {
    blink_on(elapsed_ms, period_ms, blink) != last_lit
}

/// How long until the cursor's lit state next changes, or `None` when it never
/// will.
///
/// `None` is the answer that matters for the event loop: with
/// `terminal.cursor_blink = false` there is **no deadline to shorten the wait
/// to**, so the window keeps its `terminal.max_fps` frame cap and nothing else.
///
/// With a blink on, this is what lets the cursor be on screen without the window
/// redrawing every frame: `about_to_wait` waits for the *earlier* of the frame
/// cap and this, and asks for a frame only when [`blink_edge_due`] says the state
/// changed.
pub fn next_blink_edge(elapsed_ms: u64, period_ms: u64, blink: bool) -> Option<Duration> {
    if !blink || period_ms == 0 {
        return None;
    }
    // [`blink_on`] changes state exactly on a multiple of the period, so the
    // next one is the next multiple. `into_run == 0` means the edge is right now
    // and the caller has not drawn it yet, so the answer is one millisecond
    // rather than zero — a `WaitUntil(now)` on winit wakes the loop immediately
    // and spins it, which is a worse fault than a caret one millisecond late.
    let left = period_ms - (elapsed_ms % period_ms);
    Some(Duration::from_millis(left.max(1)))
}

/// What the window needs to know about the cursor, read from the schema.
///
/// The three `with_*` methods exist because a test needs a state no sequence of
/// `settings.toml` edits gives it cheaply — a specific shape, a blink that is
/// off — and because a builder cannot be forgotten in a way a defaulted
/// constructor argument can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorConfig {
    /// From `terminal.cursor_style`. **Not** `defaults::SPECS`' default value: it
    /// is parsed, so an unparseable value has to be answered with something.
    pub shape: CursorShape,
    /// From `terminal.cursor_blink`.
    pub blink: bool,
    /// From `terminal.cursor_blink_ms`, in milliseconds.
    pub blink_ms: u64,
}

impl CursorConfig {
    /// Read all three from the settings schema.
    ///
    /// A missing or unparseable value is the schema's own default, and that
    /// default is read **out of `defaults::SPECS`** rather than written here. The
    /// shape's fallback is then *parsed*, so the fallback and the normal path go
    /// through one function.
    ///
    /// ## The unparseable style is not reachable, and that is a fact
    ///
    /// `Settings::set` coerces an enum key against its `allowed` list, so no
    /// `Settings` can hold a style this enum has no shape for, and the `.filter`
    /// below is a guard against a caller that builds one differently rather than
    /// a path with a test. What **is** tested is the other half of it: that the
    /// schema's own default parses, and that `parse` refuses a name rather than
    /// answering with a shape nobody asked for.
    pub fn from_settings(s: &Settings) -> Self {
        // Three hand-rolled readers that each re-implemented "ask the schema" — a
        // closure per type, with a `parse` whose failure answered `0` or `""`. The same
        // three reads are now `Settings::*_or_default`, and the fallbacks cannot be
        // wrong because none of them is written down.
        let style = s
            .get_str("terminal.cursor_style")
            .filter(|v| CursorShape::parse(v).is_some())
            .unwrap_or_else(|| s.str_or_default("terminal.cursor_style"));
        Self {
            shape: CursorShape::parse(style).unwrap_or(CursorShape::Block),
            blink: s.bool_or_default("terminal.cursor_blink"),
            blink_ms: s.int_or_default("terminal.cursor_blink_ms").max(0) as u64,
        }
    }

    /// This configuration with a different shape.
    pub fn with_shape(mut self, shape: CursorShape) -> Self {
        self.shape = shape;
        self
    }

    /// This configuration with the blink on or off.
    pub fn with_blink(mut self, blink: bool) -> Self {
        self.blink = blink;
        self
    }

    /// This configuration with a different period.
    pub fn with_period(mut self, blink_ms: u64) -> Self {
        self.blink_ms = blink_ms;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every shape draws rectangles inside the cell, and none of them is empty.
    #[test]
    fn every_shape_draws_inside_the_cell() {
        for shape in CursorShape::ALL {
            for cell in [(1.0f32, 1.0f32), (8.0, 16.0), (10.15, 20.8), (200.0, 40.0)] {
                for thickness in [0.0f32, 1.0, 2.0, 500.0] {
                    let rects = cursor_rects(shape, true, true, cell, thickness);
                    assert!(!rects.is_empty(), "{shape:?} draws nothing in {cell:?}");
                    for (x, y, w, h) in &rects {
                        assert!(
                            *w > 0.0 && *h > 0.0,
                            "{shape:?}: a {w}x{h} quad is not a shape"
                        );
                        assert!(
                            *x >= 0.0
                                && *y >= 0.0
                                && *x + *w <= cell.0 + 0.001
                                && *y + *h <= cell.1 + 0.001,
                            "{shape:?}: ({x}, {y}, {w}, {h}) leaves {cell:?}"
                        );
                    }
                }
            }
        }
    }

    /// `key` and `parse` are each other's inverse, for every shape.
    ///
    /// The schema's `allowed` list is written as strings and this enum as
    /// variants; these two functions are the only place the two meet, so they
    /// have to be a bijection or a style silently stops working.
    #[test]
    fn the_name_of_a_shape_and_its_lookup_agree() {
        for shape in CursorShape::ALL {
            assert_eq!(
                CursorShape::parse(shape.key()),
                Some(shape),
                "{:?} writes itself as {:?}",
                shape,
                shape.key()
            );
        }
        assert_eq!(CursorShape::parse("beam"), None, "a name nobody offers");
        assert_eq!(CursorShape::parse("Block"), None, "the schema is lowercase");
    }

    /// A thickness outside what the cell can hold is clamped, never lost.
    ///
    /// Both directions, and both found by this test rather than by reading.
    /// `500` in a 1×1 cell made the hollow outline's two vertical bars **cross**,
    /// so four rectangles became one filled cell; and `0` made a `Bar` a
    /// zero-width quad, which the rasteriser drops — a caret that is not drawn at
    /// all. `decor_thickness_px = 0` is inside the schema's range, so the thin end
    /// is a configuration somebody can type.
    #[test]
    fn a_thickness_outside_the_cell_is_clamped_rather_than_lost() {
        // Thick: a cell with no room, where the outline cannot have an interior.
        let tiny = (1.0f32, 1.0f32);
        for shape in CursorShape::ALL {
            let rects = cursor_rects(shape, true, true, tiny, 500.0);
            assert_eq!(
                rects.len(),
                shape.rect_count(),
                "{shape:?} changed its number of rectangles when the thickness did not fit"
            );
            for (_, _, w, h) in &rects {
                assert!(*w > 0.0 && *h > 0.0, "{shape:?} drew a {w}x{h} quad");
                assert!(
                    *w <= tiny.0 + 0.001 && *h <= tiny.1 + 0.001,
                    "{shape:?} drew {w}x{h} in {tiny:?}"
                );
            }
        }
        // …and on a cell with room, the bars stay **apart**: the top bar is at
        // most half the height, so the character in the middle is still visible,
        // which is the entire reason a hollow cursor exists.
        let cell = (10.0f32, 20.0f32);
        let hollow = cursor_rects(CursorShape::Hollow, true, true, cell, 500.0);
        assert_eq!(hollow.len(), 4);
        assert!(
            hollow[0].3 <= cell.1 * 0.5 + 0.001,
            "the top bar is {} px of a {} px cell, so the outline has no interior left",
            hollow[0].3,
            cell.1
        );

        // Thin: zero is a legal `decor_thickness_px`, and it must draw one pixel.
        for shape in CursorShape::ALL {
            for (_, _, w, h) in cursor_rects(shape, true, true, cell, 0.0) {
                assert!(
                    w >= 1.0 || h >= 1.0,
                    "{shape:?} with thickness 0 drew a {w}x{h} quad, which the rasteriser drops"
                );
            }
        }
        assert_eq!(
            cursor_rects(CursorShape::Bar, true, true, cell, 0.0)[0].2,
            1.0,
            "a zero thickness is a one-pixel rule, not no rule"
        );
    }

    /// The next edge is inside one period, and never zero.
    ///
    /// Zero would be a `WaitUntil(Instant::now())`.
    #[test]
    fn the_next_edge_is_inside_the_period_and_never_zero() {
        for period in [50u64, 530, 5_000] {
            for elapsed in 0..(4 * period) {
                let d = next_blink_edge(elapsed, period, true)
                    .expect("a blinking cursor always has a next edge");
                assert!(
                    d <= Duration::from_millis(period),
                    "elapsed {elapsed}, period {period}: the next edge is {d:?} away"
                );
                assert!(
                    d > Duration::ZERO,
                    "elapsed {elapsed}: a zero wait spins the loop"
                );
            }
        }
    }

    /// With the blink off, there is no next edge — and so no deadline.
    #[test]
    fn a_cursor_that_never_changes_has_no_deadline() {
        assert_eq!(next_blink_edge(123_456, 530, false), None);
        assert_eq!(next_blink_edge(0, 0, true), None);
        assert_eq!(next_blink_edge(0, 0, false), None);
    }

    /// `next_blink_edge` lands **on** the edges `blink_on` changes at.
    ///
    /// The two functions are the window's clock and its redraw request, and if
    /// they disagreed the window would either wait past an edge (a caret that goes
    /// dark one period late) or wake up for nothing. So the edge is walked
    /// forward and the state is asked about at both ends of it.
    #[test]
    fn the_deadline_the_window_waits_for_is_the_instant_the_state_changes() {
        let period = 530u64;
        for start in [0u64, 1, period, 7 * period + 11] {
            let mut elapsed = start;
            let mut before = blink_on(elapsed, period, true);
            for _ in 0..5 {
                let d = next_blink_edge(elapsed, period, true).expect("an edge exists");
                elapsed += d.as_millis() as u64;
                let after = blink_on(elapsed, period, true);
                assert_ne!(
                    after, before,
                    "elapsed {elapsed} ({:?} -> {after}) after waiting {d:?}",
                    before
                );
                before = after;
            }
        }
    }

    /// `CursorConfig` reads the three keys, and follows a change to each.
    #[test]
    fn the_config_reads_the_three_keys() {
        let s = Settings::default();
        let c = CursorConfig::from_settings(&s);
        assert_eq!(
            c.shape.key(),
            s.get_str("terminal.cursor_style").expect("the key exists"),
            "the shape is not the key"
        );
        assert_eq!(
            c.blink,
            s.get_bool("terminal.cursor_blink").expect("the key exists")
        );
        assert_eq!(
            c.blink_ms,
            s.get_int("terminal.cursor_blink_ms")
                .expect("the key exists") as u64
        );

        let mut other = s.clone();
        other
            .set("terminal.cursor_style", "underline")
            .expect("the key is an enum and `underline` is one of its values");
        assert_eq!(
            CursorConfig::from_settings(&other).shape,
            CursorShape::Underline
        );
        other
            .set("terminal.cursor_blink", "false")
            .expect("the key is a bool");
        assert!(!CursorConfig::from_settings(&other).blink);
    }

    /// The schema's own default style is one this enum has a shape for.
    #[test]
    fn the_schema_default_style_is_one_this_enum_can_draw() {
        let default = emuterra_session::defaults::spec_for("terminal.cursor_style")
            .expect("the key is in the schema")
            .default;
        assert_eq!(
            CursorShape::parse(default),
            Some(CursorShape::Block),
            "terminal.cursor_style defaults to {default:?}, which is not a shape"
        );
        assert_eq!(
            CursorConfig::from_settings(&Settings::default()).shape,
            CursorShape::Block
        );
    }
}
