//! The sidebar's **transfer panel**: the queue's live rows between the file
//! list and the footer, with progress, speed and the same icon actions as the
//! Files page's queue table.
//!
//! ## One queue, one set of actions
//!
//! The panel draws rows of **the** queue (the tab's `TransferQueue`), and its
//! controls are the table's own targets: [`Hit::FilesRowAction`],
//! [`Hit::FilesQueueButton`] and [`Hit::FilesQueueRow`]. A pause pressed here is
//! the pause the table shows, because it is the same action on the same row.
//!
//! ## Geometry
//!
//! [`panel_layout`] is the one geometry for the painter, the hit map and the
//! tests: a drag handle on the top edge, a totals line, one button row, up to
//! [`PANEL_MAX_ROWS`] transfer rows of two lines (name and icon actions, then
//! the bar), and a *+N more* line when the queue holds more than is shown.
//! Nothing here is cut: a name is cut in the middle (extension kept), and a
//! number or a state word is dropped whole or shown whole.

use super::files_page::{
    ellipsize_name, paint_file_selection, paint_row_action, queue_action_gap, queue_action_side,
    queue_row_has_bar, row_action_set,
};
use super::*;
use crate::transfer_queue::QueueState;

/// The most transfer rows the panel ever shows; the rest is *+N more*.
pub const PANEL_MAX_ROWS: usize = 5;

/// How many rows the panel shows when the person has not dragged its handle.
pub const PANEL_DEFAULT_ROWS: u32 = 3;

/// What the panel needs from the layout: how many transfers there are and how
/// many rows the person wants to see.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanelWant {
    /// How many transfers the panel has (`0`: no panel at all).
    pub total: u8,
    /// How many rows the person dragged the panel to (`1..=PANEL_MAX_ROWS`).
    pub pref: u8,
}

/// Which bulk action the panel offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueBulk {
    /// *Pause all*: something is moving.
    PauseAll,
    /// *Resume all*: nothing is moving and something is paused.
    ResumeAll,
}

impl QueueBulk {
    /// The queue button key this action is.
    pub fn key(self) -> &'static str {
        match self {
            QueueBulk::PauseAll => crate::transfer_queue::PAUSE_ALL,
            QueueBulk::ResumeAll => crate::transfer_queue::RESUME_ALL,
        }
    }

    /// The word on the button.
    pub fn label(self) -> String {
        match self {
            QueueBulk::PauseAll => emuterra_session::tr!("transfer-queue.pause-all"),
            QueueBulk::ResumeAll => emuterra_session::tr!("transfer-queue.resume-all"),
        }
    }
}

/// One transfer of the panel.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarQueueRow {
    /// The row's index in the queue (the table's [`Hit::FilesQueueRow`]).
    pub index: usize,
    /// The engine's id of the task (the table's [`Hit::FilesRowAction`]).
    pub id: u64,
    /// The file's name.
    pub name: String,
    /// Where the task is.
    pub state: QueueState,
    /// Bytes moved.
    pub done: u64,
    /// Bytes there are.
    pub total: u64,
    /// The speed (`7.6 MiB/s`), when the row is moving and one is known.
    pub speed: Option<String>,
    /// Time left (`2 min left`), when known.
    pub eta: Option<String>,
    /// Why a failed transfer failed (the tooltip).
    pub error: Option<String>,
    /// Whether this is the chosen row (the keyboard's and the table's).
    pub chosen: bool,
}

/// What the sidebar's panel shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SidebarQueueView {
    /// The totals, as whole parts (`1 active`, `7.6 MiB/s`...), most important
    /// first; the painter drops parts from the end rather than cut one.
    pub totals: Vec<String>,
    /// Every transfer the panel has, most recent first.
    pub rows: Vec<SidebarQueueRow>,
    /// How many rows the person wants to see.
    pub pref_rows: u32,
    /// The bulk button, when something can be paused or resumed.
    pub bulk: Option<QueueBulk>,
    /// Whether the panel has the keyboard (Tab from the list).
    pub focused: bool,
}

impl SidebarQueueView {
    /// What the layout needs to know.
    pub fn want(&self) -> PanelWant {
        PanelWant {
            total: self.rows.len().min(u8::MAX as usize) as u8,
            pref: self.pref_rows.clamp(1, PANEL_MAX_ROWS as u32) as u8,
        }
    }

    /// How many icon slots the rows reserve: the most actions any shown row
    /// carries, so every row's buttons start at the same place.
    pub fn action_slots(&self, shown: usize) -> usize {
        self.rows
            .iter()
            .take(shown)
            .map(|row| row_action_set(row.state).len())
            .max()
            .unwrap_or(0)
    }
}

/// The bands of the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayout {
    /// The whole panel; empty when there is none.
    pub panel: Band,
    /// The handle on the top edge: dragged to resize, at least 6 px tall.
    pub grip: Band,
    /// The totals line.
    pub totals: Band,
    /// The row of buttons under the totals.
    pub buttons: Band,
    /// The transfer rows; the first `shown` are used.
    pub rows: [Band; PANEL_MAX_ROWS],
    /// How many rows are shown.
    pub shown: usize,
    /// The *+N more* line; empty when nothing is hidden.
    pub more: Band,
}

impl PanelLayout {
    /// No panel.
    pub const NONE: PanelLayout = PanelLayout {
        panel: Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        grip: Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        totals: Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        buttons: Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        rows: [Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }; PANEL_MAX_ROWS],
        shown: 0,
        more: Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
    };

    /// Whether the panel is on the screen.
    pub fn is_shown(&self) -> bool {
        !self.panel.is_empty()
    }
}

/// The height of the drag handle: at least 6 px at every scale.
pub fn panel_grip_height(cfg: &ChromeConfig) -> f32 {
    (6.0 * cfg.scale).round().max(6.0)
}

/// The height of one transfer row: the icon line (24 px, the table's own
/// target) and a list row for the bar.
pub fn panel_row_height(cfg: &ChromeConfig) -> f32 {
    queue_action_side(cfg) + cfg.tree_row_height + cfg.units(0.5)
}

/// Where the panel stands: above the status row (`bottom`), and never so tall
/// that fewer than two list rows remain above it (`top`).
///
/// The panel keeps as many of the wanted rows as fit and none when not even
/// one row fits; the *+N more* line appears when transfers are hidden.
pub fn panel_layout(
    l: &Layout,
    cfg: &ChromeConfig,
    want: PanelWant,
    top: f32,
    bottom: f32,
) -> PanelLayout {
    if want.total == 0 {
        return PanelLayout::NONE;
    }
    let total = want.total as usize;
    let grip_h = panel_grip_height(cfg);
    let line = cfg.tree_row_height;
    let button_h = queue_action_side(cfg);
    let head_h = grip_h + line + button_h + cfg.units(0.5);
    let row_h = panel_row_height(cfg);
    let avail = (bottom - top).max(0.0);
    let wanted = total.min(want.pref.max(1) as usize).min(PANEL_MAX_ROWS);
    let mut shown = 0;
    for n in (1..=wanted).rev() {
        let more = if total > n { line } else { 0.0 };
        if head_h + n as f32 * row_h + more <= avail + 0.01 {
            shown = n;
            break;
        }
    }
    if shown == 0 {
        return PanelLayout::NONE;
    }
    let more_h = if total > shown { line } else { 0.0 };
    let h = head_h + shown as f32 * row_h + more_h;
    let y = bottom - h;
    let x = l.sidebar.x;
    let w = l.sidebar.w;
    let grip = Band::at(x, y, w, grip_h);
    let totals = Band::at(x, y + grip_h, w, line);
    let buttons = Band::at(x, totals.y + line, w, button_h);
    let mut rows = [Band::at(0.0, 0.0, 0.0, 0.0); PANEL_MAX_ROWS];
    let first = buttons.y + button_h + cfg.units(0.5);
    for (i, row) in rows.iter_mut().enumerate().take(shown) {
        *row = Band::at(x, first + i as f32 * row_h, w, row_h);
    }
    let more = if more_h > 0.0 {
        Band::at(x, first + shown as f32 * row_h, w, more_h)
    } else {
        Band::at(0.0, 0.0, 0.0, 0.0)
    };
    PanelLayout {
        panel: Band::at(x, y, w, h),
        grip,
        totals,
        buttons,
        rows,
        shown,
        more,
    }
}

/// The inner pieces of one transfer row.
#[derive(Debug, Clone, PartialEq)]
pub struct RowParts {
    /// Where the name is drawn (to the left of the buttons).
    pub name: Band,
    /// The bar line under the name.
    pub line2: Band,
    /// The icon buttons, left to right: the primary action first and the
    /// destructive one last, as in the queue table.
    pub actions: Vec<(crate::chrome::RowAction, Band)>,
}

/// The pieces of a row, from its band and the number of icon slots.
pub fn row_parts(cfg: &ChromeConfig, row: Band, state: QueueState, slots: usize) -> RowParts {
    let pad = cfg.units(1.0);
    let side = queue_action_side(cfg);
    let gap = queue_action_gap(cfg);
    let block_w = if slots == 0 {
        0.0
    } else {
        slots as f32 * side + (slots - 1) as f32 * gap
    };
    let block_x = row.x + row.w - pad - block_w;
    let mut actions = Vec::new();
    for (i, action) in row_action_set(state).iter().enumerate() {
        actions.push((
            *action,
            Band::at(block_x + i as f32 * (side + gap), row.y, side, side),
        ));
    }
    let name_w = (block_x - cfg.units(0.5) - (row.x + pad)).max(0.0);
    RowParts {
        name: Band::at(row.x + pad, row.y, name_w, side),
        line2: Band::at(
            row.x + pad,
            row.y + side,
            (row.w - 2.0 * pad).max(0.0),
            cfg.tree_row_height,
        ),
        actions,
    }
}

/// The longest run of whole `parts` (joined by ` · `) that fits `room`.
///
/// A part is never cut: the parts that do not fit are left out from the end.
/// When not even the first fits it is cut, because the line must say
/// something.
pub fn fit_parts(m: &Measurer<'_>, parts: &[String], room: f32) -> String {
    for n in (1..=parts.len()).rev() {
        let text = parts[..n].join(" · ");
        if m.width(&text) <= room {
            return text;
        }
    }
    parts
        .first()
        .map(|first| m.ellipsize(first, room))
        .unwrap_or_default()
}

/// The words and the bar of a row's second line.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressLine {
    /// The bar's width; `None` for a row with no bytes to count.
    pub bar: Option<f32>,
    /// `38 %`, set against the bar's right end.
    pub percent: Option<String>,
    /// The trailing words (state word, or speed and time left).
    pub trail: Option<String>,
}

/// Decides what fits on a row's second line of `room` pixels.
pub fn progress_line(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    row: &SidebarQueueRow,
    room: f32,
) -> ProgressLine {
    let gap = cfg.units(1.0);
    if !queue_row_has_bar(row.state, row.total) {
        let word = row.state.label();
        return ProgressLine {
            bar: None,
            percent: None,
            trail: Some(m.ellipsize(&word, room)),
        };
    }
    let share = (row.done as f64 / row.total.max(1) as f64).clamp(0.0, 1.0);
    let percent = format!("{} %", (share * 100.0).round() as u32);
    let percent_w = m.width("100 %");
    let min_bar = 32.0 * cfg.scale;
    let mut candidates: Vec<String> = Vec::new();
    match row.state {
        QueueState::Running | QueueState::Verifying => {
            if let (Some(speed), Some(eta)) = (&row.speed, &row.eta) {
                candidates.push(format!("{speed} · {eta}"));
            }
            if let Some(speed) = &row.speed {
                candidates.push(speed.clone());
            }
        }
        _ => candidates.push(row.state.label()),
    }
    let spare = room - percent_w - gap - min_bar;
    let trail = candidates
        .into_iter()
        .find(|text| m.width(text) + gap <= spare);
    let trail_w = trail.as_ref().map_or(0.0, |text| m.width(text) + gap);
    let bar = (room - percent_w - gap - trail_w).max(0.0);
    ProgressLine {
        bar: Some(bar),
        percent: Some(percent),
        trail,
    }
}

/// The labels of the two buttons and their bands: the bulk action first (the
/// primary one, at the left), *Open in Files* next.
///
/// When both do not fit, *Open in Files* is shortened; when still not, the
/// bulk button goes (every row has its own pause) and *Open in Files* stays,
/// because it is the way to the whole queue.
pub fn button_bands(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    band: Band,
    bulk: Option<QueueBulk>,
) -> (Option<(QueueBulk, Band)>, (Band, String)) {
    let tokens = crate::look::FormTokens::from(cfg);
    let pad = cfg.units(1.0);
    let gap = tokens.button_gap;
    let width =
        |label: &str| (m.width(label) + 2.0 * tokens.button_pad).max(tokens.inline_button_min_w);
    let room = (band.w - 2.0 * pad).max(0.0);
    let full = emuterra_session::tr!("sidebar-transfers.open");
    let short = emuterra_session::tr!("sidebar-transfers.open-short");
    let at = |x: f32, w: f32| Band::at(x, band.y, w, band.h);
    if let Some(bulk) = bulk {
        let bulk_w = width(&bulk.label());
        for label in [&full, &short] {
            let open_w = width(label);
            if bulk_w + gap + open_w <= room {
                let x = band.x + pad;
                return (
                    Some((bulk, at(x, bulk_w))),
                    (at(x + bulk_w + gap, open_w), label.clone()),
                );
            }
        }
    }
    let label = if width(&full) <= room { full } else { short };
    let w = width(&label).min(room);
    (None, (at(band.x + pad, w), label))
}

/// The targets of the panel, from the one layout the painter also reads.
pub fn panel_hits(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    place: &PanelLayout,
    view: &SidebarQueueView,
) -> Vec<Spot> {
    let mut hits = Vec::new();
    if !place.is_shown() {
        return hits;
    }
    hits.push(Spot {
        hit: Hit::SidebarTransfersGrip,
        band: place.grip,
    });
    let (bulk, open) = button_bands(m, cfg, place.buttons, view.bulk);
    if let Some((bulk, band)) = bulk {
        hits.push(Spot {
            hit: Hit::FilesQueueButton(bulk.key()),
            band,
        });
    }
    hits.push(Spot {
        hit: Hit::SidebarTransfers,
        band: open.0,
    });
    let slots = view.action_slots(place.shown);
    for (row, band) in view.rows.iter().zip(place.rows.iter()).take(place.shown) {
        hits.push(Spot {
            hit: Hit::FilesQueueRow(row.index),
            band: *band,
        });
        for (action, abox) in row_parts(cfg, *band, row.state, slots).actions {
            hits.push(Spot {
                hit: Hit::FilesRowAction(row.id, action),
                band: abox,
            });
        }
    }
    if !place.more.is_empty() {
        hits.push(Spot {
            hit: Hit::SidebarTransfers,
            band: place.more,
        });
    }
    hits
}

/// Paints the panel.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly instead of reading a struct of globals"
)]
pub(crate) fn paint_queue_panel(
    m: &Measurer<'_>,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    place: &PanelLayout,
    view: &SidebarQueueView,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    if !place.is_shown() {
        return;
    }
    let px = m.px;
    let pad = cfg.units(1.0);
    fill(c, &place.panel, cfg.surface_2);

    // The handle: a hairline across the top edge and a short bar in its
    // middle, brighter under the pointer, so the edge reads as draggable.
    let hovered = state.hovered.as_ref() == Some(&Hit::SidebarTransfersGrip)
        || state.pressed.as_ref() == Some(&Hit::SidebarTransfersGrip);
    fill(
        c,
        &Band::at(place.grip.x, place.grip.y, place.grip.w, 1.0),
        cfg.border,
    );
    let bar_w = (28.0 * cfg.scale).min(place.grip.w);
    let bar_h = (2.0 * cfg.scale).round().max(2.0);
    fill(
        c,
        &Band::at(
            place.grip.x + (place.grip.w - bar_w) * 0.5,
            place.grip.y + (place.grip.h - bar_h) * 0.5,
            bar_w,
            bar_h,
        ),
        if hovered {
            cfg.text_primary
        } else {
            cfg.text_muted
        },
    );

    // The totals: whole parts only.
    let room = (place.totals.w - 2.0 * pad).max(0.0);
    c.labels.push(Label {
        x: place.totals.x + pad,
        y: text_y(&place.totals, m),
        text: fit_parts(m, &view.totals, room),
        color: cfg.text_muted,
        face: FaceId::UI,
        px,
    });

    // The buttons.
    let (bulk, open) = button_bands(m, cfg, place.buttons, view.bulk);
    if let Some((bulk, band)) = bulk {
        super::quick_connect::paint_state_button(
            c,
            m,
            cfg,
            state,
            band,
            Hit::FilesQueueButton(bulk.key()),
            &bulk.label(),
        );
    }
    super::quick_connect::paint_state_button(
        c,
        m,
        cfg,
        state,
        open.0,
        Hit::SidebarTransfers,
        &open.1,
    );

    // The rows.
    let slots = view.action_slots(place.shown);
    for (row, band) in view.rows.iter().zip(place.rows.iter()).take(place.shown) {
        let hit = Hit::FilesQueueRow(row.index);
        let hovered = state.hovered.as_ref() == Some(&hit);
        paint_file_selection(c, cfg, band, row.chosen, hovered, view.focused);
        if row.chosen && view.focused {
            focus_ring(c, band, cfg);
        }
        let parts = row_parts(cfg, *band, row.state, slots);
        let muted = row.state == QueueState::Failed;
        c.labels.push(Label {
            x: parts.name.x,
            y: text_y(&parts.name, m),
            text: ellipsize_name(m, &row.name, parts.name.w),
            color: if muted { cfg.danger } else { cfg.text_primary },
            face: FaceId::UI,
            px,
        });
        for (action, abox) in &parts.actions {
            paint_row_action(m, c, cfg, state, icons, row.id, *action, abox);
        }
        let line = progress_line(m, cfg, row, parts.line2.w);
        let gap = cfg.units(1.0);
        let mut x = parts.line2.x;
        if let (Some(bar_w), Some(percent)) = (line.bar, &line.percent) {
            let h = (parts.line2.h * 0.3).max(4.0);
            let bar = Band::at(x, parts.line2.y + (parts.line2.h - h) * 0.5, bar_w, h);
            fill(c, &bar, cfg.sunken);
            let share = (row.done as f64 / row.total.max(1) as f64).clamp(0.0, 1.0) as f32;
            let colour = match row.state {
                QueueState::Done => cfg.success,
                QueueState::Paused => cfg.text_muted,
                _ => cfg.accent,
            };
            fill(c, &Band::at(bar.x, bar.y, bar.w * share, bar.h), colour);
            let percent_w = m.width("100 %");
            c.labels.push(Label {
                x: x + bar_w + gap + percent_w - m.width(percent),
                y: text_y(&parts.line2, m),
                text: percent.clone(),
                color: cfg.text_primary,
                face: FaceId::UI,
                px,
            });
            x += bar_w + gap + percent_w + gap;
        }
        if let Some(trail) = line.trail {
            c.labels.push(Label {
                x,
                y: text_y(&parts.line2, m),
                text: trail,
                color: if muted { cfg.danger } else { cfg.text_muted },
                face: FaceId::UI,
                px,
            });
        }
    }

    // *+N more*.
    if !place.more.is_empty() {
        let hidden = view.rows.len().saturating_sub(place.shown);
        c.labels.push(Label {
            x: place.more.x + pad,
            y: text_y(&place.more, m),
            text: m.ellipsize(
                &emuterra_session::tr!(
                    "sidebar-transfers.more",
                    "count" => &hidden.to_string()
                ),
                (place.more.w - 2.0 * pad).max(0.0),
            ),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }
}
