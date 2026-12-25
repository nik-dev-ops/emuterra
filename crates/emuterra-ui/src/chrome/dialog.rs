//! The body of a dialog window.
//!
//! A dialog window is framed by the OS, so its panel has no scrim, no plate
//! border, no title-bar close and no drag handle: the panel **is** the window's
//! client band. This module is the one entry for the window lane: it takes the
//! pieces the panel owns ([`DialogFacts`]) and answers three questions with the
//! same geometry — how big the content wants to be ([`dialog_content_size`]),
//! what to draw ([`paint_dialog`]) and what is under the pointer ([`hit_dialog`]).
//! The three agree because all of them run the sheet's own layout code inside
//! [`with_dialog_frame`].

use emuterra_termgpu::pipeline::Chrome;

use super::{
    hit_modal, modal_button_spots_in, modal_foot_buttons_band, modal_geometry_framed,
    modal_geometry_with_help, modal_measurer, paint_modal, with_dialog_frame,
    with_table_layout_policy, Band, ChromeConfig, ChromeState, Hit, HitMap, Layout, Measurer,
    ModalPanel, PanelFrame,
};
use crate::icons::{IconId, IconResolver};
use crate::modal::{Modal, PanelKind};

/// What the dialog window's panel needs, without the window's own types.
#[derive(Debug, Clone, Copy)]
pub struct DialogFacts<'a> {
    /// The panel.
    pub modal: &'a Modal,
    /// Its icon.
    pub icon: IconId,
    /// The scroll offset, in rows (a fractional wheel position is rounded).
    pub scroll: f32,
    /// Whether the help lines are shown.
    pub help_visible: bool,
    /// The kind of panel, which fixes its minimum size and footer height.
    pub kind: PanelKind,
    /// The title the panel shows (the window's title when it differs from the model's).
    pub title: &'a str,
}

/// The interaction of the pointer with the dialog, for hover and pressed looks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DialogInteraction {
    /// The target under the pointer.
    pub hovered: Option<Hit>,
    /// The target held down.
    pub pressed: Option<Hit>,
}

/// A layout in which the client band is the whole window and the terminal band.
pub fn dialog_layout(client: Band) -> Layout {
    let none = Band::at(client.x, client.y, 0.0, 0.0);
    Layout {
        window: client,
        menu_bar: none,
        toolbar: none,
        side_tabs: none,
        quick_connect: none,
        sidebar: none,
        splitter: none,
        tab_bar: none,
        status_bar: none,
        terminal: client,
    }
}

fn panel_of<'a>(facts: &DialogFacts<'a>, client: Band) -> ModalPanel<'a> {
    let _ = client;
    ModalPanel {
        title: facts.title,
        rows: &facts.modal.rows,
        help_visible: facts.help_visible,
        scroll: facts.scroll.max(0.0).round() as usize,
        origin: None,
        icon: facts.icon,
        select_popup: facts.modal.select_popup.as_ref(),
        focus: Some(facts.modal.focus),
        close_focused: false,
    }
}

/// The sizes of a dialog window's client area, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogSizes {
    /// What the content wants: the size the window opens at.
    pub natural: (f32, f32),
    /// The smallest size at which every control stays reachable. Equal to
    /// `natural` for a window that is not resizable.
    pub min: (f32, f32),
}

/// The widest a single-column form's content grows, in logical pixels.
const FORM_CONTENT_MAX_W: f32 = 720.0;
/// The widest a table window opens, in logical pixels.
const TABLE_DEFAULT_MAX_W: f32 = 960.0;
/// The share of the work area a window may open at.
const WORK_AREA_SHARE: f32 = 0.9;
/// The rows a list or a multi-line field keeps at the window's minimum.
const MIN_GROWING_ROWS: usize = 3;

/// The size, in pixels, the content asks of the window's client area: the panel's
/// natural width and height at `cfg`.
///
/// Only a panel with a navigation rail is held to its kind's minimum height; every
/// other window is as tall as its content plus the foot (no half-empty
/// windows). The answer is not clamped to a screen; see [`dialog_sizes`].
pub fn dialog_content_size(
    m: &Measurer,
    cfg: &ChromeConfig,
    facts: &DialogFacts<'_>,
) -> (f32, f32) {
    dialog_sizes(m, cfg, facts, None).natural
}

/// The natural and the minimum size of a dialog window, held to 90 % of the work
/// area (`work`, physical pixels) when it is known.
pub fn dialog_sizes(
    m: &Measurer,
    cfg: &ChromeConfig,
    facts: &DialogFacts<'_>,
    work: Option<(f32, f32)>,
) -> DialogSizes {
    super::modal::with_modal_min_rows(facts.modal.min_rows, || {
        with_table_layout_policy(
            &facts.modal.column_widths,
            facts.modal.table_width,
            &facts.modal.table_columns,
            || dialog_sizes_inner(m, cfg, facts, work),
        )
    })
}

/// How much shorter than its natural height the window may get: the rows a list
/// or a multi-line field gives up beyond [`MIN_GROWING_ROWS`].
fn shrinkable_h(m: &Measurer, cfg: &ChromeConfig, rows: &[crate::modal::ModalRow]) -> f32 {
    rows.iter()
        .map(|row| match row {
            crate::modal::ModalRow::List { visible, .. } => {
                visible.saturating_sub(MIN_GROWING_ROWS) as f32 * super::modal::list_item_h(m)
            }
            crate::modal::ModalRow::Input { field, .. } if field.is_multiline() => {
                field.rows().saturating_sub(MIN_GROWING_ROWS) as f32
                    * super::modal::modal_line_h(cfg)
            }
            _ => 0.0,
        })
        .sum()
}

fn dialog_sizes_inner(
    m: &Measurer,
    cfg: &ChromeConfig,
    facts: &DialogFacts<'_>,
    work: Option<(f32, f32)>,
) -> DialogSizes {
    let (min_w, min_h) = facts.kind.min_size();
    let (kind_w, kind_h) = (min_w * cfg.scale, min_h * cfg.scale);
    let cap = |size: (f32, f32)| -> (f32, f32) {
        match work {
            Some((w, h)) => (
                size.0.min(w * WORK_AREA_SHARE),
                size.1.min(h * WORK_AREA_SHARE),
            ),
            None => size,
        }
    };
    let resizable = facts.modal.is_resizable();
    // A navigation list stands in a rail beside the body. The window is then the
    // kind's minimum width, and the body is measured **in the window's own frame at
    // the width the rail leaves it**: the rows wrap and stack by the width they have
    // (the sheet's frame lays them out at its own width, which came out ~30 px short
    // for Basic). The window is at least as tall as the list under the first rows.
    if let Some(nav) = facts
        .modal
        .rows
        .iter()
        .position(|row| matches!(row, crate::modal::ModalRow::Nav { .. }))
    {
        let w = kind_w;
        let client = Band::at(0.0, 0.0, w, 4096.0 * cfg.scale);
        let l = dialog_layout(client);
        // The window is as tall as the **tallest section**: every section's rows
        // are measured at the real column width, so switching sections never resizes
        // the window and nothing is clipped. Without the siblings it is the shown rows.
        let own = [facts.modal.rows.clone()];
        let sections: &[Vec<crate::modal::ModalRow>] = if facts.modal.measure_sections.is_empty() {
            &own
        } else {
            &facts.modal.measure_sections
        };
        let natural = sections
            .iter()
            .map(|rows| {
                with_dialog_frame(PanelFrame::Window { client }, facts.kind, || {
                    super::modal::modal_geometry_natural(
                        &l,
                        cfg,
                        m,
                        facts.title,
                        rows,
                        facts.help_visible,
                        PanelFrame::Window { client },
                        facts.kind,
                    )
                })
                .natural_h
            })
            .fold(0.0f32, f32::max);
        let mut h = natural;
        if let crate::modal::ModalRow::Nav { items, .. } = &facts.modal.rows[nav] {
            let tokens = crate::design::tokens(cfg);
            let list_h = tokens.metrics.nav_item_h * items.len() as f32;
            let above = super::modal::modal_pad(cfg)
                + super::modal::modal_title_h(m, cfg)
                + super::modal::modal_body_gap(cfg)
                + facts.modal.rows[..nav]
                    .iter()
                    .map(|_| super::modal::modal_line_h(cfg))
                    .sum::<f32>();
            h = h.max(above + list_h + footer_reserve(cfg, facts.kind));
        }
        // Only a panel with a rail is held to its kind's minimum height.
        let natural = cap((w, h.max(kind_h)));
        // A rail panel that can be resized (Edit session, whose Note field grows)
        // opens at the size that holds its tallest section, and that size is also
        // its minimum: a smaller window would clip a section, and the
        // frame must not change as the person moves between sections.
        let min = if resizable {
            natural
        } else {
            (kind_w.min(natural.0), kind_h.min(natural.1))
        };
        return DialogSizes { natural, min };
    }
    // The natural width is the sheet's own arithmetic in an unbounded band, held
    // to the kind's minimum width; a single-column form's content stops at 720 px and a table opens at most 960 px wide.
    let is_table = facts
        .modal
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::ColumnHeader(_)));
    let big = Band::at(0.0, 0.0, 4096.0 * cfg.scale, 4096.0 * cfg.scale);
    let l = dialog_layout(big);
    let sheet = with_dialog_frame(PanelFrame::Sheet, facts.kind, || {
        modal_geometry_framed(
            &l,
            cfg,
            m,
            facts.title,
            &facts.modal.rows,
            0,
            None,
            facts.help_visible,
            PanelFrame::Sheet,
            facts.kind,
        )
    });
    let pad = super::modal::modal_pad(cfg);
    let w_cap = if is_table {
        // 960 px, unless the facts of the row (every column but the last, which
        // gives way down to its floor) need more: a fact is never cut.
        let mm = super::modal_measurer(m, cfg);
        let natural = super::table_natural_columns(&facts.modal.rows, &mm);
        let tokens = crate::look::FormTokens::from(cfg);
        let lead = natural.len().saturating_sub(1);
        let facts_w = tokens.check_side
            + tokens.check_gap
            + crate::design::fixed::VALUE_GAP * lead as f32
            + natural.iter().take(lead).sum::<f32>()
            + crate::design::fixed::TABLE_LAST_FLOOR
            + 2.0 * pad;
        (TABLE_DEFAULT_MAX_W * cfg.scale).max(facts_w)
    } else {
        // A foot that would wrap gets the room it needs; the work-area
        // share below still bounds it.
        (FORM_CONTENT_MAX_W * cfg.scale + 2.0 * pad).max(super::modal::foot_natural_w(
            m,
            cfg,
            &facts.modal.rows,
        ))
    };
    let w = sheet.band.w.min(w_cap).max(kind_w);
    // The height is the content's, measured in the window's own frame at that width.
    let client = Band::at(0.0, 0.0, w, 4096.0 * cfg.scale);
    let l = dialog_layout(client);
    let framed = with_dialog_frame(PanelFrame::Window { client }, facts.kind, || {
        super::modal::modal_geometry_natural(
            &l,
            cfg,
            m,
            facts.title,
            &facts.modal.rows,
            facts.help_visible,
            PanelFrame::Window { client },
            facts.kind,
        )
    });
    let natural_w = cap((w, framed.natural_h)).0;
    let narrow_w = kind_w.min(natural_w);
    let narrow = if (narrow_w - w).abs() < 0.5 {
        framed.natural_h
    } else {
        let client = Band::at(0.0, 0.0, narrow_w, 4096.0 * cfg.scale);
        let l = dialog_layout(client);
        with_dialog_frame(PanelFrame::Window { client }, facts.kind, || {
            super::modal::modal_geometry_natural(
                &l,
                cfg,
                m,
                facts.title,
                &facts.modal.rows,
                facts.help_visible,
                PanelFrame::Window { client },
                facts.kind,
            )
        })
        .natural_h
    };
    // A table window's minimum width is its manager kind's 640 px (B5): the
    // columns give way instead of the window refusing to be narrowed. Its
    // natural height is at least the height the content needs at that minimum
    // width, so opening never puts the minimum above the natural size.
    let natural_h = if is_table {
        framed.natural_h.max(narrow)
    } else {
        framed.natural_h
    };
    let natural = cap((w, natural_h));
    let min = if resizable {
        let (min_w, h) = if is_table || narrow <= framed.natural_h + 0.5 {
            (narrow_w, narrow)
        } else {
            (natural.0, framed.natural_h)
        };
        (
            min_w,
            (h - shrinkable_h(m, cfg, &facts.modal.rows))
                .max(0.0)
                .min(natural.1),
        )
    } else {
        natural
    };
    DialogSizes { natural, min }
}

/// Paints the panel into `c` over the client band `client`.
pub fn paint_dialog(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    client: Band,
    facts: &DialogFacts<'_>,
    interaction: &DialogInteraction,
    icons: IconResolver<'_>,
) {
    let l = dialog_layout(client);
    let mut state = ChromeState::for_dialog(interaction);
    state.modal = Some(panel_of(facts, client));
    super::modal::with_modal_min_rows(facts.modal.min_rows, || {
        with_table_layout_policy(
            &facts.modal.column_widths,
            facts.modal.table_width,
            &facts.modal.table_columns,
            || {
                with_dialog_frame(PanelFrame::Window { client }, facts.kind, || {
                    paint_modal(
                        m,
                        c,
                        &l,
                        cfg,
                        state.modal.as_ref().expect("set"),
                        &state,
                        icons,
                    );
                    paint_status(m, c, cfg, &l, facts);
                });
            },
        );
    });
}

/// The footer's status text: between the help toggle (and the left group) and the
/// first button of the right group, cut with an ellipsis, in the help colour. A
/// scroll note stands in the same place and wins.
fn paint_status(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    l: &Layout,
    facts: &DialogFacts<'_>,
) {
    let Some(status) = facts.modal.footer_status.as_deref() else {
        return;
    };
    let m = &modal_measurer(m, cfg);
    let geo = modal_geometry_with_help(
        l,
        cfg,
        m,
        facts.title,
        &facts.modal.rows,
        facts.scroll.max(0.0).round() as usize,
        None,
        facts.help_visible,
    );
    let (Some(foot), Some(foot_band), Some(buttons_band)) =
        (geo.foot, geo.foot_band, modal_foot_buttons_band(&geo, cfg))
    else {
        return;
    };
    if geo.foot_note.is_some() {
        return;
    }
    let buttons = match facts.modal.rows.get(foot) {
        Some(crate::modal::ModalRow::Buttons { buttons, .. }) => buttons.as_slice(),
        _ => return,
    };
    let spots = modal_button_spots_in(m, cfg, &buttons_band, buttons, true);
    let first_line = |band: &Band| band.y < buttons_band.y + buttons_band.h * 0.5;
    let right = spots
        .iter()
        .filter(|(_, b)| first_line(b))
        .map(|(_, b)| b.x)
        .fold(foot_band.x + foot_band.w, f32::min);
    let left = spots
        .iter()
        .filter(|(i, b)| buttons[*i].foot_left && first_line(b))
        .map(|(_, b)| b.x + b.w)
        .fold(foot_band.x, f32::max);
    let gap = crate::design::tokens(cfg).spacing.sm;
    let room = (right - left - gap * 2.0).max(0.0);
    if room <= 0.0 {
        return;
    }
    let small = m.with_px(crate::design::tokens(cfg).type_size.secondary);
    let line = Band {
        x: left + gap,
        y: buttons_band.y,
        w: room,
        h: crate::design::tokens(cfg).control_h.min(buttons_band.h),
    };
    c.labels.push(emuterra_termgpu::pipeline::Label {
        x: line.x,
        y: super::text_y(&line, &small),
        text: small.ellipsize(status, room),
        color: crate::look::FormTokens::from(cfg).help,
        face: emuterra_termgpu::pipeline::FaceId::UI,
        px: small.px,
    });
}

/// Fills `hits` with the panel's targets over the client band `client`.
pub fn hit_dialog(
    m: &Measurer,
    cfg: &ChromeConfig,
    facts: &DialogFacts<'_>,
    client: Band,
    hits: &mut HitMap,
) {
    let l = dialog_layout(client);
    let mut state = ChromeState::for_dialog(&DialogInteraction::default());
    state.modal = Some(panel_of(facts, client));
    super::modal::with_modal_min_rows(facts.modal.min_rows, || {
        with_table_layout_policy(
            &facts.modal.column_widths,
            facts.modal.table_width,
            &facts.modal.table_columns,
            || {
                with_dialog_frame(PanelFrame::Window { client }, facts.kind, || {
                    hit_modal(hits, m, &l, cfg, &state);
                });
            },
        );
    });
}

/// The room under the body that the footer and the padding take.
fn footer_reserve(cfg: &ChromeConfig, kind: crate::modal::PanelKind) -> f32 {
    super::modal::footer_reserve(cfg, kind)
}
