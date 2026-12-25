use super::*;

/// What the quick-connect row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuickConnect<'a> {
    /// Not focused: the row is a **hint**, and the hint must not look like a field
    /// waiting for text.
    #[default]
    Hint,
    /// Focused, empty: a field with the caret in it.
    Empty,
    /// Focused, with this in it.
    Typing(&'a str),
    /// Focused, with a selected grapheme range.
    TypingSelection(&'a str, (usize, usize)),
}
impl QuickConnect<'_> {
    /// The row's text, and whether it is drawn as a field.
    pub fn as_field(&self) -> Option<&str> {
        match self {
            QuickConnect::Hint => None,
            QuickConnect::Empty => Some(""),
            QuickConnect::Typing(t) => Some(t),
            QuickConnect::TypingSelection(t, _) => Some(t),
        }
    }

    /// Whether the row has the keyboard.
    pub fn focused(&self) -> bool {
        !matches!(self, QuickConnect::Hint)
    }
}

/// The quick-connect field's **border**, in pixels.
///
/// ## Why this is not `cfg.border_px`
///
/// A 4 px frame around a field is a different object with a different job, and inside
/// `ui.quick_connect_height = 24` it left `24 − 2 × 4 (padding) − 2 × 4 (frame) = 8 px`
/// for a line of **14.52 px** — which is what the Windows capture showed, the hint's top
/// and bottom under the frame.
///
/// It is a `const` rather than a key because the key table lists
/// only `ui.side_tab_width` and `ui.splitter_hit_px`.
pub const QUICK_FIELD_BORDER_PX: f32 = 1.0;

/// The rectangle **inside** the search bar's plate: where the icon, the needle and
/// the caret go.
///
/// **One function** and not an arithmetic repeated in the painter and in the tests:
/// the caret's band is measured against this box, and a box computed twice is two
/// boxes.
pub fn search_inner(bar: Band) -> Band {
    Band::at(
        bar.x + SEARCH_BAR_PAD,
        bar.y + SEARCH_BAR_PAD,
        (bar.w - SEARCH_BAR_PAD * 2.0).max(0.0),
        (bar.h - SEARCH_BAR_PAD * 2.0).max(0.0),
    )
}

/// The rectangle **inside** a field's border: where text and the icon go.
///
/// `Rect::bordered` draws its frame **inside** the rect, so a field's usable area is its
/// own box less the frame on all four sides. Every painter that writes inside a bordered
/// control asks this, and the quick-connect field was the one that did not — which is the
/// whole of the second defect in the capture.
pub fn field_inner(field: Band, border: f32) -> Band {
    let b = border.max(0.0);
    Band::at(
        field.x + b,
        field.y + b,
        (field.w - b * 2.0).max(0.0),
        (field.h - b * 2.0).max(0.0),
    )
}

/// The sidebar's **header band**.
///
/// On the Sessions tab it holds the search box (`paint_sidebar` draws it, on this
/// band's own colour); on every other tab it names the tab. The quick-connect field
/// this band used to hold was folded into the search box.
pub(super) fn paint_quick_connect(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
) {
    if l.quick_connect.is_empty() {
        return;
    }
    // The band's own colour is the sidebar's by default — the field is drawn
    // inside it, and a band of `surface_3` here would put a horizontal stripe
    // across the left column. `ui.quick_connect_bg`, when the person chose it,
    // replaces it.
    fill(c, &l.quick_connect, cfg.quick_connect_bg);
    // The quick-connect field belongs to the Sessions tab: another tab's band
    // carries that tab's name instead.
    if state.side_tab != SideTab::Sessions {
        let band = l.quick_connect;
        // The SFTP tab's header also names the **host** and its **state** (Files
        // redesign, defect 22): a dot (success, warning while loading, danger
        // when the listing failed), the alias and the state word, right-aligned
        // in the same band, so nothing moves.
        let mut title_room = (band.w - cfg.units(4.0)).max(0.0);
        if let (SideTab::Sftp, Some(view)) = (state.side_tab, state.sftp) {
            let (colour, word) = if view.state.is_some() {
                (cfg.danger, emuterra_session::tr!("sftp-header.failed"))
            } else if view.load.dims_rows() || view.load.shows_bar() {
                (cfg.warning, emuterra_session::tr!("sftp-header.loading"))
            } else {
                (cfg.success, emuterra_session::tr!("sftp-header.connected"))
            };
            let alias = view.alias.as_deref().map(str::trim).unwrap_or("");
            let text = if alias.is_empty() {
                word
            } else {
                format!("{alias} · {word}")
            };
            let dot = cfg.units(1.0).max(6.0);
            let title_w = m.width(&state.side_tab.label());
            let right_room =
                (title_room - title_w - cfg.units(2.0) - dot - cfg.units(1.0)).max(0.0);
            if right_room > m.width("…") * 2.0 {
                let shown = m.ellipsize(&text, right_room);
                let text_w = m.width(&shown);
                let right = band.x + band.w - cfg.units(2.0);
                c.labels.push(Label {
                    x: right - text_w,
                    y: text_y(&band, m),
                    text: shown,
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
                let dot_x = right - text_w - cfg.units(1.0) - dot;
                c.rects.push(
                    Rect::solid(dot_x, band.y + (band.h - dot) * 0.5, dot, dot, colour)
                        .rounded(dot * 0.5),
                );
                title_room = (dot_x - band.x - cfg.units(3.0)).max(0.0);
            }
        }
        c.labels.push(Label {
            x: band.x + cfg.units(2.0),
            y: text_y(&band, m),
            text: m.ellipsize(&state.side_tab.label(), title_room),
            color: cfg.text_primary,
            face: FaceId::UI_STRONG,
            px: m.px,
        });
    }
    // On the Sessions tab the band holds the search box, which `paint_sidebar` draws.
}

/// Draws the **tunnels panel**.
///
/// The rows come **from the map**, for the reason the tree's rows and the SFTP
/// pane's rows come from it: the row that is drawn and the row that is clicked
/// have to be the same row, and a painter that decided again is a painter that
/// can disagree with the click handler.
///
/// Each row is three things side by side: the tunnel's own **text**, the
/// **sparkline** of its traffic, and the **action** — *Start* or *Stop* — at the
/// right edge.
pub(super) fn paint_tunnel_panel(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
) {
    let px = m.px;
    // The button under the rows. The empty state draws its own.
    let has_rows = state.tunnels.is_some_and(|panel| !panel.is_empty());
    if let Some(spot) = map.tunnel_add.as_ref().filter(|_| has_rows) {
        let look = crate::look::button_look(
            crate::modal::ButtonRole::Secondary,
            crate::look::interaction_of(&spot.hit, state, true),
            &crate::look::FormTokens::from(cfg),
        );
        plate(c, &spot.band, &look, cfg);
        let inset = crate::chrome::sidebar::plate_text_inset(cfg);
        let caption = m.ellipsize(
            &emuterra_session::tr!("empty-states.action.add-a-tunnel"),
            (spot.band.w - inset * 2.0).max(0.0),
        );
        c.labels.push(Label {
            x: spot.band.x + ((spot.band.w - m.width(&caption)) * 0.5).max(inset),
            y: text_y(&spot.band, m),
            text: caption,
            color: look.text,
            face: FaceId::UI,
            px,
        });
        if view_keyboard(state).is_some_and(|k| k.on_button(0)) {
            focus_ring_outside(c, &spot.band, cfg);
        }
    }
    for (index, row) in map.tunnel_rows.iter().enumerate() {
        // The row's plate, under the text — the tree's rows have one and the
        // panel's rows are the same kind of thing: a row that is hovered and
        // is not drawn as hovered is a row nobody can aim at.
        let hovered = state.hovered.as_ref() == Some(&row.text.hit);
        let pressed = state.pressed.as_ref() == Some(&row.text.hit);
        let look = if pressed {
            crate::look::surface_for(crate::look::Interaction::Pressed, cfg)
        } else if hovered {
            crate::look::surface_for(crate::look::Interaction::Hover, cfg)
        } else {
            crate::look::surface_for(crate::look::Interaction::Rest, cfg)
        };
        plate(c, &row.text.band, &look, cfg);
        // The **focus ring** on the row the keyboard is on: the ring says where
        // the keyboard's navigation is, and it is drawn only while the panel
        // has the keyboard.
        if view_keyboard(state).is_some_and(|k| k.on_row(index)) {
            // **Outside** the band: the row's own label starts at
            // `row.text.band.x` (`:336`), and `focus_ring` draws its stroke
            // **inside** the band — so the accent ran through the first pixels
            // of the tunnel's name. The design system's ring-with-a-gap is the
            // answer the form page, the Settings page and the Files page already
            // wear, and it clears the glyphs at every width `ui.focus_ring_px`
            // allows.
            focus_ring_outside(c, &row.text.band, cfg);
        }

        // The **text**: the model's own line — the tunnel's kind, its name,
        // its bind and port, its target and its state — so the window and the
        // model cannot disagree about what a row says.
        let text = crate::tunnel_panel::row_text(&row.view);
        c.labels.push(Label {
            x: row.text.band.x,
            y: text_y(&row.text.band, m),
            text: m.ellipsize(&text, row.text.band.w.max(0.0)),
            color: look.text,
            face: FaceId::UI,
            px,
        });

        // The **sparkline**: the metrics ring's buckets, drawn as they are.
        // No buckets, no traffic and no room draw **nothing** — there is no
        // shape to draw, and a flat line would be a claim about the traffic
        // that nobody has measured.
        for band in crate::tunnel_panel::sparkline(&row.traffic, row.sparkline.w, row.sparkline.h) {
            fill(
                c,
                &Band::at(
                    row.sparkline.x + band.x,
                    row.sparkline.y + band.y,
                    band.w,
                    band.h,
                ),
                cfg.accent,
            );
        }

        // The **action**, at the right edge of the row: a **button** — a
        // `Secondary` plate with a `divider` rim.
        //
        // The word is **centred** in the plate: a word drawn at the plate's
        // left edge leaves an empty plate beside it, and a person aiming at
        // the row's right-hand label aims at the plate's far edge — which is
        // where the sidebar's resize grip is. The word is the button, so the
        // word is in the middle of it.
        let Hit::TunnelAction(_, action) = row.action.hit else {
            continue;
        };
        paint_secondary_button_centred(
            c,
            cfg,
            m,
            &row.action.band,
            action.label(),
            &row.action.hit,
            state,
        );
    }
}

/// Draws the **macros panel**.
///
/// The rows come **from the map**, for the reason the tree's rows and the
/// tunnels panel's rows come from it: the row that is drawn and the row that
/// is clicked have to be the same row, and a painter that decided again is a
/// painter that can disagree with the click handler.
///
/// The panel is **two** things: the row of four **actions** at the top, and
/// the **rows** — the names of the macros — below them. The selected row is
/// drawn as selected, because *Play* and *Delete* work on it and a person
/// must be able to see which one that is.
pub(super) fn paint_macro_panel(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
) {
    let px = m.px;
    let view = state.macros;
    // The **four actions**, each a **button**: a `Secondary` plate with a
    // `divider` rim, and the label centred in it. They used to be plain
    // words — a word with no plate is a word, not a button.
    for (index, spot) in map.macro_actions.iter().enumerate() {
        let Hit::MacroAction(action) = spot.hit else {
            continue;
        };
        // **Play** is **disabled while a recording runs** (QA5C): a playback
        // typed into the pane the recorder is watching, and the panel's
        // disabled look is the one that says "not now" without a click that
        // does nothing.
        let enabled = view.is_none_or(|view| action.enabled(view));
        paint_secondary_button_enabled(
            c,
            cfg,
            m,
            &spot.band,
            &action.label(),
            &spot.hit,
            state,
            enabled,
        );
        // The **focus ring** on the button the keyboard is on — the same ring
        // the tree's row and the tab strip wear, from the same function, so
        // `ui.focus_ring` and `ui.focus_ring_px` move both.
        if view_keyboard(state).is_some_and(|k| k.on_button(index)) {
            focus_ring(c, &spot.band, cfg);
        }
    }
    // The **rows**: the names, and the plate of the selected one.
    for (index, spot) in map.macro_rows.iter().enumerate() {
        let selected = view.is_some_and(|view| view.selected == Some(index));
        let hovered = state.hovered.as_ref() == Some(&spot.hit);
        let pressed = state.pressed.as_ref() == Some(&spot.hit);
        let look = if pressed {
            crate::look::surface_for(crate::look::Interaction::Pressed, cfg)
        } else if hovered || selected {
            // The **selected** row wears the hovered role: the row a person
            // chose and the row the pointer is over are the same kind of
            // thing to look at, and a selection that cannot be seen is not a
            // selection.
            crate::look::surface_for(crate::look::Interaction::Hover, cfg)
        } else {
            crate::look::surface_for(crate::look::Interaction::Rest, cfg)
        };
        plate(c, &spot.band, &look, cfg);
        // The **focus ring** on the row the keyboard is on: the ring says where
        // the keyboard's navigation is, and it is drawn only while the panel
        // has the keyboard.
        if view_keyboard(state).is_some_and(|k| k.on_row(index)) {
            // **Outside** the band. The label is inset by `cfg.spacing_unit` —
            // four pixels — while `focus_ring` draws `cfg.focus_ring.width_px`
            // **inside** the band, and that width is a setting whose maximum is
            // 8: at the default 2 it looked fine, and at 8 the stroke ran four
            // pixels into the macro's name. A ring outside the band clears the
            // glyphs whatever the setting says, instead of relying on the
            // default.
            focus_ring_outside(c, &spot.band, cfg);
        }
        let Some(name) = view.and_then(|view| view.rows.get(index)) else {
            continue;
        };
        c.labels.push(Label {
            x: spot.band.x + cfg.spacing_unit,
            y: text_y(&spot.band, m),
            text: m.ellipsize(name, spot.band.w.max(0.0)),
            color: look.text,
            face: FaceId::UI,
            px,
        });
    }
}

/// Where the **keyboard** is in the panel the sidebar is showing.
///
/// The panel's own answer — the **macros** panel's view and the **tunnels**
/// panel's model each carry it — and `None` when the panel does not have the
/// keyboard. One function so the two panels cannot answer differently.
pub(super) fn view_keyboard(state: &ChromeState<'_>) -> Option<PanelKeyboard> {
    match state.side_tab {
        SideTab::Macros => state.macros.and_then(|view| view.keyboard),
        SideTab::Tools => state.tunnels.and_then(|panel| panel.keyboard()),
        _ => None,
    }
}

/// Draws the **SFTP pane**.
///
/// ## The three lines above the rows
///
/// The **path** (where the pane is), the **note** (what the pane has to say)
/// and then the rows. The note is a line of its own and not a suffix of the
/// path: the three sentences this pane owes the person — a listing that was
/// cut, a server that stopped answering, a link with its target — are
/// sentences a person has to be able to read.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly instead of reading a struct of globals; the signature is the state"
)]
pub(super) fn paint_sftp_pane(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    view: &SftpPaneView,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    let px = m.px;
    let place = sftp_pane_layout_for(l, cfg, m, SftpRows::of(view));
    let rows_w = (l.sidebar.w - cfg.scrollbar_width).max(0.0);

    // --- the compact toolbar ---------------------------------
    //
    // A `surface_2` strip, the same band colour the window's own toolbar is,
    // with five buttons drawn **from the map**: the map's bands are the
    // layout's, so a button drawn at one `x` is pressed there.
    if !place.toolbar.is_empty() {
        fill(c, &place.toolbar, cfg.surface_2);
        let edge = sftp_tool_icon_px(cfg);
        for spot in &map.sftp_tools {
            let Hit::SftpTool(tool) = spot.hit else {
                continue;
            };
            let tool_state = SFTP_TOOLS
                .iter()
                .position(|t| *t == tool)
                .and_then(|i| view.tools.get(i))
                .cloned()
                .unwrap_or_else(SftpToolState::on);
            let enabled = tool_state.enabled || tool == SftpTool::More;
            let look = if tool_state.pressed {
                // A toggle that is on wears the selected plate.
                crate::look::surface_for(crate::look::Interaction::Pressed, cfg)
            } else {
                crate::look::surface_for(
                    crate::look::interaction_of(&spot.hit, state, enabled),
                    cfg,
                )
            };
            plate(c, &spot.band, &look, cfg);
            // Icon only, centred in the slot; the word is the tooltip.
            let edge = edge.min(spot.band.w).min(spot.band.h);
            let ix = spot.band.x + (spot.band.w - edge) * 0.5;
            let top = spot.band.y + (spot.band.h - edge) * 0.5;
            if !icon_quad(c, icons, tool.icon(), ix, top, edge) {
                fallback_initial(c, cfg, m, ix, top, edge, &tool.label());
            }
            if !enabled {
                // A disabled button is the same picture, veiled.
                let mut veil = cfg.surface_2;
                veil[3] = 0.6;
                fill(c, &spot.band, veil);
            }
        }
        for sep in place.separators.iter().filter(|b| !b.is_empty()) {
            fill(c, sep, cfg.border);
        }
    }

    // --- the path: a field when it has the caret -------------
    //
    // The one line the person can type a folder into. Focused it is a sunken
    // field with the selection and the caret; not focused it is the muted
    // label it always was, `accent` when the browser has the keyboard — the
    // one mark that says a click gave the pane the keys.
    //
    // The field is drawn **always**: a box a person types into is a well, and a
    // path that looked like a label until it was clicked did not say it could be
    // edited. Same look as the quick-connect field above.
    let field = sftp_path_field(place.path, cfg);
    if field.is_empty() {
        return;
    }
    let editing = view.path_edit.is_some();
    let border = if editing || view.focused {
        cfg.accent
    } else {
        cfg.border
    };
    let border_px = if editing && cfg.focus_ring.enabled {
        cfg.focus_ring.width_px
    } else {
        QUICK_FIELD_BORDER_PX
    };
    c.rects.push(
        Rect::solid(field.x, field.y, field.w, field.h, cfg.sunken)
            .rounded(cfg.corner_radius)
            .bordered(border_px, border),
    );
    // The folder icon at the left and the drop-down arrow at the right: the
    // text lives between them.
    let folder = path_box_icon(field, cfg);
    if !icon_quad(
        c,
        icons,
        entry_icon_id(crate::file_pane::EntryKind::Directory, false),
        folder.x,
        folder.y,
        folder.w,
    ) {
        fallback_initial(c, cfg, m, folder.x, folder.y, folder.w, "/");
    }
    let arrow = path_box_arrow(field, cfg);
    let arrow_colour = if view.path_menu_open {
        cfg.accent
    } else if state.hovered.as_ref() == Some(&Hit::SftpPathArrow) {
        cfg.text_primary
    } else {
        cfg.text_muted
    };
    paint_chevron(
        c,
        cfg,
        arrow.x + arrow.w * 0.5,
        arrow.y + arrow.h * 0.5,
        arrow_colour,
    );
    let inner = path_box_text(field, cfg);
    // The **alias** in front of the folder — the host the folder is on.
    //
    // It is **decoration**: the field's own value is the folder, and the
    // alias stands in front of it. A narrow pane therefore keeps the alias
    // and cuts the folder, and the person always reads **which host** the
    // folder is on.
    let alias_text = view
        .alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .map(|alias| format!("{alias}:"))
        .unwrap_or_default();
    let alias_w = m.width(&alias_text);
    let room =
        crate::path_field::sftp_path_room_badged(inner, view.scp, view.sudo, m, cfg) - alias_w;
    let text_x = inner.x + alias_w;
    if !alias_text.is_empty() {
        c.labels.push(Label {
            x: inner.x,
            y: text_y(&inner, m),
            text: alias_text,
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }
    // The **window**: the one answer to "where is the text".
    //
    // The painter and the click handler read the same window, so the caret
    // cannot be drawn at one place and edited at another. A field that is not
    // being edited shows the folder with its **middle** elided — the head and
    // the tail of a path say where it is, and the cut is in the middle.
    let (value, caret, selection) = match &view.path_edit {
        Some(edit) => (edit.text.as_str(), edit.caret, edit.selection),
        None => (view.path.as_str(), view.path.chars().count(), None),
    };
    if view.path_edit.is_none() {
        // Not focused: the folder, cut at its **start** so the end (the
        // folder itself) stays readable.
        c.labels.push(Label {
            x: text_x,
            y: text_y(&inner, m),
            text: ellipsize_start(m, value, room.max(0.0)),
            color: cfg.text_primary,
            face: FaceId::UI,
            px,
        });
    } else {
        let window = crate::path_field::Window::of(value, caret, room.max(0.0), cfg.units(1.0), m);
        let chars: Vec<char> = value.chars().collect();
        let width_of = |from: usize, to: usize| -> f32 {
            let text: String = chars[from.min(chars.len())..to.min(chars.len())]
                .iter()
                .collect();
            m.width(&text)
        };
        // The value's own characters start after the ellipsis, when the window
        // is cut at its front.
        let origin = window.text_x(text_x, &|text| m.width(text));
        if let Some((a, b)) = selection {
            let x0 = origin + width_of(window.start, a.max(window.start));
            let x1 = origin + width_of(window.start, b.max(window.start));
            let mut colour = cfg.accent_muted;
            colour[3] = 0.45;
            fill(
                c,
                &Band::at(x0, inner.y, (x1 - x0).max(0.0), inner.h),
                colour,
            );
        }
        c.labels.push(Label {
            x: text_x,
            y: text_y(&inner, m),
            text: window.drawn,
            color: cfg.text_primary,
            face: FaceId::UI,
            px,
        });
        let caret_x = origin + width_of(window.start, caret.max(window.start));
        if caret_x < inner.x + inner.w {
            fill(c, &field_caret_band(inner, caret_x, m), cfg.text_primary);
        }
    }
    if !view.path_edit.is_some() {
        // The **SCP badge**: a small muted tag inside the
        // field's right end while the remote side is SCP.
        if view.scp || view.sudo {
            // The `sudo` badge is in the **warning** colour: a person browsing
            // as root has to see it. SCP and sudo exclude each other.
            let (badge, color) = if view.sudo {
                (emuterra_session::tr!("sftp-pane.sudo-badge"), cfg.warning)
            } else {
                (emuterra_session::tr!("sftp-pane.scp-badge"), cfg.text_muted)
            };
            let badge_w = m.width(&badge);
            let x = inner.x + (inner.w - badge_w).max(0.0);
            c.labels.push(Label {
                x,
                y: text_y(&inner, m),
                text: badge,
                color,
                face: FaceId::UI,
                px,
            });
        }
    }

    // The reason a typed path was refused, in the row that is always there.
    if let Some(reason) = &view.path_error {
        c.labels.push(Label {
            x: l.sidebar.x + cfg.spacing_unit,
            y: text_y(&place.path_error, m),
            text: m.ellipsize(reason, (rows_w - 2.0 * cfg.spacing_unit).max(0.0)),
            color: cfg.danger,
            face: FaceId::UI,
            px,
        });
    }

    // The note — it takes the **status line's** row while it has something to
    // say, so it has no row of its own and moves nothing.
    let note_shown = !view.note.is_empty() || view.load.is_slow();
    if note_shown && !place.note.is_empty() {
        fill(c, &place.note, cfg.surface_2);
    }
    if !view.note.is_empty() {
        c.labels.push(Label {
            x: l.sidebar.x + cfg.spacing_unit,
            y: text_y(&place.note, m),
            text: m.ellipsize(
                &view.note,
                if view.load.is_slow() {
                    (rows_w - cancel_band(m, cfg, place.note).w).max(0.0)
                } else {
                    rows_w
                },
            ),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }

    // The 2 px **load bar** in its reserved band, and the **Cancel** of a
    // listing that has been waited for too long.
    paint_load_bar(
        c,
        cfg,
        place.bar,
        view.load,
        crate::file_state::animation_ms(),
    );
    if view.load.is_slow() {
        let band = cancel_band(m, cfg, place.note);
        paint_state_button(
            c,
            m,
            cfg,
            state,
            band,
            Hit::StateButton(
                crate::file_state::StateSurface::Sidebar,
                crate::file_state::StateButton::Cancel,
            ),
            &emuterra_session::tr!("state-block.cancel"),
        );
    }
    // A **failed listing** takes the rows' place with a block of its own.
    if let Some(block) = &view.state {
        let laid = state_block_layout(m, cfg, place.state, block, view.details_open);
        paint_state_block(
            c,
            m,
            cfg,
            &laid,
            crate::file_state::StateSurface::Sidebar,
            view.details_open,
            state,
        );
    }

    // The **transfer panel** (the queue's live rows, between the list and the
    // status row) is drawn after the list, below.

    // **Skeleton rows** in the rows' place while a first listing is waited for.
    if view.skeleton && view.rows.is_empty() {
        paint_skeleton_rows(
            c,
            cfg,
            Band::at(
                l.sidebar.x,
                place.first_row.y,
                rows_w,
                place.rows as f32 * cfg.tree_row_pitch,
            ),
            cfg.tree_row_pitch,
            cfg.tree_row_height,
        );
    }

    // The **column header**: the headings, a sort arrow at the right of the
    // sorted one, and a hairline under the strip.
    let column_bands = sftp_column_bands(m, cfg, place.header, &view.columns);
    if !place.header.is_empty() {
        fill(c, &place.header, cfg.surface_2);
        for (column, band) in view.columns.iter().zip(&column_bands) {
            // A column left out of a narrow sidebar has no band.
            if band.w < 1.0 {
                continue;
            }
            let hovered = state.hovered.as_ref().is_some_and(|hit| {
                matches!(hit, Hit::SftpHeader(i) if view.columns.get(*i).map(|c| c.column) == Some(column.column))
            });
            if hovered {
                fill(c, band, cfg.surface_3);
            }
            let pad = cfg.units(1.0);
            let arrow_w = if column.sorted.is_some() {
                m.width("\u{25B2}") + pad
            } else {
                0.0
            };
            let right_aligned = column.column == crate::sidebar_columns::Column::Size;
            let label = m.ellipsize(&column.label, (band.w - 2.0 * pad - arrow_w).max(0.0));
            let label_w = m.width(&label);
            let x = if right_aligned {
                band.x + band.w - pad - arrow_w - label_w
            } else {
                band.x + pad
            };
            c.labels.push(Label {
                x,
                y: text_y(band, m),
                text: label,
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
            if let Some(descending) = column.sorted {
                c.labels.push(Label {
                    x: band.x + band.w - pad - arrow_w + pad,
                    y: text_y(band, m),
                    text: if descending { "\u{25BC}" } else { "\u{25B2}" }.to_string(),
                    color: cfg.text_primary,
                    face: FaceId::UI,
                    px,
                });
            }
            // The separator after the column (not after the last).
            let last_shown = view
                .columns
                .iter()
                .zip(&column_bands)
                .filter(|(_, b)| b.w >= 1.0)
                .map(|(c, _)| c.column)
                .next_back();
            if Some(column.column) != last_shown {
                fill(
                    c,
                    &Band::at(
                        band.x + band.w - 1.0,
                        band.y + 3.0,
                        1.0,
                        (band.h - 6.0).max(0.0),
                    ),
                    cfg.border,
                );
            }
        }
        fill(
            c,
            &Band::at(
                place.header.x,
                place.header.y + place.header.h - 1.0,
                place.header.w,
                1.0,
            ),
            cfg.border,
        );
    }

    // The rows, from the **map** — the same rows the click handler uses.
    for spot in &map.sftp_rows {
        let Hit::SftpRow(i) = spot.hit else {
            continue;
        };
        let Some(row) = view.rows.get(i) else {
            continue;
        };
        let y = spot.band.y;

        // The selected row's plate, in the same colours the tree's selected
        // row uses: a row that is selected and is not drawn as selected is a
        // selection nobody can see.
        //
        // The **pane's own** selection and not the tree's: the tree's
        // `selected_row` is an index into the tree's rows, and the pane's
        // rows are a different list — the same index would select a row that
        // has nothing to do with the one under the pointer.
        let hovered = state.hovered.as_ref() == Some(&spot.hit);
        // The same plate the Files page's rows wear: the selection, and
        // the dimmed selection when the browser does not have the keyboard.
        paint_file_selection(
            c,
            cfg,
            &Band::at(l.sidebar.x, y, rows_w, cfg.tree_row_height),
            row.selected,
            hovered,
            view.focused,
        );
        let bar_w = 0.0f32;
        // The entry's icon: folder, file or link — the same picture the page
        // draws for the same entry.
        let edge = cfg.small_icon_px.min(cfg.tree_row_height);
        let icon_x = l.sidebar.x + cfg.units(1.0);
        icon_quad(
            c,
            icons,
            entry_icon_id(row.kind, row.selected),
            icon_x,
            y + (cfg.tree_row_height - edge) * 0.5,
            edge,
        );
        let bar_w = bar_w + (icon_x - l.sidebar.x) + edge;

        // The name — and, for a **link**, the arrow and the target.
        let text = sftp_row_text(row);
        // The other columns have their own cells, right of the name's; the
        // name gets the room that is left.
        let name_w = column_bands
            .first()
            .map_or(rows_w, |band| band.w)
            .min(rows_w);
        let name_w = (name_w - bar_w - 8.0).max(0.0);
        c.labels.push(Label {
            x: l.sidebar.x + bar_w + 4.0,
            y: text_y(&spot.band, m),
            // A name is cut in the middle and keeps its extension; a link's
            // `name -> target` is one run and keeps the plain cut.
            text: if row.target.is_some() {
                m.ellipsize(&text, name_w)
            } else {
                ellipsize_name(m, &text, name_w)
            },
            // The **faded** ones are the hidden ones, and the colour is the
            // only thing that says so.
            color: dimmed(
                if row.faded {
                    cfg.text_muted
                } else {
                    cfg.text_primary
                },
                view.load,
                cfg,
            ),
            face: FaceId::UI,
            px,
        });
        for (column, band) in view.columns.iter().zip(&column_bands).skip(1) {
            use crate::sidebar_columns::Column;
            if band.w < 1.0 {
                continue;
            }
            let cell = match column.column {
                Column::Size => {
                    if row.kind.is_dir() || row.size == 0 {
                        String::new()
                    } else {
                        crate::sidebar_columns::human_size(row.size)
                    }
                }
                Column::Modified => crate::sidebar_columns::modified_text(row.modified),
                Column::Permissions => crate::sidebar_columns::permissions_text(row.permissions),
                Column::Owner => row.owner.clone().unwrap_or_default(),
                Column::Type => row.kind.as_str().to_string(),
                Column::Name => continue,
            };
            if cell.is_empty() {
                continue;
            }
            let pad = cfg.units(1.0);
            let cell = m.ellipsize(&cell, (band.w - 2.0 * pad).max(0.0));
            let cell_w = m.width(&cell);
            let x = if column.column == Column::Size {
                band.x + band.w - pad - cell_w
            } else {
                band.x + pad
            };
            c.labels.push(Label {
                x,
                y: text_y(&spot.band, m),
                text: cell,
                color: dimmed(cfg.text_muted, view.load, cfg),
                face: FaceId::UI,
                px,
            });
        }
    }

    // The **scrollbar**: the track is the strip the layout has reserved on the
    // sidebar's right edge all along — `rows_w` is the room the rows have, and
    // the room they do **not** have is the track's — and the thumb says how much
    // of the listing is on the screen and how far it is scrolled past.
    //
    // The Files **page**'s lists draw theirs with the same function
    // (`paint_list_thumb`), and the pane's layout reserved the strip long before
    // anything drew in it.
    let track = Band::at(
        l.sidebar.x + rows_w,
        place.first_row.y,
        cfg.scrollbar_width,
        (place.rows as f32 * cfg.tree_row_pitch - (cfg.tree_row_pitch - cfg.tree_row_height))
            .max(0.0),
    );
    // The thumb's second number is the count of rows **on the screen**, and that
    // is the layout's capacity — `place.rows`, the same number the hit map cuts
    // the listing to when it builds the row targets (`hits.rs`'s
    // `view.rows.iter().take(place.rows)`), and the same pair the Files page's two
    // panes pass (`layout.local_shown`, `layout.remote_shown`).
    //
    // The model and its geometry test said the thumb existed; the picture said
    // otherwise — and the picture is the proof. The gallery's
    // `phase6-scrollbar.png` (sixty served files, no bar) is what found it.
    paint_list_thumb(
        c,
        cfg,
        track,
        view.total,
        view.rows.len().min(place.rows),
        view.first,
    );

    // The transfer panel, over the room the layout reserved for it.
    super::sidebar_queue::paint_queue_panel(m, c, cfg, &place.panel, &view.queue, state, icons);

    // The **status line** under the rows.
    // (A note takes this row's place, and its plate was drawn with the note.)
    if !place.status.is_empty() && !view.status.is_empty() && !note_shown {
        fill(c, &place.status, cfg.surface_2);
        c.labels.push(Label {
            x: l.sidebar.x + cfg.spacing_unit,
            y: text_y(&place.status, m),
            text: m.ellipsize(&view.status, (rows_w - 2.0 * cfg.spacing_unit).max(0.0)),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }

    // The floating list (the path box's drop-down or the *More* menu), on a
    // layer of its own so its words are drawn over the rows' words.
    if let Some(float) = &view.float {
        let layout = sftp_float_layout(l, cfg, m, SftpRows::of(view), float);
        paint_float(c, cfg, m, &layout, float.list.selected, float.list.hover);
    }
}

/// A row's text colour while the rows on the screen are the **old** ones: faded
/// towards the sidebar's own fill, so the click is acknowledged and nothing
/// moves.
pub(crate) fn dimmed(
    color: [f32; 4],
    load: crate::file_state::LoadPhase,
    cfg: &ChromeConfig,
) -> [f32; 4] {
    if load.dims_rows() {
        crate::look::mix(color, cfg.surface_1, 0.55)
    } else {
        color
    }
}

/// One button drawn with the secondary look, its label centred.
pub(crate) fn paint_state_button(
    c: &mut Chrome,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    band: Band,
    hit: Hit,
    label: &str,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let look = crate::look::button_look(
        crate::modal::ButtonRole::Secondary,
        crate::look::interaction_of(&hit, state, true),
        &tokens,
    );
    plate(c, &band, &look, cfg);
    let inset = tokens.button_pad.min(band.w * 0.25);
    push_button_label(
        c,
        m,
        &Band::at(
            band.x + inset,
            band.y,
            (band.w - 2.0 * inset).max(0.0),
            band.h,
        ),
        label,
        look.text,
        FaceId::UI,
    );
}
