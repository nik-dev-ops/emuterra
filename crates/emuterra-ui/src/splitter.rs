//! The splitter: the sidebar's edge as a drag handle, and the two decisions that are pure
//! functions.
//!
//! ## Why this file exists
//!
//! Two things were missing and both were defects rather than omissions:
//!
//! * It is now `ui.sidebar_max_fraction`, a key with its default in
//!   `emuterra-session/src/defaults/`.
//! * `ui.sidebar_width` was a number in a file that **nothing in the window ever wrote**.
//!   A person could not make the sidebar wider than it opened and could not find out why.
//!
//! ## The coordinates, and why they are one coordinate
//!
//! [`Splitter::at`], [`Splitter::min`] and [`Splitter::max`] are all **positions along the
//! axis, in the window's own pixels** — for [`Axis::Vertical`] that is an `x`. A vertical
//! splitter therefore reads `|pointer_x − at| ≤ hit_px / 2`, which is exactly the band
//! [`crate::chrome::layout`] placed at `sidebar.x + sidebar.w ± hit_px / 2`, and the two
//! cannot disagree about where the edge is.
//!
//! ## What a drag does and does not do
//!
//! * **live**: every step sets the width and asks the window for a frame, and
//!   [`crate::app::TerminalApp`] sends the child a `resize` only through the grid-size
//!   guard, so the PTY hears about a drag **per crossed cell column** and not per pixel.
//! * **not per step on disk**: the file is written once, on the release. A write per mouse
//!   event is a disk write per mouse event, and the width survives the window closing
//!   without any of them.
//! * **clamped by the schema**: `ui.sidebar_width`'s own `160..=1200`, and
//!   `ui.sidebar_max_fraction` against the window's width.

use crate::chrome::Hit;

/// Which way a splitter runs.
///
/// `Vertical` is a **vertical line** — the sidebar's edge, whose position is an `x` and
/// which is dragged along `x`. `Horizontal` exists for the pane divider of the split
/// feature, and it is why the position is a single `f32` rather than a `Band`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

/// A draggable divider.
///
/// The five numbers are the whole of it, and every one of them is a **setting** or a
/// measurement of it: `at` is where the edge is now, `min`/`max` are the limits a drag may
/// not cross, and `hit_px` is `ui.splitter_hit_px`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Splitter {
    pub axis: Axis,
    /// Where the edge is, in window pixels along `axis`.
    pub at: f32,
    /// The narrowest it may be dragged, in the same pixels.
    pub min: f32,
    /// The widest, in the same pixels.
    pub max: f32,
    /// The width of the zone that answers "is the pointer on it", centred on `at`.
    pub hit_px: f32,
}

/// Whether a pointer at `pointer` is over the splitter's hit zone.
///
/// Inclusive at the boundary, for the same reason [`crate::app::clicks_for`] is inclusive
/// at its own: half a pixel either way is the difference between "the edge is draggable"
/// and "the edge is sometimes draggable", and the second one reads as a broken window.
pub fn splitter_hit(s: &Splitter, pointer: f32) -> bool {
    (pointer - s.at).abs() <= s.hit_px * 0.5
}

/// The edge after a drag from `from` to `to`, clamped to the splitter's own range.
///
/// ## Why `from` and not just `to`
///
/// Because a drag is relative to where it started, not to where the pointer is. A drag
/// that begins at the edge and ends 120 px left of it moves the edge 120 px left, and a
/// function of `to` alone would jump the edge to wherever the pointer happens to be — so
/// grabbing the edge 6 px off its centre would teleport it.
///
/// ## Why the clamp is here and not in the caller
///
/// Because it is the one rule, and three call sites would each be a place to forget it. The
/// bounds come from [`crate::chrome::ChromeConfig`], which reads them out of the schema, so
/// the clamp a person gets is the clamp their `settings.toml` says.
pub fn splitter_drag(s: &Splitter, from: f32, to: f32) -> f32 {
    (s.at + to - from).clamp(s.min, s.max)
}

/// The sidebar's limits for a window `w` pixels wide.
///
/// `(schema min, min(schema max, w × max_fraction))`.
///
/// ## Why the window is in here at all
///
/// Because `ui.sidebar_width`'s own maximum is a statement about a screen nobody has. The
/// bound that matters when a person drags an edge is "how much of **this** window may the
/// sidebar take", and that is a ratio — which is why `ui.sidebar_max_fraction` exists
/// rather than a second pixel number.
///
/// ## The two bounds can cross, and that is not a bug
///
/// In a window narrower than `schema_min ÷ max_fraction` the upper limit comes out below
/// the lower one. Nothing panics: [`chrome::layout`](crate::chrome::layout) bounds the
/// width from above and then hands it to its own "the sidebar gives way before the grid
/// does" rule, which collapses it to zero — and `Splitter::min` above `Splitter::max` is a
/// range a `clamp` would panic on, so a caller that builds a splitter in a window like that
/// should pass the pair through [`chrome::layout`](crate::chrome::layout)'s own
/// `sidebar_w`, which has already been given away.
pub fn sidebar_limits(w: f32, schema_min: f32, schema_max: f32, max_fraction: f32) -> (f32, f32) {
    (schema_min, schema_max.min(w.max(0.0) * max_fraction))
}

/// A double click or a click on the open side tab: the new `(collapsed, width)`.
///
/// The second element is **the width the sidebar will have when it is open** — the
/// remembered one — and that is what makes both directions of the rule one function:
///
/// * collapsing returns the width it closed, which is the one to remember;
/// * expanding returns the remembered width, unless the caller still holds a width of its
///   own (`width > 0`), which is believed first.
///
/// ## Why the collapse is a flag and not a width of zero
///
/// Because `ui.sidebar_width`'s schema minimum is 160. A window that stored "collapsed" as
/// `0` would be storing a value its own schema rejects, and the next `emt config
/// validate` would say so — so the flag is a **separate key**, `ui.sidebar_collapsed`, and
/// the width is left alone.
pub fn toggle_collapse(collapsed: bool, width: f32, restore: f32) -> (bool, f32) {
    if collapsed {
        // Expanding: come back to what was remembered, unless the caller kept a width.
        (false, if width > 0.0 { width } else { restore })
    } else {
        // Collapsing: the width just closed is the one to remember.
        (true, width)
    }
}

/// The shape the pointer takes over a hit.
///
/// ## Why an enum and not a `winit` type
///
/// Because the decision is a **table**, and a table a test can ask about is worth more than
/// a line inside an event handler. `winit::window::CursorIcon` is named here only in
/// [`TerminalApp::pointer_shape`](crate::app::TerminalApp::pointer_shape)'s caller, and the
/// crate's other decisions follow the same rule: nothing in `chrome.rs` names winit.
///
/// `Default` is the answer for **every** other target, not only for the ones that have a
/// shape of their own. A terminal that resized by being dragged would want a diagonal arrow
/// per window corner; none of that exists, and claiming the default for the rest is the
/// honest answer rather than a shape nobody asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerIcon {
    Default,
    ColResize,
    /// The **hand**, over a URL.
    ///
    /// It is a variant of this enum and not a `winit` type in the window because
    /// the decision is a **table** like the other two: "what shape does the
    /// pointer take here" is one question with three answers, and a table a
    /// test can ask about is worth more than three `if`s in an event handler.
    Hand,
    /// The **I-beam**, over the SFTP panel's path field: the one text field
    /// that is drawn as a well and typed into in place.
    Text,
    /// A tree row is being carried and letting go here would be refused (or
    /// there is nothing to drop on).
    NotAllowed,
    /// A tree row is being carried over a place it can go.
    Grabbing,
}

impl PointerIcon {
    /// The winit cursor for this shape: the one mapping both windows share.
    pub fn winit_cursor(self) -> winit::window::CursorIcon {
        match self {
            PointerIcon::Default => winit::window::CursorIcon::Default,
            PointerIcon::ColResize => winit::window::CursorIcon::ColResize,
            // The hand over a URL is the shape every browser uses for a link.
            PointerIcon::Hand => winit::window::CursorIcon::Pointer,
            PointerIcon::Text => winit::window::CursorIcon::Text,
            PointerIcon::NotAllowed => winit::window::CursorIcon::NotAllowed,
            // winit maps `Grabbing` to IDC_SIZEALL (four arrows) on Windows, which reads as
            // "move/resize", not "carrying an item". Windows has no closed-hand system cursor,
            // so the drag uses the hand (IDC_HAND) there; other platforms keep the closed hand.
            #[cfg(windows)]
            PointerIcon::Grabbing => winit::window::CursorIcon::Pointer,
            #[cfg(not(windows))]
            PointerIcon::Grabbing => winit::window::CursorIcon::Grabbing,
        }
    }
}

/// The pointer's shape over `hit`, while a drag is in progress, and over a URL.
///
/// **`dragging` and not only `hit`**: a drag ends with the pointer tens of pixels away
/// from the 6 px zone, and a cursor that goes back to an arrow halfway through a gesture
/// reads as the edge having let go. The drag owns the shape for as long as it lasts.
///
/// ## The hand, and why the drag wins
///
/// A URL is the only thing in the terminal that the pointer **acts on**, so the hand over
/// it is the whole of the affordance. The drag still wins, because a drag is a gesture in
/// progress and a hand over a URL during it would say the pointer is doing something it is
/// not.
///
/// ## What is *not* here
///
/// Nothing that answers "is this a text field". A pointer over the quick-connect row keeps
/// the default arrow, and that is deliberate: this window has no pointer-shape change for
/// text anywhere, and one rule that is true is worth more than four that are almost true.
pub fn pointer_icon(hit: &Hit, dragging: bool, over_url: bool) -> PointerIcon {
    // A pane divider is the **same** control as the sidebar's edge.
    if dragging || matches!(*hit, Hit::Splitter | Hit::PaneDivider(_)) {
        PointerIcon::ColResize
    } else if over_url {
        PointerIcon::Hand
    } else if matches!(*hit, Hit::SftpPath) {
        PointerIcon::Text
    } else {
        PointerIcon::Default
    }
}
