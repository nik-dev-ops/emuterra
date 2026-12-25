//! Where a floating modal is, and how a drag keeps it reachable.
//!
//! ## Why this is its own module
//!
//! The position is the one part of a modal's geometry that is **state**: a panel
//! opens centred, a drag moves it, and nothing about it is remembered. The rules
//! that keep it on the window are arithmetic on three rectangles — the origin, the
//! panel and the window — and the window and the geometry both ask them, so they
//! are written **once**, here, rather than as a `clamp` in the painter and a
//! second one in the pointer handler.
//!
//! ## What is not here
//!
//! No settings key and no persistence: this module has no `Settings`, no path and
//! no write. The position lives in [`crate::app::TerminalApp`]'s state, and
//! [`crate::app::TerminalApp::open_modal`] resets it, which is the whole of "every
//! open centres the panel".

use crate::chrome::Band;

/// A drag in progress: where inside the title bar the pointer took hold.
///
/// ## Why the **grab** and not the pointer's position
///
/// Because a drag that put the pointer at the panel's top-left corner would jump
/// the panel the moment the person pressed it. The grab is the offset from the
/// panel's origin at the press, so every step of the motion moves the panel by the
/// distance the pointer moved and by nothing else.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragState {
    /// The pointer's position minus the panel's origin, at the press.
    pub grab: (f32, f32),
}

/// Where a panel of `size` goes when it opens **centred**.
///
/// ## The **band** and not the window
///
/// A pop-up is a panel over the **terminal band** — the area right of the
/// sidebar, below the tab strip — and a panel centred on the **window** in a
/// window with a sidebar is drawn **over the sidebar**: the sidebar is the
/// list of hosts a person is reading, not the surface the question belongs
/// to. The band is where the shell runs and where every page is drawn, so
/// the band is where a pop-up is centred — in **both** directions.
///
/// ## A panel that does **not fit** the band
///
/// A panel wider or taller than the band cannot be centred on it: it would
/// hang off the band's edge. Such a panel is centred on the **window** in
/// that direction only, and the window is the rectangle the clamp is given
/// — a panel that does not fit the band is a panel that has to be seen
/// whole.
///
/// ## The position is **not** rounded to the spacing grid
///
/// The panel's **size** is on the grid ([`crate::chrome::modal_geometry`]),
/// and a centred panel's **centre** is the band's centre: a panel two
/// pixels off the middle is a panel that looks off-centre, and the grid
/// would buy nothing here — the band itself is not on it. This is the same
/// rule a drag follows ([`clamp_origin`]): the **size** is on the grid and
/// the **place** is where the person put it.
pub fn centred_on_band(band: &Band, window: &Band, size: (f32, f32), title_h: f32) -> (f32, f32) {
    let (cx, cw) = if size.0 <= band.w {
        (band.x, band.w)
    } else {
        (window.x, window.w)
    };
    let (cy, ch) = if size.1 <= band.h {
        (band.y, band.h)
    } else {
        (window.y, window.h)
    };
    let origin = (cx + (cw - size.0) * 0.5, cy + (ch - size.1) * 0.5);
    // The clamp is given the **band** when the panel fits it — so a centred
    // panel never leaves the band — and the **window** when it does not.
    let bounds = if size.0 <= band.w && size.1 <= band.h {
        band
    } else {
        window
    };
    clamp_origin(origin, size, bounds, title_h)
}

/// `origin` moved so the whole title bar stays inside `window`.
///
/// ## The rule, in two directions
///
/// * **Horizontally** the whole panel's width stays inside, because the title bar
///   is as wide as the panel: a clamp that kept only part of the width would leave
///   a title cut at the window's edge, and half a title bar is a handle the person
///   cannot see where to grab.
/// * **Vertically** the whole panel stays inside when it fits, and otherwise the
///   title bar does. A panel taller than the window cannot be fully shown, and the
///   one part that must be shown is the part that lets it be moved again.
///
/// Both bounds are **fallbacks**, not rejections: a window narrower than the panel
/// is a window that cannot hold it, and the honest position is the window's own
/// origin rather than a negative number the painter would draw off the surface.
///
/// The result is **not** rounded to the spacing grid. A drag follows the pointer
/// one pixel at a time, and a position that snapped to the grid on every motion
/// would stutter under the hand. The panel's **size** is on the grid
/// ([`crate::chrome::modal_geometry`]), and a moving panel's corner need not be.
pub fn clamp_origin(
    origin: (f32, f32),
    size: (f32, f32),
    window: &Band,
    title_h: f32,
) -> (f32, f32) {
    let max_x = (window.x + window.w - size.0).max(window.x);
    // The whole panel when there is room for it; the title bar when there is not.
    let vertical_room = if size.1 <= window.h {
        window.h - size.1
    } else {
        window.h - title_h
    };
    let max_y = (window.y + vertical_room).max(window.y);
    (
        origin.0.clamp(window.x, max_x),
        origin.1.clamp(window.y, max_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_window() -> Band {
        Band::at(0.0, 0.0, 1000.0, 600.0)
    }

    #[test]
    fn a_position_inside_the_window_is_left_alone() {
        let got = clamp_origin((100.0, 200.0), (400.0, 300.0), &a_window(), 40.0);
        assert_eq!(got, (100.0, 200.0), "an inside position must not move");
    }

    #[test]
    fn a_panel_dragged_past_an_edge_is_brought_back_with_its_title_bar_whole() {
        let window = a_window();
        for (origin, expected) in [
            ((-50.0, 20.0), (0.0, 20.0)),
            ((900.0, 20.0), (600.0, 20.0)),
            ((20.0, -50.0), (20.0, 0.0)),
            // The panel is 300 tall, so the last whole-panel position is y = 300.
            ((20.0, 900.0), (20.0, 300.0)),
        ] {
            let got = clamp_origin(origin, (400.0, 300.0), &window, 40.0);
            assert_eq!(got, expected, "origin {origin:?} was clamped to {got:?}");
            assert!(
                got.1 + 40.0 <= window.y + window.h,
                "the title bar of {got:?} is below the window"
            );
        }
    }

    #[test]
    fn a_panel_taller_than_the_window_keeps_its_title_bar_and_not_its_foot() {
        let window = a_window();
        let got = clamp_origin((20.0, 900.0), (400.0, 900.0), &window, 40.0);
        assert_eq!(
            got,
            (20.0, 560.0),
            "the title bar is not the part kept inside the window"
        );
    }

    #[test]
    fn a_window_smaller_than_the_panel_gives_the_window_origin_and_not_a_negative_one() {
        let window = Band::at(0.0, 0.0, 200.0, 100.0);
        let got = clamp_origin((500.0, 500.0), (400.0, 300.0), &window, 40.0);
        assert_eq!(
            got,
            (0.0, 60.0),
            "a panel wider than the window starts at its left edge, and a panel taller \
             than it keeps its title bar (40 px) inside"
        );
    }

    /// The terminal's own area, right of the sidebar.
    fn a_band() -> Band {
        Band::at(354.0, 110.0, 1240.0, 864.0)
    }

    /// The window that band is in.
    fn a_big_window() -> Band {
        Band::at(0.0, 0.0, 1600.0, 1000.0)
    }

    #[test]
    fn a_panel_that_fits_the_band_is_centred_on_it_in_both_directions() {
        let (x, y) = centred_on_band(&a_band(), &a_big_window(), (388.0, 348.0), 44.0);
        let centre = (x + 388.0 / 2.0, y + 348.0 / 2.0);
        let band_centre = (354.0 + 1240.0 / 2.0, 110.0 + 864.0 / 2.0);
        assert!(
            (centre.0 - band_centre.0).abs() <= 1.0,
            "the panel's centre {:?} is not the band's centre {:?}",
            centre,
            band_centre
        );
        assert!(
            (centre.1 - band_centre.1).abs() <= 1.0,
            "the panel's centre {:?} is not the band's centre {:?}",
            centre,
            band_centre
        );
    }

    #[test]
    fn a_panel_that_never_leaves_the_band() {
        let band = a_band();
        let (x, y) = centred_on_band(&band, &a_big_window(), (388.0, 348.0), 44.0);
        assert!(
            x >= band.x && x + 388.0 <= band.x + band.w,
            "the panel hangs off the band's side: {x}"
        );
        assert!(
            y >= band.y && y + 348.0 <= band.y + band.h,
            "the panel hangs off the band's edge: {y}"
        );
    }

    #[test]
    fn a_panel_that_does_not_fit_the_band_is_centred_on_the_window() {
        // Wider than the band: it cannot be centred on it without hanging off
        // the band's left edge, over the sidebar.
        let band = a_band();
        let (x, y) = centred_on_band(&band, &a_big_window(), (1400.0, 348.0), 44.0);
        assert_eq!(x, 100.0, "the window's centre in that direction");
        assert!(
            (y - (110.0 + (864.0 - 348.0) * 0.5)).abs() <= 1.0,
            "the other direction is still the band's: {y}"
        );
    }
}
