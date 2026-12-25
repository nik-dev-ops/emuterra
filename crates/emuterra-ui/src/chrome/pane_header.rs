//! The **identity header** above a split pane's grid.
//!
//! ## What it is for
//!
//! A tab of four panes shows four identical prompts, and the tab strip names only
//! the pane with the keyboard (`Local +3`). Nothing on the screen said which
//! session each of the other three was — so a person typing into a quad could not
//! tell the production host from the local shell beside it.
//!
//! The header is one strip **outside** the grid, above each pane's cells: the
//! session's identity (alias and user, shell name, serial device), a marker on the
//! pane the keyboard is in, and a word for a pane that is not connected.
//!
//! ## Why the painter draws a string it was given
//!
//! The identity is a fact about the **session**, and this module has no session:
//! [`crate::app::TerminalApp::pane_headers`] builds the text once, the painter
//! draws it verbatim and the accessibility tree names the pane with it. One string,
//! three readers — the picture, the screen reader and the test cannot disagree.
//!
//! ## The marker is text, not only colour
//!
//! The active pane's text begins with [`ACTIVE_MARKER`] and its strip carries an
//! accent rule at the left edge. Colour alone would say nothing to a person who
//! cannot see the difference between the two theme roles, and nothing at all in a
//! one-colour picture.

use super::*;

/// The mark the **active** pane's header begins with.
///
/// `»` and not `▸`: the bundled UI face (Inter) has `»` and does not have `▸`, and
/// a marker drawn as a missing-glyph box is worse than no marker. The character is
/// part of the header's **text**, so the accessibility name carries it too.
pub const ACTIVE_MARKER: &str = "\u{bb} ";

/// Draws every visible pane's identity header.
///
/// Called after the tab strip and the pages and before the scrollbar and the
/// panels, so a header is over the terminal band it belongs to and under anything
/// floating above it.
pub(super) fn paint_pane_headers(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    for pane in state.pane_bands {
        let Some(header) = pane.header.as_ref() else {
            continue;
        };
        if header.band.is_empty() {
            continue;
        }
        // The strip's own plate: the chrome's surface, not the terminal's well —
        // the header is window furniture above the grid, not a row of it.
        fill(c, &header.band, cfg.surface_1);
        let pad = cfg.spacing_unit.max(0.0);
        if pane.active {
            // The **shape** half of the active mark: a rule at the strip's left
            // edge, as tall as the strip. The text carries the other half.
            let rule = (2.0 * cfg.scale).max(1.0);
            fill(
                c,
                &Band::at(header.band.x, header.band.y, rule, header.band.h),
                cfg.accent,
            );
        }
        // A rule under the strip, so the header reads as a band and not as the
        // first row of the program's output.
        if cfg.border_px > 0.0 {
            fill(
                c,
                &Band::at(
                    header.band.x,
                    header.band.y + header.band.h - cfg.border_px,
                    header.band.w,
                    cfg.border_px,
                ),
                cfg.border,
            );
        }
        let room = (header.band.w - 2.0 * pad).max(0.0);
        let text = m.ellipsize(&header.text, room);
        if text.is_empty() {
            continue;
        }
        c.labels.push(Label {
            x: header.band.x + pad,
            y: text_y(&header.band, m),
            text,
            // The active pane is the window's own text colour and the others are
            // muted — a **second** signal, never the only one.
            color: if pane.active {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: FaceId::UI,
            px: m.px,
        });
    }
}
