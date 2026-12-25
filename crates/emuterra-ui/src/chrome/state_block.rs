//! The **state block**: a failed listing drawn as a title, a reason, a remedy,
//! the buttons and the server's own words (Files redesign, part 1).
//!
//! The sidebar's browser and the Files page's remote pane draw the same block
//! with this one layout function, so the words, the order and the buttons are
//! the same in both. The painter and the hit map read [`state_block_layout`]:
//! a button drawn at one place is pressed there.
//!
//! Nothing here is cut with an ellipsis: every line is **wrapped**, and a word
//! wider than the block is broken, because the cause of a failure is the one
//! thing a person must be able to read.

use super::*;
use crate::file_state::{StateBlock, StateButton, StateSurface};

/// Which part of the block a text line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockLine {
    /// What could not be done.
    Title,
    /// Why.
    Reason,
    /// What to do next.
    Remedy,
    /// The server's own words.
    Details,
}

/// Where the block's parts go.
#[derive(Debug, Clone, PartialEq)]
pub struct StateBlockLayout {
    /// Every text line with its own band, top to bottom.
    pub lines: Vec<(Band, String, BlockLine)>,
    /// The **Retry** button.
    pub retry: Band,
    /// The **Details** button (it says *Hide details* while the words show).
    pub details: Band,
    /// The **Copy details** button, only while the details show.
    pub copy: Option<Band>,
    /// The lowest `y` the block used.
    pub bottom: f32,
}

/// Wraps `text` to `width` pixels; a word wider than the width is broken
/// between characters, so nothing is cut and nothing runs off the edge.
pub fn wrap_hard(m: &Measurer<'_>, text: &str, width: f32) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let mut rest = word.to_string();
            while m.width(&rest) > width && rest.chars().count() > 1 {
                let mut cut = String::new();
                for ch in rest.chars() {
                    let mut next = cut.clone();
                    next.push(ch);
                    if m.width(&next) > width && !cut.is_empty() {
                        break;
                    }
                    cut = next;
                }
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
                rest = rest[cut.len()..].to_string();
                out.push(cut);
            }
            let candidate = if current.is_empty() {
                rest.clone()
            } else {
                format!("{current} {rest}")
            };
            if !current.is_empty() && m.width(&candidate) > width {
                out.push(std::mem::replace(&mut current, rest));
            } else {
                current = candidate;
            }
        }
        out.push(current);
    }
    out
}

/// The width of a button: its label and its padding, at least the token's
/// minimum.
fn button_width(m: &Measurer<'_>, tokens: &crate::look::FormTokens, label: &str) -> f32 {
    (m.width(label) + 2.0 * tokens.button_pad).max(tokens.button_min_w)
}

/// The words of the **Details** button for the state it is in.
pub fn details_label(open: bool) -> String {
    if open {
        emuterra_session::tr!("state-block.hide-details")
    } else {
        emuterra_session::tr!("state-block.details")
    }
}

/// Lays `block` out in `area`.
pub fn state_block_layout(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    area: Band,
    block: &StateBlock,
    details_open: bool,
) -> StateBlockLayout {
    let tokens = crate::look::FormTokens::from(cfg);
    let pad = cfg.units(1.0);
    let line_h = m.line_height();
    let x = area.x + pad;
    let width = (area.w - 2.0 * pad).max(0.0);
    let mut y = area.y + pad;
    let mut lines = Vec::new();
    let sections = [
        (&block.title, BlockLine::Title),
        (&block.reason, BlockLine::Reason),
        (&block.remedy, BlockLine::Remedy),
    ];
    for (text, kind) in sections {
        for line in wrap_hard(m, text, width) {
            lines.push((Band::at(x, y, width, line_h), line, kind));
            y += line_h;
        }
        y += line_h * 0.5;
    }
    // The buttons, in a row that wraps when the sidebar is narrow.
    let retry_label = emuterra_session::tr!("state-block.retry");
    let details_text = details_label(details_open);
    let copy_label = emuterra_session::tr!("state-block.copy");
    let place = |label: &str, cx: &mut f32, cy: &mut f32| -> Band {
        let w = button_width(m, &tokens, label).min(width);
        if *cx > x && *cx + w > x + width {
            *cx = x;
            *cy += tokens.button_h + tokens.button_gap;
        }
        let band = Band::at(*cx, *cy, w, tokens.button_h);
        *cx += w + tokens.button_gap;
        band
    };
    let (mut cx, mut cy) = (x, y);
    let retry = place(&retry_label, &mut cx, &mut cy);
    let details = place(&details_text, &mut cx, &mut cy);
    let copy = details_open.then(|| place(&copy_label, &mut cx, &mut cy));
    y = cy + tokens.button_h + pad;
    if details_open {
        let limit = area.y + area.h;
        for line in wrap_hard(m, &block.details, width) {
            if y + line_h > limit {
                // The rest is in **Copy details**: a block is as tall as the
                // pane that holds it.
                break;
            }
            lines.push((Band::at(x, y, width, line_h), line, BlockLine::Details));
            y += line_h;
        }
    }
    StateBlockLayout {
        lines,
        retry,
        details,
        copy,
        bottom: y,
    }
}

/// The hit targets of a laid out block.
pub fn state_block_hits(layout: &StateBlockLayout, surface: StateSurface) -> Vec<Spot> {
    let mut hits = vec![
        Spot {
            hit: Hit::StateButton(surface, StateButton::Retry),
            band: layout.retry,
        },
        Spot {
            hit: Hit::StateButton(surface, StateButton::Details),
            band: layout.details,
        },
    ];
    if let Some(band) = layout.copy {
        hits.push(Spot {
            hit: Hit::StateButton(surface, StateButton::Copy),
            band,
        });
    }
    hits
}

/// The **Cancel** button at the right end of a status row.
pub fn cancel_band(m: &Measurer<'_>, cfg: &ChromeConfig, row: Band) -> Band {
    let tokens = crate::look::FormTokens::from(cfg);
    let label = emuterra_session::tr!("state-block.cancel");
    let w = button_width(m, &tokens, &label).min(row.w);
    let h = row.h.min(tokens.button_h);
    Band::at(row.x + row.w - w, row.y + (row.h - h) * 0.5, w, h)
}

/// Draws a laid out block.
pub fn paint_state_block(
    c: &mut Chrome,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    layout: &StateBlockLayout,
    surface: StateSurface,
    details_open: bool,
    state: &ChromeState<'_>,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    for (band, text, kind) in &layout.lines {
        let color = match kind {
            BlockLine::Title => cfg.text_primary,
            BlockLine::Reason | BlockLine::Remedy | BlockLine::Details => cfg.text_muted,
        };
        c.labels.push(Label {
            x: band.x,
            y: text_y(band, m),
            text: text.clone(),
            color,
            face: FaceId::UI,
            px: m.px,
        });
    }
    let mut buttons = vec![
        (
            StateButton::Retry,
            layout.retry,
            emuterra_session::tr!("state-block.retry"),
        ),
        (
            StateButton::Details,
            layout.details,
            details_label(details_open),
        ),
    ];
    if let Some(band) = layout.copy {
        buttons.push((
            StateButton::Copy,
            band,
            emuterra_session::tr!("state-block.copy"),
        ));
    }
    for (button, band, label) in buttons {
        let hit = Hit::StateButton(surface, button);
        let look = crate::look::button_look(
            crate::modal::ButtonRole::Secondary,
            crate::look::interaction_of(&hit, state, true),
            &tokens,
        );
        plate(c, &band, &look, cfg);
        push_button_label(
            c,
            m,
            &Band::at(
                band.x + tokens.button_pad.min(band.w * 0.25),
                band.y,
                (band.w - 2.0 * tokens.button_pad.min(band.w * 0.25)).max(0.0),
                band.h,
            ),
            &label,
            look.text,
            FaceId::UI,
        );
    }
}

/// Draws the 2 px **load bar** in its reserved band. `Idle` and `Quiet` draw
/// nothing: the band is still there, so nothing moves when the bar starts.
pub fn paint_load_bar(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    band: Band,
    phase: crate::file_state::LoadPhase,
    elapsed_ms: u128,
) {
    if band.is_empty() || !phase.shows_bar() {
        return;
    }
    // An indeterminate bar: a segment a third of the band wide that travels.
    let seg = (band.w / 3.0).max(1.0);
    let travel = (band.w + seg).max(1.0);
    let at = ((elapsed_ms as f32 * 0.4) % travel) - seg;
    let x0 = (band.x + at).max(band.x);
    let x1 = (band.x + at + seg).min(band.x + band.w);
    if x1 > x0 {
        fill(c, &Band::at(x0, band.y, x1 - x0, band.h), cfg.accent);
    }
}

/// How many skeleton rows fit in `area` at `pitch`, at most [`SKELETON_MAX`].
pub fn skeleton_row_count(area: Band, pitch: f32) -> usize {
    if pitch <= 0.0 || area.is_empty() {
        return 0;
    }
    ((area.h / pitch).floor() as usize).min(SKELETON_MAX)
}

/// The most skeleton rows drawn: a skeleton is a hint, not a list.
pub const SKELETON_MAX: usize = 9;

/// The widths of the skeleton name bars, as shares of the room, repeating.
const SKELETON_NAME_SHARE: [f32; 6] = [0.55, 0.4, 0.7, 0.35, 0.6, 0.45];

/// Draws **skeleton rows** where the listing's rows will be: an icon square and
/// a name bar each, in a muted plate colour, so a listing that has no old rows
/// to keep on the screen still shows the shape of what is coming. Nothing here
/// is interactive and nothing moves: the rows are as tall as real rows.
pub fn paint_skeleton_rows(c: &mut Chrome, cfg: &ChromeConfig, area: Band, pitch: f32, row_h: f32) {
    let color = crate::look::mix(cfg.surface_1, cfg.text_muted, 0.14);
    let edge = cfg.small_icon_px.min(row_h);
    let inset = cfg.units(0.5);
    for index in 0..skeleton_row_count(area, pitch) {
        let y = area.y + index as f32 * pitch;
        let icon_y = y + (row_h - edge) * 0.5;
        c.rects.push(
            Rect::solid(area.x + inset, icon_y, edge, edge, color).rounded(cfg.corner_radius),
        );
        let x = area.x + inset + edge + cfg.units(0.5);
        let room = (area.w - (x - area.x) - inset * 4.0).max(0.0);
        let width = room * SKELETON_NAME_SHARE[index % SKELETON_NAME_SHARE.len()];
        let bar_h = (row_h * 0.4).round().max(2.0);
        c.rects.push(
            Rect::solid(x, y + (row_h - bar_h) * 0.5, width, bar_h, color)
                .rounded(cfg.corner_radius),
        );
    }
}
