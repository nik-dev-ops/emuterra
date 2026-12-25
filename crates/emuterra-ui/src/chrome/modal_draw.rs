use super::*;

/// Draws a **link** row: the words in the accent, underlined.
///
/// ## Why a link looks like a link
///
/// Because a word that names a place and does not look like one is a sentence,
/// and a sentence a person reads as a control and cannot follow is the worst
/// of both. The **accent** colour and the **hairline** under the word are the
/// two marks every desktop uses for a link, and they are the marks this
/// program uses for its own links — the tab strip's accent underline is the
/// same colour, and the hairline is the same one-pixel rule the menu's
/// mnemonic underline uses.
///
/// ## The focus
///
/// The word is drawn in the **focused** face when the row has the keyboard, so
/// the person can see where `Enter` would take them.
pub(super) fn paint_modal_link(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    focused: bool,
) {
    let y = text_y(band, m).round();
    let colour = cfg.accent;
    // The focus is the **ring**, not a heavier face: the bold word is wider
    // than the measured one and ran out of its ring over the last character.
    let face = FaceId::UI;
    let _ = focused;
    c.labels.push(Label {
        x: band.x,
        y,
        text: m.ellipsize(label, band.w),
        color: colour,
        face,
        px: m.px,
    });
    // The **hairline** under the word: the same one-pixel rule the menu's
    // mnemonic underline keeps, at the text's own baseline.
    let width = m.width(&m.ellipsize(label, band.w));
    fill(
        c,
        &Band::at(
            band.x,
            y + m.ascent() + MNEMONIC_UNDERLINE_PX,
            width,
            MNEMONIC_UNDERLINE_PX,
        ),
        colour,
    );
}

/// The rectangles the **dim** covers: the whole window, less the panel's own
/// rectangle.
///
/// ## Why the window and not one band at a time
///
/// Because the dim is one thing over the whole window, and a dim that covered the
/// sidebar, the toolbar, the tab strip and the status strip **and nothing else**
/// would leave a seam wherever two bands meet. The window is the union of every
/// band, so one rectangle over it covers all of them — and the panel's own
/// rectangle is cut out of it, because the panel is the one thing in the window
/// that must stay at full brightness.
///
/// ## Why the cut is four rectangles and not a hole
///
/// Because the renderer draws rectangles and not polygons with holes: the shape
/// "a rectangle with a rectangle taken out of it" is four rectangles, and this
/// function is where that arithmetic lives so that the painter and the test
/// cannot disagree about what is dimmed.
///
/// ## The bands under the dim
///
/// The terminal band is dimmed too — it is where the panel sits, and the grid
/// behind the panel is exactly the thing that must not compete with it.
pub fn scrim_bands(l: &Layout, panel: &Band) -> Vec<Band> {
    let w = l.window;
    if w.is_empty() {
        return Vec::new();
    }
    // A panel that is not on the window at all dims the whole window.
    if panel.is_empty()
        || panel.x >= w.x + w.w
        || panel.x + panel.w <= w.x
        || panel.y >= w.y + w.h
        || panel.y + panel.h <= w.y
    {
        return vec![w];
    }
    let mut out = Vec::with_capacity(4);
    // Above the panel, and below it: the full width of the window.
    let top_h = (panel.y - w.y).max(0.0);
    if top_h > 0.0 {
        out.push(Band::at(w.x, w.y, w.w, top_h));
    }
    let below_y = (panel.y + panel.h).min(w.y + w.h);
    let below_h = (w.y + w.h - below_y).max(0.0);
    if below_h > 0.0 {
        out.push(Band::at(w.x, below_y, w.w, below_h));
    }
    // Beside it: the panel's own height.
    let left_w = (panel.x - w.x).max(0.0);
    if left_w > 0.0 {
        out.push(Band::at(w.x, panel.y, left_w, panel.h));
    }
    let right_x = (panel.x + panel.w).min(w.x + w.w);
    let right_w = (w.x + w.w - right_x).max(0.0);
    if right_w > 0.0 {
        out.push(Band::at(right_x, panel.y, right_w, panel.h));
    }
    out
}

// The dim's own arithmetic is **gone**, and this is where it was.
//
// It used to live in two functions here: `dim_under_the_scrim`, which mixed
// every label's and every icon's own colour with the veil's colour before the
// panel was painted, and `mix_under`, the one place that mixing happened.
//
// ## Why it is not needed any more
//
// Because the veil is a **rectangle in the panel's own layer**, and a layer is
// drawn after the layer below it: the veil is drawn over the window's words
// and over the grid's glyphs, and a translucent rectangle over a word dims
// that word by exactly the arithmetic `mix_under` used to do by hand.
//
// ## What the hand-mixing would have done **wrong**
//
// It dimmed the words of the window but not the words of the **grid** — the
// terminal's own output, which is drawn by the renderer and not by this
// painter — so a panel over the terminal showed the terminal's text through it
// at full brightness.
//
// The panel's **own** words are not dimmed, and that is unchanged: they are in
// the panel's layer too, and they are drawn after the veil.

/// Draws the panel over the grid, when one is open.
///
/// ## The dim, and what it covers
///
/// It covers the whole window: with only the terminal band's own
/// `sunken` fill dimmed, the sidebar, the toolbar, the tab strip and the status strip
/// would stay at full brightness behind a panel and the panel would not be visibly modal over
/// them.
///
/// So the dim is now the `scrim` role, laid over **every** band — and over
/// **every** band but the panel's own rectangle, which is why [`scrim_bands`] is a
/// function and not a rectangle.
///
/// ## The veil is **translucent**, and that was measured
///
/// It does — `crates/emuterra-termgpu/tests/ chrome_alpha.rs` draws a half-alpha white
/// rectangle over a known backdrop through the real `Renderer` and reads `135` back,
/// which is `0.5 × 1.0 + 0.5 × 0.06` in 8 bits. So the dim is a veil and the window
/// behind a panel stays readable underneath.
///
/// ## The dim reaches the **glyphs** now, and that is the change
///
/// The veil is a rectangle, and a rectangle in the **panel's own layer** is
/// drawn over the grid's glyphs and over the window's labels — the layers are
/// drawn one after the other, completely. So the veil darkens every surface,
/// every plate, every word of the window **and** the terminal's own output
/// under it.
///
/// Before the layers, the veil was in the base layer, where it was drawn
/// **before** every word, and the words had to be dimmed by hand
/// (`dim_under_the_scrim`, now gone) — which dimmed the window's words and
/// not the terminal's, so the panel showed the terminal's text through it.
///
/// ## Four things, in this order
///
/// 1. the dim over every band but the panel's own rectangle,
/// 2. the panel — `surface_1`, rounded, with the ordinary `border`, the same plate the
///    context menu and the search bar are (`plate`, so one shape for the whole window),
/// 3. the **title bar**: its icon, its text in `UiStrong` at the title level, and the
///    **close** control on the right,
/// 4. the rows from `scroll`, then the position line when there is more below.
pub(super) fn paint_modal(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    modal: &ModalPanel<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let m = &modal_measurer(m, cfg);
    let geo = modal_geometry_with_help(
        l,
        cfg,
        m,
        modal.title,
        modal.rows,
        modal.scroll,
        modal.origin,
        modal.help_visible,
    );
    if geo.band.is_empty() || l.terminal.is_empty() {
        return;
    }
    // The dim over every band but the panel's own rectangle. The panel is drawn
    // **after** it, so the panel is the one thing in the window that is at full
    // brightness — which is what makes it read as the thing being answered.
    //
    // The **fade** is applied to the whole layer after the panel is drawn (see
    // `fade_layer`), so the dim comes up with the panel and a panel that is
    // opening does not darken the window before it exists.
    let windowed = geo.frame.client().is_some();
    if !windowed {
        for band in scrim_bands(l, &geo.band) {
            fill(c, &band, cfg.scrim);
        }
    }
    // A panel about **danger** (the warning icon: a changed host key, or the
    // power icon of the *Quit* confirm) has the danger role's border, so it
    // cannot be mistaken for an ordinary question.
    let tokens = crate::look::FormTokens::from(cfg);
    let border = if crate::icons::is_danger_icon(modal.icon) {
        cfg.danger
    } else {
        tokens.divider
    };
    // The panel's frame is **one** hairline in the token's `divider` colour: the
    // window's `border_px` is the **grid's** step — four pixels at the shipped
    // settings — and a four-pixel frame around a panel is a picture frame.
    if windowed {
        // The window is the panel: a flat fill, no frame line and no corners.
        fill(c, &geo.band, cfg.surface_1);
    } else {
        plate_with_radius_and_width(
            c,
            &geo.band,
            &crate::look::Look {
                fill: Some(cfg.surface_1),
                border: Some(border),
                text: cfg.text_primary,
                edge: crate::look::Edge::None,
            },
            cfg,
            cfg.corner_radius,
            tokens.hairline,
        );
    }
    let pad = modal_pad(cfg);
    // Measuring, ellipsizing and drawing all use the same measurer at the same size, or
    // the title would be cut at a width it was never measured with.
    let title_m = m.with_px(crate::design::tokens(cfg).type_size.dialog_title);
    let title_band = modal_title_band(&geo, cfg, m);
    let close = modal_close_band(&geo, cfg, m);
    let help = modal_help_band(&geo, cfg, m);
    let icon_edge = cfg.small_icon_px.min(title_band.h);
    let has_icon = !modal.icon.0.is_empty();
    let title_x = if has_icon {
        title_band.x + icon_edge + pad
    } else {
        // A panel without its own icon shows none, and its title starts at the
        // content edge.
        title_band.x
    };
    let title_y = text_y(&title_band, &title_m);
    if has_icon {
        icon_quad(
            c,
            icons,
            modal.icon,
            title_band.x,
            title_band.y + (title_band.h - icon_edge) * 0.5,
            icon_edge,
        );
    }
    // The **close control** is the ordinary interaction look, so a pointer over it
    // says it is a button — and the hover/pressed table is the same one every other
    // control in the window reads.
    if !close.is_empty() {
        plate(
            c,
            &close,
            &crate::look::surface_for(
                crate::look::interaction_of(&Hit::ModalClose, state, true),
                cfg,
            ),
            cfg,
        );
        if modal.close_focused {
            focus_ring(c, &close, cfg);
        }
        let edge = cfg.small_icon_px.min(close.w).min(close.h);
        icon_quad(
            c,
            icons,
            crate::icons::IconId("close"),
            close.x + (close.w - edge) * 0.5,
            close.y + (close.h - edge) * 0.5,
            edge,
        );
    }
    if !help.is_empty() {
        plate(
            c,
            &help,
            &crate::look::surface_for(
                crate::look::interaction_of(&Hit::ModalHelpToggle, state, true),
                cfg,
            ),
            cfg,
        );
        c.labels.push(Label {
            x: help.x + ((help.w - m.width("?")) * 0.5).max(0.0),
            y: text_y(&help, m),
            text: "?".to_string(),
            color: cfg.text_primary,
            face: FaceId::UI_STRONG,
            px: m.px,
        });
    }
    // The title is cut to the **room beside the close control**, not to the panel's
    // edge: a name that runs under the button is a name with a button through it.
    let (title_text, title_px) = modal_title_fit_with_icon(&geo, cfg, m, modal.title, has_icon);
    let title_m = title_m.with_px(title_px);
    c.labels.push(Label {
        x: title_x,
        y: title_y,
        text: title_text,
        color: cfg.text_primary,
        face: face_for(Level::Title),
        px: title_m.px,
    });
    // The **title rule**: a **one** pixel line in the token's `divider` colour
    // under the title bar, so the panel's name stands on a rule and the body
    // below it does not float.
    //
    // The height is the token's **`hairline`** and not the window's `border_px`:
    // `border_px` is the **grid's** step — four pixels at the shipped settings —
    // and a four-pixel rule under a title is a shelf, not a rule.
    let rule_tokens = crate::look::FormTokens::from(cfg);
    let rule_h = rule_tokens.hairline;
    fill(
        c,
        &Band::at(
            geo.band.x + pad,
            title_band.y + title_band.h,
            (geo.band.w - pad * 2.0).max(0.0),
            rule_h,
        ),
        rule_tokens.divider,
    );

    // --- the session property sheet's strip and the one box ------
    //
    // A [`ModalRow::Tabs`] row in the rows names the sheet, and three things
    // the sheet owns are drawn **before** the rows run: the tabs by the
    // **page's own** strip painter (the same shapes, the
    // same crown and the same foot the Settings page's strip has), and the
    // one etched group box the shown tab's fields sit in, with its legend on
    // the frame's top edge. The foot is the page's too, and it is painted
    // where the rows are drawn (the row the foot's buttons are).
    //
    // The strip is the painter's **facts** (`sheet_facts`): the rows carry the
    // titles, the legend and the counts, and nothing about them is derived
    // here — a strip drawn from a second derivation is a strip the model and
    // the painter can disagree about.
    let sheet = sheet_facts(modal.rows).map(|facts| {
        let layout = sheet_layout(
            l,
            cfg,
            m,
            modal.title,
            modal.rows,
            modal.scroll,
            modal.origin,
            &facts.titles,
            &facts.legends,
            &facts.counts,
        );
        paint_sheet_strip(
            c,
            m,
            cfg,
            &layout.tabs,
            &facts.titles,
            &facts.counts,
            modal.focus == Some(facts.tabs_row),
            state,
            icons,
        );
        paint_sheet_group(c, m, cfg, &layout.group, &facts.legends[facts.selected]);
        layout
    });

    let from = modal
        .scroll
        .min(pin_index(modal.rows).unwrap_or(modal.rows.len()));
    // The **button ordinal**, counted over the whole panel rather than over the visible
    // page, because it is the panel's numbering (`Modal::button_at`) and the hit map
    // walks the same rows. Counting from the page instead would give a scrolled panel's
    // first row the ordinal 0 twice over and send a click to the wrong button.
    let cell_columns = choice_column_widths(modal.rows, m);
    let label_columns = input_label_columns(modal.rows, m, modal_wrap_width(l, cfg), cfg);
    // A panel with **groups** is a **form**: it has the **one** label column
    // and the **one** field width of the form page, so a form is the same
    // picture whether it is a page in the band or a **floating panel** over
    // it.
    //
    // The columns are measured over the panel's **inner** width — the room the
    // rows have — and the fields clamp themselves to it.
    let form_columns = if modal
        .rows
        .iter()
        .any(|row| matches!(row, crate::modal::ModalRow::Group(_)))
    {
        let inner_w = (geo.band.w - 2.0 * modal_pad(cfg) - geo.rail_w).max(0.0);
        Some(crate::form_page::form_columns(
            inner_w,
            crate::form_page::form_label_column(modal.rows, m, cfg),
            cfg,
        ))
    } else {
        None
    };
    let table_row = modal
        .rows
        .iter()
        .position(|r| matches!(r, crate::modal::ModalRow::ColumnHeader(_)));
    let mut ordinal = 0usize;
    for (i, row) in modal.rows.iter().take(from).enumerate() {
        let _ = i;
        if let crate::modal::ModalRow::Buttons { buttons, .. } = row {
            ordinal += buttons.len();
        }
    }
    // The **pinned footer's** rows are drawn after the visible body rows, at the
    // panel's bottom; the ordinal of a button there is the panel's own flat
    // numbering (every button row before it, visible or not).
    let pinned_from = geo.pinned.map(|(first, _)| first);
    // The **foot** — the panel's last row of buttons — is always on the page:
    // it is not part of the scrolling body, and a panel whose foot scrolled
    // away is a panel whose buttons are gone.
    let foot = foot_index(modal.rows);
    let drawn: Vec<usize> = geo
        .nav_row
        .filter(|nav| *nav < from)
        .into_iter()
        .chain(from..from + geo.visible)
        .chain(
            pinned_from
                .into_iter()
                .flat_map(|first| first..modal.rows.len()),
        )
        .chain(foot)
        .collect();
    for &at in &drawn {
        let row = &modal.rows[at];
        if !modal.help_visible
            && matches!(
                row,
                crate::modal::ModalRow::Help(_) | crate::modal::ModalRow::Disclosure { .. }
            )
        {
            continue;
        }
        if pinned_from == Some(at) {
            ordinal = modal.rows[..at]
                .iter()
                .map(|r| match r {
                    crate::modal::ModalRow::Buttons { buttons, .. } => buttons.len(),
                    _ => 0,
                })
                .sum();
        }
        // The foot is drawn **below** the page, so its index is not the page's
        // own — and the arithmetic that turns a row's position into the page's
        // would underflow on it.
        let i = at.saturating_sub(from);
        let Some(band) = modal_row_band(&geo, cfg, m, at) else {
            // Empty rows have no band, but later rows still do. In particular,
            // an empty status row must not prevent a disclosure or the pinned
            // button foot from being painted.
            continue;
        };
        // The **foot's buttons** stand in the **lower** part of the foot's band:
        // the note's line — when it has one — stands above them.
        let band = if geo.foot == Some(at) {
            modal_foot_buttons_band(&geo, cfg).unwrap_or(band)
        } else {
            band
        };
        let focused = modal.focus == Some(from + i);
        // The sheet's **strip** row: the tabs are already painted — the
        // shapes, the labels and the foot the page's painters drew — and the
        // row's own text projection is not a second picture over them.
        if matches!(row, crate::modal::ModalRow::Tabs { .. }) {
            continue;
        }
        // The sheet's **foot**: the page's own foot painter — right-aligned
        // `OK · Cancel · Apply` at [`sheet_layout`]'s bands — and **not** the generic row button idiom the sheet's
        // other button rows keep. The last row of a sheet's rows is the
        // foot. The ordinal advances the very same way: the foot's buttons
        // are the panel's flat numbering, and the hit map pushes theirs at
        // these bands.
        let is_foot = sheet.is_some() && from + i == modal.rows.len() - 1;
        if let (true, Some(layout)) = (is_foot, sheet.as_ref()) {
            if let crate::modal::ModalRow::Buttons { buttons, selected } = row {
                paint_sheet_foot(
                    c,
                    cfg,
                    m,
                    &layout.foot,
                    &layout.foot_buttons,
                    *selected,
                    focused,
                    ordinal,
                    state,
                );
                ordinal += buttons.len();
                continue;
            }
        }
        // The row's own drawing — **one** function for a sheet's row and a
        // page's row: the content does not change when the container does.
        paint_panel_row(
            c,
            cfg,
            m,
            &band,
            row,
            focused,
            state,
            ordinal,
            // Prose breaks at the panel's **own** inner width — the width the
            // geometry counted its lines with. The window's width was wider than
            // the panel's 640 px cap, so a long sentence was not broken and was
            // then cut with an ellipsis.
            geo.row_inner_w(cfg, at),
            &cell_columns,
            // The foot is drawn **below** the page, so its own index is the
            // one to read — and the page's rows are the ones before it.
            if matches!(row, crate::modal::ModalRow::Help(_))
                && at > 0
                && help_follows_unlabelled(modal.rows, at)
            {
                // Under a field with no label (the note) the help starts at the field's
                // own left edge.
                0.0
            } else if matches!(row, crate::modal::ModalRow::Help(_)) && at > 0 {
                // A help line stands at the value column of its panel.
                label_columns.iter().copied().fold(0.0f32, f32::max)
            } else if matches!(row, crate::modal::ModalRow::Buttons { .. }) {
                // An inline action row stands at the value column too: the panel's own label column.
                label_columns.iter().copied().fold(0.0f32, f32::max)
            } else {
                label_columns.get(at).copied().unwrap_or(0.0)
            },
            // The **foot**: the panel's **last** row, when it is a row of
            // buttons. Only that row gets a rule above it — a buttons row
            // in the middle of a panel is a row and not a foot.
            at + 1 == modal.rows.len(),
            // A **form** panel (one with groups) has the form page's **own**
            // columns — the one label column and the one field width — and a
            // **sheet** keeps the panel's own arithmetic: the field's width
            // from the value's kind.
            if (at == 0 || help_follows_unlabelled(modal.rows, at))
                && matches!(row, crate::modal::ModalRow::Help(_))
            {
                None
            } else {
                form_columns.as_ref()
            },
            // A **sheet** has its **own** one field width: every field of
            // the sheet is as wide as the widest of them.
            sheet.as_ref().map(|layout| layout.field_w),
            true,
            table_row.is_some_and(|t| at > t) && matches!(row, crate::modal::ModalRow::Help(_)),
        );
        if let crate::modal::ModalRow::Buttons { buttons, .. } = row {
            ordinal += buttons.len();
        }
    }
    // The **foot's rule**: a **one** pixel `divider` line on the foot's top
    // edge, so the buttons stand on a rule and not in the body's last row.
    if let Some(rule) = &geo.foot_rule {
        fill(c, rule, tokens.divider);
    }
    // The **note** — the `rows 12–27 of 34` line.
    //
    // It stands in the **foot**: on the foot's **left**, on the foot's **first
    // line**, in the `help` colour — and when the buttons need that room it
    // stands on a line of its own **above** them. The geometry decided all of
    // that, so the note and the panel cannot disagree about where it goes.
    //
    // It is **never** drawn over a field, a row or the foot's rule: the band it
    // is given is the foot's own, and the foot's own is below the rule.
    if let (Some(note), Some(band)) = (&geo.foot_note, geo.foot_note_band) {
        let tokens = crate::look::FormTokens::from(cfg);
        // The note is **left-aligned** on the foot's own edge, and it is
        // **vertically centred** on the line it stands on.
        let room = (band.w - tokens.button_pad).max(0.0);
        c.labels.push(Label {
            x: band.x,
            y: text_y(&band, m),
            text: m.ellipsize(note, room),
            color: tokens.help,
            face: FaceId::UI,
            px: m.px,
        });
    }
    // The **open list** of a select row — the window's **one** list, the same one the
    // Settings page's choices open. It is drawn **last**, over the panel, because it
    // is a thing that is **over** the panel: a list drawn under the rows would be a
    // list the rows hide.
    //
    // It is a **layer of its own**: the renderer draws a layer's rectangles and
    // **then** its labels, so a list left in the panel's layer would have the panel's
    // own field values and file path — labels pushed while the rows were drawn —
    // painted **over** the list's plate. A list that lets the words behind it through
    // is a list nobody can read, as a Serbian capture of the syntax
    // editor's *Section* row showed exactly that: *Opšte · Pravila · Boje* with
    // `custom-1` and the file path bleeding between the options.
    if let Some(popup) = modal.select_popup {
        c.push_layer();
        if let Some(layout) = sheet_select_popup(
            m,
            cfg,
            l,
            modal.title,
            modal.rows,
            modal.scroll,
            modal.origin,
            popup,
        ) {
            paint_dropdown(c, cfg, m, &layout, popup.list.selected, popup.list.hover);
        }
    }
}

/// The disclosure mark: a vector chevron (never a font glyph), centred on
/// `(cx, cy)`.
///
/// Each stroke is drawn with **enough dots to overlap** — one per pixel of its
/// length, two pixels thick at the shipped scale — so it is one continuous line
/// at every size. With five one-pixel dots per stroke it fell apart into
/// separate specks (the "broken glyph" before *What happens, step by step*).
pub(super) fn paint_disclosure_chevron(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    cx: f32,
    cy: f32,
    expanded: bool,
    colour: [f32; 4],
) {
    let w = crate::chrome::twisty_side(cfg);
    let h = w;
    let stroke = (cfg.scale * 1.5).max(2.0).round();
    let points = if expanded {
        [
            (cx - w * 0.5, cy - h * 0.5),
            (cx, cy + h * 0.5),
            (cx + w * 0.5, cy - h * 0.5),
        ]
    } else {
        [
            (cx - w * 0.5, cy - h * 0.5),
            (cx + w * 0.5, cy),
            (cx - w * 0.5, cy + h * 0.5),
        ]
    };
    for pair in points.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let length = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        // A dot per pixel of length: the dots overlap, so the line is whole.
        let steps = (length.ceil() as usize).max(5);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            c.rects.push(Rect::solid(
                x0 + (x1 - x0) * t,
                y0 + (y1 - y0) * t,
                stroke,
                stroke,
                colour,
            ));
        }
    }
}

/// Draws **one row** of a panel — the same drawing for a sheet and a page.
///
/// ## Why one function
///
/// Because a migration is a change of **container**, never of **behaviour**: the row's own picture does not change when the row
/// moves from a floating sheet to a page, and two painters for one row are
/// two pictures that can drift apart without anybody noticing.
///
/// ## The arguments
///
/// `ordinal` is the **button numbering** the row's buttons carry — the form's
/// flat numbering over the whole form, which is the numbering the hit map
/// walks. A scrolled form's first visible button is not button zero.
///
/// `wrap_width` is the width a **prose** row breaks at: the panel's inner
/// width for a sheet, the page's rows' inner width for a page. The row is as
/// tall as the text it holds, and the height was counted with the same
/// number.
#[allow(
    clippy::too_many_arguments,
    reason = "a row's own drawing is one call with the row's own facts (the canvas, the theme, the measurer, the band, the row, the focus, the state, the button ordinal and the wrap width); a request struct would only rename them"
)]
pub(super) fn paint_panel_row(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    row: &crate::modal::ModalRow,
    focused: bool,
    state: &ChromeState<'_>,
    ordinal: usize,
    wrap_width: f32,
    cell_columns: &[f32],
    label_column: f32,
    is_foot: bool,
    columns: Option<&crate::form_page::FormColumns>,
    field_w: Option<f32>,
    popup: bool,
    spans_table: bool,
) {
    let cell_fixed = table_fixed_columns();
    if let crate::modal::ModalRow::Tags {
        label, tags, input, ..
    } = row
    {
        // The chips and the input start at the form's value column.
        let label_column = tags_label_column(columns, label_column);
        let start_x = band.x + label_column + MODAL_VALUE_GAP;
        let chips = tag_chip_bands(m, band, tags, label_column);
        c.labels.push(Label {
            x: band.x,
            y: text_y(band, m),
            text: label.clone(),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
        for (index, (tag, (chip, remove))) in tags.iter().zip(chips.iter()).enumerate() {
            fill(c, chip, cfg.surface_3);
            c.labels.push(Label {
                x: chip.x + crate::design::fixed::TAG_CHIP_GAP,
                y: text_y(chip, m),
                text: tag.clone(),
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
            c.labels.push(Label {
                x: remove.x + crate::design::fixed::TAG_REMOVE_INSET,
                y: text_y(remove, m),
                text: "×".to_string(),
                color: if matches!(state.hovered, Some(crate::chrome::Hit::ModalTagRemove(_, i)) if i == index) {
                    cfg.text_primary
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px: m.px,
            });
        }
        let x = chips.last().map_or(start_x, |(_, remove)| {
            remove.x + remove.w + crate::design::fixed::TAG_REMOVE_GAP
        });
        let value = input.display();
        let text = if value.is_empty() && !focused {
            emuterra_session::tr!("session-sheet.add-tag")
        } else {
            value
        };
        c.labels.push(Label {
            x: if focused && !input.display().is_empty() {
                x + m.width(&input.display())
            } else {
                x
            },
            y: text_y(band, m),
            text,
            color: if focused {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: FaceId::UI,
            px: m.px,
        });
        if focused {
            fill(
                c,
                &Band::at(
                    if input.display().is_empty() {
                        x
                    } else {
                        x + m.width(&input.display())
                    },
                    band.y + crate::design::fixed::TAG_CARET_V_INSET,
                    cfg.border_px.max(1.0),
                    (band.h - crate::design::fixed::TAG_CARET_SHRINK).max(1.0),
                ),
                cfg.accent,
            );
        }
        return;
    }
    // An **input** row is drawn as two labels and, when it has the keyboard, a plate
    // and a caret. A form drawn as flat text is a read-only panel with a text box
    // implied by the colour of one word in it: nothing on the screen says
    // which row `Enter` will write.
    if let crate::modal::ModalRow::Input {
        key, label, field, ..
    } = row
    {
        // The field's width is the value's **kind**, and the kind is the schema's
        // `Spec` for this row's **key** — the same `Spec` the settings dialog built
        // the row from. A hand-built dialog's key is not in the schema, and
        // `kind_for_key` answers `Text` for it.
        //
        // The **unit** is the popup's own: the catalogue's
        // unit row for this key, translated, which the painter sets **after** a
        // number field. A key with no unit gets no text.
        let unit = crate::control_width::dialog_unit_label(key);
        if field.is_multiline() {
            paint_modal_multiline(
                c,
                cfg,
                m,
                band,
                label,
                field,
                (focused, popup),
                (label_column, columns, field_w),
            );
            return;
        }
        paint_modal_input(
            c,
            cfg,
            m,
            band,
            InputRow {
                label,
                value: &field.display(),
                selection: field.display_selection(),
                caret: Some(field.caret()),
                kind: if popup {
                    super::modal::popup_field_kind(key)
                } else {
                    crate::control_width::kind_for_key(key)
                },
                focused,
                label_column,
                columns,
                field_w,
                unit: unit.as_deref(),
                placeholder: field.placeholder(),
            },
            popup,
        );
        return;
    }
    // A **secret** row: the hidden text, or the value while the reveal is
    // on.
    //
    // **The painter is the only place the value appears.** Every other
    // projection of the panel — the tests, the status line, a copy — says
    // the hidden text, so a password that is on the screen is on the
    // screen and in no file.
    if let crate::modal::ModalRow::Secret {
        label,
        hidden,
        revealed,
        ..
    } = row
    {
        let text = match revealed {
            Some(secret) => secret.expose(),
            None => hidden.as_str(),
        };
        // A secret is typed text whatever its key: it is never a number's eight
        // characters and never a path's whole column.
        paint_modal_input(
            c,
            cfg,
            m,
            band,
            InputRow {
                label,
                value: text,
                selection: None,
                // A secret's own caret is not the panel's: the row's value is the
                // mask, and the mask is short. The painter puts the bar at the
                // end of what it draws, which is what a revealed secret needs.
                caret: None,
                kind: crate::control_width::ControlKind::Text,
                focused,
                label_column,
                columns,
                field_w,
                unit: None,
                placeholder: None,
            },
            popup,
        );
        return;
    }
    // A **group** row: the group's **title** and the **one** pixel `divider`
    // rule under it — and **no** frame.
    //
    // The **same** look the form page's groups wear ([`paint_form_page_groups`]
    // and [`group_look`]), so a form is the same picture whether it is a page
    // in the band or a **floating panel** over it.
    if let crate::modal::ModalRow::Group(legend) | crate::modal::ModalRow::Heading(legend) = row {
        let look = group_look(cfg, m, band);
        paint_group_look(c, cfg, m, &look, legend);
        return;
    }
    // A **link**: the words in the accent, underlined, and the row is
    // **focusable** — so the keyboard reaches it and `Enter` follows it.
    if let crate::modal::ModalRow::Link { label, .. } = row {
        paint_modal_link(c, cfg, m, band, label, focused);
        if focused {
            // The design system's ring, around the words: a focused link used to be told
            // from a plain one only by a heavier face.
            let w = m.width(&m.ellipsize(label, band.w));
            let pad = 2.0;
            focus_ring(
                c,
                &Band::at(band.x - pad, band.y, w + pad * 2.0, band.h),
                cfg,
            );
        }
        return;
    }
    if let crate::modal::ModalRow::ColumnHeader(label) = row {
        paint_column_header(c, cfg, m, band, label, cell_columns, &cell_fixed);
        // A vertical line at each column separator: the place to take hold of
        // to widen or narrow a column (the pointer becomes a left/right arrow
        // there).
        if cell_columns.len() > 1 {
            let x0 = choice_cells_x(band, cfg);
            let room = (band.x + band.w - x0).max(0.0);
            let cells = choice_cell_layout_explicit(cell_columns, &cell_fixed, room);
            let tokens = crate::look::FormTokens::from(cfg);
            let header_cells: Vec<&str> = label.split(crate::modal::CELL_SEPARATOR).collect();
            for (i, (dx, w)) in cells.iter().take(cell_columns.len() - 1).enumerate() {
                // B6: an empty column (the import checklist's Imported) draws no
                // separator of its own; there is one line per boundary.
                if header_cells.get(i).is_none_or(|h| h.trim().is_empty()) {
                    continue;
                }
                let x = x0 + dx + w + TABLE_CELL_GAP * 0.5;
                let h = band.h * 0.7;
                c.rects.push(Rect::solid(
                    x,
                    band.y + (band.h - h) * 0.5,
                    tokens.hairline.max(1.0),
                    h,
                    tokens.divider,
                ));
            }
        }
        return;
    }
    if let crate::modal::ModalRow::GroupAction {
        heading,
        label,
        plain,
        ..
    } = row
    {
        let heading_band = Band::at(band.x, band.y, (band.w * 0.5).max(0.0), band.h);
        c.labels.push(Label {
            x: heading_band.x,
            y: text_y(&heading_band, m),
            text: m.ellipsize(heading, heading_band.w),
            color: cfg.text_primary,
            face: if *plain {
                FaceId::UI
            } else {
                FaceId::UI_STRONG
            },
            px: m.px,
        });
        let label_width = m.width(label).min(band.w);
        let link_band = Band::at(band.x + band.w - label_width, band.y, label_width, band.h);
        paint_modal_link(c, cfg, m, &link_band, label, focused);
        if focused {
            // **The same ring the plain link gets**. This row is a focusable
            // control — `Tab` stops on it and `Enter` answers it — and the ring was
            // drawn only around the words of a `ModalRow::Link`, so a group
            // action's focused row had the keyboard on it and nothing on the screen
            // to say so. `tests/modal_focus_walk.rs`'s rule is that every stop of a
            // panel draws a ring; this row was the stop that did not.
            let pad = 2.0;
            focus_ring(
                c,
                &Band::at(
                    link_band.x - pad,
                    link_band.y,
                    label_width + pad * 2.0,
                    link_band.h,
                ),
                cfg,
            );
        }
        return;
    }
    if let crate::modal::ModalRow::Choice {
        label, selected, ..
    }
    | crate::modal::ModalRow::ChoiceColumn {
        label, selected, ..
    } = row
    {
        // A plain check box in a form stands in the **field column**.
        let inset = if super::modal::is_plain_choice(row) && label_column > 0.0 {
            columns.map_or(label_column, |columns| columns.control_x())
        } else {
            0.0
        };
        // The word of a grid line (a class of permissions) stands in the label
        // column, left of the line's first box.
        if let crate::modal::ModalRow::ChoiceColumn { lead, .. } = row {
            if !lead.is_empty() {
                c.labels.push(Label {
                    x: band.x - label_column,
                    y: text_y(band, m),
                    text: m.ellipsize(lead, (label_column - MODAL_VALUE_GAP).max(0.0)),
                    color: crate::look::FormTokens::from(cfg).label,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }
        let shifted = Band::at(band.x + inset, band.y, (band.w - inset).max(0.0), band.h);
        paint_modal_choice(
            c,
            cfg,
            m,
            &shifted,
            label,
            *selected,
            focused,
            cell_columns,
            &cell_fixed,
        );
        return;
    }
    // A **select** row: the label, the value and the two arrows that step
    // it.
    if let crate::modal::ModalRow::Select {
        label,
        options,
        selected,
        ..
    } = row
    {
        let text = options
            .get(*selected)
            .map(crate::modal::SelectOption::display)
            .unwrap_or_default();
        // The group is the **longest** option's width plus its arrows, so the
        // painter and the hit map measure the same list rather than the same
        // choice.
        let widest_w = options
            .iter()
            .map(|o| m.width(o.display()))
            .fold(0.0f32, f32::max);
        paint_modal_select(
            c,
            cfg,
            m,
            band,
            SelectRow {
                label,
                text,
                widest_w,
                focused,
                label_column,
                columns,
                popup,
            },
        );
        return;
    }
    // A **labelled** row: the label in the form's **label column** and the value
    // in the **control column**, wrapped to that column's width.
    //
    // Two columns are the fix, and the value wraps in its own column.
    if let crate::modal::ModalRow::Labelled { label, value } = row {
        paint_modal_labelled(
            c,
            cfg,
            m,
            band,
            LabelledRow {
                label,
                value,
                label_column,
                columns,
            },
        );
        return;
    }
    // A **list** row: one item per line, of which one is chosen. The row is
    // **taller than one line** and the geometry knows it.
    if let crate::modal::ModalRow::List {
        items,
        selected,
        scroll,
        visible,
        empty,
        ..
    } = row
    {
        paint_modal_list(
            c,
            cfg,
            m,
            band,
            ModalListRow {
                items,
                selected: *selected,
                scroll: *scroll,
                visible: *visible,
                empty,
                focused_row: focused,
            },
        );
        return;
    }
    // The rows: info bar, expander, nav list and step indicator.
    match row {
        crate::modal::ModalRow::InfoBar { tone, text } => {
            paint_info_bar(c, cfg, m, band, *tone, text);
            return;
        }
        crate::modal::ModalRow::Expander {
            title,
            summary,
            open,
            rows,
            ..
        } => {
            paint_expander(c, cfg, m, band, title, summary, *open, rows, focused);
            return;
        }
        crate::modal::ModalRow::Nav { items, selected } => {
            paint_nav(c, cfg, m, band, items, *selected, focused);
            return;
        }
        crate::modal::ModalRow::Steps { labels, current } => {
            paint_steps(c, cfg, m, band, labels, *current);
            return;
        }
        _ => {}
    }
    // A **buttons** row. Drawn before the generic "focused row gets an edge" below,
    // because a button's own edge is drawn per button and not per row: one `accent`
    // ring on the *selected* button says which one `Enter` presses, where a ring on
    // the whole row would say only that the row has the keyboard.
    if let crate::modal::ModalRow::Buttons { buttons, selected } = row {
        // An inline action row of a form starts at the value column — the
        // panel's own label column when the panel has no form columns.
        let own_place = is_foot || super::modal::is_trailing_row(row);
        let shifted = inline_action_band(band, columns, own_place, label_column);
        paint_modal_buttons(
            c,
            cfg,
            m,
            &shifted,
            ModalButtonRow {
                buttons,
                selected: *selected,
                focused_row: focused,
                ordinal,
                is_foot,
            },
            state,
        );
        return;
    }
    // A **help line**: the description that stands **under a control** — at
    // that control's x, wrapped to that control's width, and **muted**.
    //
    // The control is the one **above** the row, and the row's x is the form's
    // control column.
    if let crate::modal::ModalRow::Disclosure {
        label,
        content,
        expanded,
        ..
    } = row
    {
        let tokens = crate::look::FormTokens::from(cfg);
        let (x, w) = columns.map_or((band.x, band.w), |columns| {
            (band.x + columns.control_x(), columns.control_room())
        });
        let help_m = m.with_px(crate::design::tokens(cfg).type_size.secondary);
        let line_h = crate::design::tokens(cfg).type_size.secondary_line;
        let label_x = x + cfg.units(2.0);
        let label_w = (w - (label_x - x)).max(0.0);
        let clean = label.trim_start_matches(['▸', '▾', ' ']);
        paint_disclosure_chevron(
            c,
            cfg,
            x + cfg.units(0.4),
            band.y + line_h * 0.5,
            *expanded,
            tokens.help,
        );
        c.labels.push(Label {
            x: label_x,
            y: text_y(&Band::at(x, band.y, w, line_h), &help_m),
            text: m.ellipsize(clean, label_w),
            color: tokens.help,
            face: FaceId::UI,
            px: help_m.px,
        });
        if *expanded {
            let mut offset = 1usize;
            for paragraph in content {
                for line in wrap_modal_help(m, cfg, paragraph, label_w) {
                    let y = band.y + line_h * offset as f32;
                    c.labels.push(Label {
                        x: label_x,
                        y: text_y(&Band::at(x, y, w, line_h), &help_m),
                        text: line,
                        color: tokens.help,
                        face: FaceId::UI,
                        px: help_m.px,
                    });
                    offset += 1;
                }
            }
        }
        return;
    }
    // A table row's **detail line**: under the cells, at the first cell's x, in
    // its own tone runs, cut to the panel's width.
    if let crate::modal::ModalRow::Detail(text) = row {
        let x = choice_cells_x(band, cfg);
        let w = (band.x + band.w - x).max(0.0);
        // The help size, as every second line under a control is: it is a
        // remark on the row, and it gives the line the room its badges need.
        let small = m.with_px(crate::design::tokens(cfg).type_size.secondary);
        push_cell_runs(c, cfg, &small, band, x, w, text);
        return;
    }
    if let crate::modal::ModalRow::Nested(text) = row {
        let tokens = crate::look::FormTokens::from(cfg);
        let indent = super::modal::nested_indent(cfg, m);
        let (x, w) = (band.x + indent, (band.w - indent).max(0.0));
        let help_m = m.with_px(crate::design::tokens(cfg).type_size.secondary);
        let line_h = crate::design::tokens(cfg).type_size.secondary_line;
        for (k, line) in wrap_modal_help(m, cfg, text, w).into_iter().enumerate() {
            c.labels.push(Label {
                x,
                y: text_y(&Band::at(x, band.y + line_h * k as f32, w, line_h), &help_m),
                text: line,
                color: tokens.help,
                face: FaceId::UI,
                px: help_m.px,
            });
        }
        return;
    }
    if let crate::modal::ModalRow::Help(text) = row {
        let tokens = crate::look::FormTokens::from(cfg);
        let (x, w) = if spans_table {
            // An explanation under a table spans the table's width from its
            // left edge (B5), not the value column.
            (band.x, band.w)
        } else {
            match columns {
                Some(columns) => {
                    let x = band.x + columns.control_x();
                    let w = columns.control_room();
                    (x, w)
                }
                None => (band.x + label_column, (band.w - label_column).max(0.0)),
            }
        };
        let line_band = Band::at(x, band.y, w, band.h);
        let help_m = m.with_px(crate::design::tokens(cfg).type_size.secondary);
        for (k, line) in wrap_modal_help(m, cfg, text, w).into_iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            c.labels.push(Label {
                x,
                y: text_y(
                    &Band::at(
                        x,
                        line_band.y
                            + crate::design::tokens(cfg).type_size.secondary_line * k as f32,
                        w,
                        crate::design::tokens(cfg).type_size.secondary_line,
                    ),
                    &help_m,
                ),
                text: line,
                color: tokens.help,
                face: FaceId::UI,
                px: help_m.px,
            });
        }
        return;
    }
    if focused {
        // The focused row's plate is `surface_for(Focused)`'s own answer — an
        // `accent` border and no fill — so the same five states table governs
        // every interactive element in the window, and a settings row cannot
        // acquire a look of its own that `look.rs` does not know about.
        //
        // [`outline`] put a `cfg.border_px`-wide accent stroke **inside** the
        // band, and this row's label starts at `band.x` (`:1153`) — so the first
        // pixels of the first glyph lay under the stroke, in every focused
        // prose, heading and status row of every panel. `focus_ring_outside` is
        // the design system's own answer: a `ui.focus_ring_px` ring with a 1 px
        // gap, which clears the glyphs at every width the setting allows.
        let tokens = crate::look::FormTokens::from(cfg);
        let side = tokens.focus_ring_w + tokens.focus_ring_gap;
        let ringed = Band::at(band.x - side, band.y, band.w + 2.0 * side, band.h);
        focus_ring_outside(c, &ringed, cfg);
    }
    // A **fact to compare**: a monospace value — a fingerprint,
    // a hex row — is never cut with an ellipsis at a narrow window; it steps
    // down in size until the whole string fits its band.
    if let crate::modal::ModalRow::Code(text) = row {
        let floor = crate::design::tokens(cfg).type_size.secondary;
        let mut px = m.px;
        let mut cm = m.with_px(px);
        while cm.width(text) > band.w && px > floor {
            px -= 1.0;
            cm = m.with_px(px);
        }
        let line_band = Band::at(band.x, band.y, band.w, super::modal::modal_line_h(cfg));
        let shown = if cm.width(text) <= band.w {
            text.clone()
        } else {
            cm.ellipsize(text, band.w)
        };
        c.labels.push(Label {
            x: band.x,
            y: text_y(&line_band, &cm),
            text: shown,
            color: cfg.text_primary,
            face: FaceId::TERMINAL,
            px,
        });
        return;
    }
    let (text, color, face) = match row {
        // A heading is the **strong face**, the same rule every heading in the window
        // has, and `text_primary` — the one colour it has.
        crate::modal::ModalRow::Heading(t) | crate::modal::ModalRow::Group(t) => {
            (t.clone(), cfg.text_primary, FaceId::UI_STRONG)
        }
        // A value to compare: monospace, primary colour.
        crate::modal::ModalRow::Code(t) => (t.clone(), cfg.text_primary, FaceId::TERMINAL),
        // A **status** line: the folder checklist's rows. The colour is a
        // role — `warning`, `success`, `danger`, each audited at text level
        // on `surface_1` — and the row's own words say the state as well, so
        // the colour is never the only signal.
        crate::modal::ModalRow::Status { text, tone } => (
            text.clone(),
            match tone {
                crate::modal::Tone::Plain => cfg.text_muted,
                crate::modal::Tone::Warning => cfg.warning,
                crate::modal::Tone::Success => cfg.success,
                crate::modal::Tone::Error => cfg.danger,
                crate::modal::Tone::Accent => cfg.accent,
            },
            FaceId::UI,
        ),
        // A body row is a **fact** the person decides on (B2): primary text,
        // not muted. `Help` is the muted description row.
        _ => (row.text(), cfg.text_primary, FaceId::UI),
    };
    // A **text** or a **status** row is **read-only prose**, and it is the one
    // row kind that breaks itself onto continuation lines.
    //
    // The wrap width is the panel's inner width — the same number the geometry
    // counted the row's lines with, so the row is as tall as the text it holds.
    // A heading is not prose: it is the row's own name, and it stays one line.
    let wrap = matches!(
        row,
        crate::modal::ModalRow::Text(_) | crate::modal::ModalRow::Status { .. }
    );
    let lines = if wrap {
        wrap_row_text(m, &text, wrap_width)
    } else {
        vec![text.clone()]
    };
    // One **row height** per line, and the line's box is centred inside it: the
    // band is exactly as tall as the lines the geometry counted, so the last line
    // ends where the row's air begins rather than outside the band.
    let row_h = super::modal::modal_line_h(cfg);
    for (k, line) in lines.iter().enumerate() {
        let line_band = Band::at(band.x, band.y + row_h * k as f32, band.w, row_h);
        c.labels.push(Label {
            x: band.x,
            y: text_y(&line_band, m),
            text: m.ellipsize(line, band.w),
            color,
            face,
            px: m.px,
        });
    }
}

/// The label column a tags row is laid out with: the form's value column when the panel
/// is a form, so the chips stand where the fields do.
pub(super) fn tags_label_column(
    columns: Option<&crate::form_page::FormColumns>,
    label_column: f32,
) -> f32 {
    columns.map_or(label_column, |columns| {
        (columns.control_x() - MODAL_VALUE_GAP).max(0.0)
    })
}

/// The band an inline row of buttons stands in: a form's value column. The foot and a
/// trailing button keep their own places.
pub(super) fn value_column_band(
    band: &Band,
    columns: Option<&crate::form_page::FormColumns>,
    own_place: bool,
) -> Band {
    match columns {
        Some(columns) if !own_place => {
            let dx = columns.control_x().min(band.w).max(0.0);
            Band::at(band.x + dx, band.y, band.w - dx, band.h)
        }
        _ => *band,
    }
}

/// The band an **inline action row** is drawn in.
///
/// A field's own action — *Browse…*, *Advanced…* — stands in the **value
/// column**, directly under its field. A panel with groups has the form
/// page's own columns; a panel without them still has a **label column**, and
/// an action that stood under the labels read as a button for the label.
///
/// `own_place` is `true` for the foot and for a trailing button (the button at
/// the end of a field's own row): those keep the row's own place.
pub(super) fn inline_action_band(
    band: &Band,
    columns: Option<&crate::form_page::FormColumns>,
    own_place: bool,
    label_column: f32,
) -> Band {
    if own_place {
        return *band;
    }
    if columns.is_some() {
        return value_column_band(band, columns, false);
    }
    let dx = label_column.min(band.w).max(0.0);
    Band::at(band.x + dx, band.y, band.w - dx, band.h)
}

/// The text and remove sub-bands for each chip in a tags editor.
pub(super) fn tag_chip_bands(
    m: &Measurer,
    band: &Band,
    tags: &[String],
    label_column: f32,
) -> Vec<(Band, Band)> {
    let mut x = band.x + label_column + MODAL_VALUE_GAP;
    let y = band.y + 2.0;
    let h = (band.h - crate::design::fixed::TAG_CHIP_V_INSET).max(1.0);
    tags.iter()
        .map(|tag| {
            let remove_w = crate::design::fixed::TAG_REMOVE_W;
            let chip = Band::at(
                x,
                y,
                m.width(tag) + crate::design::fixed::TAG_CHIP_PAD + remove_w,
                h,
            );
            let remove = Band::at(chip.x + chip.w - remove_w, y, remove_w, h);
            x += chip.w + crate::design::fixed::TAG_CHIP_GAP;
            (chip, remove)
        })
        .collect()
}

/// Draws the session property sheet's **strip** by the page's own idiom: the
/// same [`TabShape`] shapes, the same crown, the same hover plates and the
/// same scroll arrows the Settings page's category strip gets — the tabs of
/// one sheet are the window's tabs, not a picture of some.
///
/// Two names are the sheet's and **not** a second look: the labels are read
/// here, and the hover/press on a tab comes to its [`Hit::SheetTab`]. The
/// keyboard is the row's focus: when the strip's row has the keyboard the
/// **active** tab carries the window's focus ring, exactly as the page's
/// focused category does.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly instead of reading a struct of globals; the signature is the state"
)]
pub(super) fn paint_sheet_strip(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    strip: &CategoryStrip,
    titles: &[String],
    counts: &[usize],
    strip_focused: bool,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    fill(c, &strip.strip, cfg.surface_0);
    let shapes: Vec<TabShape> = strip
        .tabs
        .iter()
        .filter(|tab| tab.visible && !tab.band.is_empty())
        .map(|tab| TabShape {
            band: tab.band,
            active: tab.active,
            color: None,
            fill: if tab.active {
                // The open tab is the **lighter** neutral: the near-black
                // `sunken` read as a hole cut in the strip.
                cfg.surface_3
            } else {
                cfg.surface_2
            },
            // The hover and press looks ride the shape itself: the strip used to
            // plate every tab's **whole** band a second time, and that outline's
            // bottom edge was then covered by the strip's foot.
            look: crate::look::surface_for(
                crate::look::interaction_of(&Hit::SheetTab(tab.index), state, true),
                cfg,
            ),
            focused: false,
        })
        .collect();
    paint_tab_shapes(c, cfg, &strip.strip, strip.crown, &shapes);
    for tab in &strip.tabs {
        if !tab.visible || tab.band.is_empty() {
            continue;
        }
        let title = titles.get(tab.index).cloned().unwrap_or_default();
        let color = if tab.active {
            cfg.text_primary
        } else {
            cfg.text_muted
        };
        push_page_label(c, m, &tab.title, &title, color, FaceId::UI);
        let count = counts.get(tab.index).copied().unwrap_or(0).to_string();
        if !tab.count.is_empty() {
            let pad = 2.0 * cfg.scale;
            let badge_h = (m.line_height() + 2.0 * cfg.scale).min(tab.band.h);
            let badge_w = (tab.count.w + pad * 2.0).max(badge_h).min(tab.band.w);
            let badge_x = (tab.count.x + tab.count.w * 0.5 - badge_w * 0.5).clamp(
                tab.band.x,
                (tab.band.x + tab.band.w - badge_w).max(tab.band.x),
            );
            let badge = Band::at(
                badge_x,
                tab.band.y + (tab.band.h - badge_h) * 0.5,
                badge_w,
                badge_h,
            );
            c.rects.push(
                Rect::solid(badge.x, badge.y, badge.w, badge.h, cfg.surface_3)
                    .rounded((badge_h * 0.35).min(cfg.corner_radius)),
            );
        }
        let count_band = if tab.count.is_empty() {
            tab.count
        } else {
            let width = m.width(&count).min(tab.count.w.max(0.0));
            Band::at(
                tab.count.x + (tab.count.w - width) * 0.5,
                tab.count.y,
                width,
                tab.count.h,
            )
        };
        push_page_label(c, m, &count_band, &count, cfg.text_muted, FaceId::UI);
    }
    for (spot, icon) in [
        (strip.left_arrow, "tab_left"),
        (strip.right_arrow, "tab_right"),
    ] {
        let Some(spot) = spot else {
            continue;
        };
        if spot.is_empty() {
            continue;
        }
        plate(
            c,
            &spot,
            &crate::look::surface_for(crate::look::Interaction::Rest, cfg),
            cfg,
        );
        let edge = cfg.small_icon_px.min(spot.w).min(spot.h);
        icon_quad(
            c,
            icons,
            crate::icons::IconId(icon),
            spot.x + (spot.w - edge) * 0.5,
            spot.y + (spot.h - edge) * 0.5,
            edge,
        );
    }
    paint_tab_strip_foot(c, cfg, &strip.strip, strip.crown, &shapes);
    // The keyboard's ring goes on **after** the foot, so the foot's base does
    // not cover its bottom edge, and inside the strip so nothing clips it.
    if strip_focused {
        for tab in strip.tabs.iter().filter(|tab| tab.visible && tab.active) {
            focus_ring(c, &sheet_tab_ring(&strip.strip, &tab.band), cfg);
        }
    }
}

/// The band a sheet tab's focus ring is drawn on: the tab's band cut to the
/// strip, so the ring is never clipped by the strip or the content line.
pub fn sheet_tab_ring(strip: &Band, tab: &Band) -> Band {
    let x = tab.x.max(strip.x);
    let y = tab.y.max(strip.y);
    let right = (tab.x + tab.w).min(strip.x + strip.w);
    let bottom = (tab.y + tab.h).min(strip.y + strip.h);
    Band::at(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// Draws the sheet's **one group** — the **group look**: the title and the
/// **one** pixel rule under it.
///
/// ## What is **not** drawn
///
/// The **etched frame**.
pub(super) fn paint_sheet_group(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    group: &widgets::GroupBox,
    legend: &str,
) {
    if group.frame.is_empty() {
        return;
    }
    // The **title** stands on the frame's old top edge, and the rule is **six**
    // pixels under it.
    //
    // The title's **width** is the frame's own, and not the legend's measured
    // width: the legend was measured with the ordinary face and the title is
    // drawn at `1.05 ×`, so a title in the legend's own width is a title that
    // is cut short.
    let tokens = crate::look::FormTokens::from(cfg);
    let title_m = m.with_px((cfg.font_px * 1.05).max(1.0));
    let title_h = title_m.line_height();
    let title = Band::at(group.frame.x, group.legend.y, group.frame.w, title_h);
    let rule = Band::at(
        group.frame.x,
        title.y + title_h + crate::design::tokens(cfg).metrics.group_lead,
        group.frame.w,
        tokens.hairline,
    );
    let look = GroupLook { title, rule };
    paint_group_look(c, cfg, m, &look, legend);
}

/// Draws the sheet's **foot** by the page's own idiom: the
/// right-aligned **OK · Cancel · Apply** of the Settings page's foot — the
/// same look, the same label widths and the same focus ring — placed by
/// [`PageLayout`]'s bands, which is why the sheet has none of its own here
/// beyond this loop.
///
/// [`PageLayout`]: crate::settings_page::PageLayout
#[allow(
    clippy::too_many_arguments,
    reason = "the foot's painting reads the sheet's own six facts plus the row's two; a struct would rename arguments the caller already holds as locals"
)]
pub(super) fn paint_sheet_foot(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    _foot: &Band,
    foot_buttons: &[Option<Band>; 3],
    selected: usize,
    focused_row: bool,
    ordinal: usize,
    state: &ChromeState<'_>,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let pad = tokens.button_pad;
    for (i, (slot, button)) in foot_buttons
        .iter()
        .zip(crate::settings_page::PAGE_BUTTONS)
        .enumerate()
    {
        let Some(band) = slot else {
            continue;
        };
        let hit = Hit::ModalButton(ordinal + i);
        // The **role** table, the same one the page's own foot and the panel's
        // buttons use: the sheet's foot is the Settings page's foot, so **OK** is the accent-filled primary action in both.
        let look = crate::look::button_look(
            button.role(),
            crate::look::interaction_of(&hit, state, true),
            &tokens,
        );
        // **One** hairline rim.
        plate_with_radius_and_width(c, band, &look, cfg, cfg.corner_radius, tokens.hairline);
        // The button the walk is **on** carries the window's focus ring, the
        // page's rule: `Enter` presses it, and the ring says which. The ring is
        // drawn **outside** the plate.
        if focused_row && selected == i {
            focus_ring_outside(c, band, cfg);
        }
        let text = Band::at(band.x + pad, band.y, (band.w - 2.0 * pad).max(0.0), band.h);
        push_button_label(c, m, &text, &button.label(), look.text, FaceId::UI);
    }
}

/// What the painter needs to know about one **editable** row.
///
/// **A struct and not eight arguments**, for the reason [`SelectRow`] is one: the row's
/// own facts belong together, and a list of arguments is a list that can be given in the
/// wrong order — a value drawn at a number's width because two `&str`s were swapped.
#[derive(Debug, Clone, Copy)]
pub(super) struct InputRow<'a> {
    /// The row's human name.
    pub(super) label: &'a str,
    /// The value as it is drawn. The painter is the **only** place a secret appears, so
    /// this is the mask for every other projection.
    pub(super) value: &'a str,
    /// Selected display columns, in graphemes.
    pub(super) selection: Option<(usize, usize)>,
    /// The caret, in **characters** from the start of the value — `None` when the
    /// surface does not say where it is.
    ///
    /// It is what makes a long value *scroll* instead of *overlap*: the window the
    /// value is drawn in is the part that fits **around the caret** (see
    /// [`crate::path_field`]), so a value longer than the field cannot push the bar
    /// onto the last glyph. A surface that gives no caret — a secret row, whose
    /// hidden text is the mask and whose editing lives elsewhere — shows the
    /// value's end, which is where its own caret is.
    pub(super) caret: Option<usize>,
    /// The value's kind — the schema's `Spec` for the row's key.
    pub(super) kind: crate::control_width::ControlKind,
    /// Whether the row has the keyboard.
    pub(super) focused: bool,
    /// The form's label column for this row ([`input_label_columns`]); `0.0` when
    /// the caller has none.
    pub(super) label_column: f32,
    /// The **form page's** columns — `Some` when the row is drawn in a form
    /// page, and `None` for a sheet.
    ///
    /// The sheet keeps the **panel's own** arithmetic — the field's width from
    /// the value's kind — and the form page uses the **one** field width of the
    /// form. The two are different pictures on purpose: the form page is a
    /// *page* and not a sheet over the terminal.
    pub(super) columns: Option<&'a crate::form_page::FormColumns>,
    /// The form's **one** field width — `Some` when the form has one, and
    /// `None` when the field's own kind decides its width.
    ///
    /// A **sheet** has one: its fields share the **widest** of them, so the
    /// *Port* field is as wide as the *Alias* field beside it.
    pub(super) field_w: Option<f32>,
    /// The unit the **popup** paints after a number field:
    /// a 96 px numeric field **with the unit text after**, in the window's
    /// language, or `None` for a number that counts nothing and for every
    /// value that is not a number's field.
    ///
    /// It is the row's own [`crate::control_width::dialog_unit_label`]: the
    /// Settings page's convention — the catalogue's unit row, not a word
    /// written into the label — carried into the popup's picture. The form
    /// page and the sheet do not draw it: their fields keep the page's own
    /// rules.
    pub(super) unit: Option<&'a str>,
    /// The **hint** an empty field shows instead of a value — the default the
    /// field would take (`22` for a port). It is drawn in the muted colour and
    /// is never a value.
    pub(super) placeholder: Option<&'a str>,
}

/// The **one** field painter — the well every typed control in the window is
/// drawn with.
///
/// ## What it draws
///
/// A **sunken** fill (`field_fill`), **one** 1 px rim in `divider` (or
/// `field_border_hover` under the pointer, or `focus` when the field has the
/// keyboard), and the theme's own `corner_radius`. There is **no bevel**: the
/// old picture drew a light line along the bottom and the right and a dark one
/// along the top and the left, and a field drawn that way reads as a hole cut
/// with a chisel rather than as a well a person types into.
///
/// The **focus** is the same 2 px accent ring the buttons carry, drawn
/// **outside** the plate with a 1 px gap (`focus_ring_outside`).
///
/// ## Why it is **one** function
///
/// Because the Settings page and the panels drew their fields with **two**
/// different painters, and the Settings page's was the old bevelled one: the
/// same "Host name" field looked like two different controls depending on
/// which window it was in. One painter is the only way "one look everywhere"
/// is a fact and not a wish.
pub(crate) fn paint_field_plate(c: &mut Chrome, cfg: &ChromeConfig, band: &Band, focused: bool) {
    let tokens = crate::look::FormTokens::from(cfg);
    let rim = if focused {
        tokens.focus
    } else {
        tokens.divider
    };
    plate_with_radius_and_width(
        c,
        band,
        &crate::look::Look {
            fill: Some(tokens.field_fill),
            border: Some(rim),
            text: tokens.label,
            edge: crate::look::Edge::None,
        },
        cfg,
        cfg.corner_radius,
        tokens.hairline,
    );
    if focused {
        focus_ring_outside(c, band, cfg);
    }
}

/// Draws a **check box** — 16 px, a 3 px radius, and the tick.
///
/// The box at rest is a `field_fill` well with a 1 px `field_border_hover` rim.
///
/// ## Why the tick is **two lines**
///
/// A face without the glyph would draw its `.notdef` box, and a box where a
/// tick should be is a picture that says nothing.
pub(crate) fn paint_check_box(c: &mut Chrome, cfg: &ChromeConfig, band: &Band, checked: bool) {
    let tokens = crate::look::FormTokens::from(cfg);
    let side = tokens.check_side.min(band.h.max(1.0));
    let boxed = Band::at(band.x, (band.y + (band.h - side) * 0.5).round(), side, side);
    let look = if checked {
        crate::look::Look {
            fill: Some(tokens.check_on_fill),
            border: None,
            text: tokens.check_on_tick,
            edge: crate::look::Edge::None,
        }
    } else {
        crate::look::Look {
            fill: Some(tokens.check_rest_fill),
            border: Some(tokens.check_rest_border),
            text: tokens.label,
            edge: crate::look::Edge::None,
        }
    };
    plate_with_radius_and_width(c, &boxed, &look, cfg, tokens.check_radius, tokens.hairline);
    if checked {
        paint_tick(c, &boxed, tokens.check_on_tick);
    }
}

/// The **tick** of a check box: two strokes, 2 px wide, inside the box.
///
/// The shape is the face's own "✓" drawn as two strokes — down-right and then
/// up-right — so the mark is the same size in every theme and does not depend
/// on the face carrying a glyph.
pub(super) fn paint_tick(c: &mut Chrome, boxed: &Band, colour: [f32; 4]) {
    const STROKE: f32 = 2.0;
    let w = boxed.w;
    let h = boxed.h;
    // The two strokes' own points, in the box's own coordinates: the first
    // from a quarter of the way down to just below the middle, the second
    // from there up to three quarters of the way up.
    let x0 = boxed.x + w * 0.25;
    let y0 = boxed.y + h * 0.52;
    let x1 = boxed.x + w * 0.42;
    let y1 = boxed.y + h * 0.72;
    let x2 = boxed.x + w * 0.75;
    let y2 = boxed.y + h * 0.28;
    // Each stroke is a **staircase** of small squares: the pipeline draws
    // axis-aligned rectangles and a rotated bar is not one.
    let steps = 6;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        c.rects.push(Rect::solid(
            x0 + (x1 - x0) * t,
            y0 + (y1 - y0) * t,
            STROKE,
            STROKE,
            colour,
        ));
    }
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        c.rects.push(Rect::solid(
            x1 + (x2 - x1) * t,
            y1 + (y2 - y1) * t,
            STROKE,
            STROKE,
            colour,
        ));
    }
}

/// Two 1.5 px strokes, `0.55 × font_px` wide and `0.30 × font_px` tall,
/// centred in the 24 px right gutter, in the muted `help` colour.
///
/// ## Why it is a shape and not a glyph
///
/// A face without the glyph would draw its `.notdef` box, and a box where an
/// arrow should be is a picture that says nothing.
pub(crate) fn paint_chevron(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    cx: f32,
    cy: f32,
    colour: [f32; 4],
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let w = tokens.chevron_w;
    let h = tokens.chevron_h;
    let stroke = CHEVRON_STROKE_PX * cfg.scale;
    if w <= 0.0 || h <= 0.0 || stroke <= 0.0 {
        return;
    }
    // The mark is **two strokes**, each a staircase of small squares: the
    // pipeline draws axis-aligned rectangles and a rotated bar is not one.
    //
    // The steps are **twice** the stroke's width, so the staircase is finer
    // than the stroke and the mark reads as a line rather than as a row of
    // dots. Each square is the stroke's own size, so the two overlap into one
    // line.
    let steps = ((w / (stroke * 0.5)).round() as i32).clamp(4, 32);
    let step_w = w / steps as f32;
    let half = steps as f32 / 2.0;
    let left = cx - w * 0.5;
    for i in 0..=steps {
        // The left arm descends to the middle and the right arm climbs back.
        let t = if i as f32 <= half {
            i as f32 / half
        } else {
            (steps - i) as f32 / half
        };
        let y = cy - h * 0.5 + h * t;
        c.rects.push(Rect::solid(
            left + step_w * i as f32,
            y,
            stroke,
            stroke,
            colour,
        ));
    }
}

/// The width of the select chevron's **stroke**, in px.
///
/// One and a half pixels: a hairline chevron is a scratch on the screen and a
/// thick one is a blob.
pub(super) const CHEVRON_STROKE_PX: f32 = 1.5;

/// Draws one **editable** row of a panel: the name in primary text, the value in its
/// field, and — when the row has the keyboard — the `accent` edge and the caret.
///
/// ## Why an input row is not [`ModalRow::text`]
///
/// `ModalRow::text` is a **projection for a reader** (the tests, a copy-to-clipboard, a
/// status line), and it renders an input as `key: value`. On the screen that string is not
/// a field: nothing marks which of the ten rows `Enter` will write, and there is no sign
/// the caret is inside one. So the name is drawn in `text_primary`.
///
/// ## The field's width is the value's **kind**
///
/// [`crate::control_width::field_band`] answers the rectangle: a number gets about eight
/// characters, a text value about twenty-four, a path the whole value column, and every
/// one of them ends on the row's right edge. [`input_layout`] uses the same call for the
/// text column, so the plate, the name and the value cannot disagree. The width is the
/// schema's `Spec` for the row's key (via
/// [`crate::control_width::kind_for_key`]) and never a guess from the value's text.
///
/// ## The caret is a bar, and it does not blink
///
/// `Field::caret` is a **character offset**, so the bar is placed at the width of the
/// prefix in front of it — `char_indices().nth(caret)` and not a byte slice, because a
/// value with an accented family name in it would otherwise land the bar inside a
/// multi-byte sequence.
///
/// It does not blink because the painter is a pure function of the panel and the scroll:
/// a blink needs a clock, and the only clock in this crate
/// ([`crate::cursor::blink_on`]) belongs to the **terminal's** caret and its `Focused`
/// transition. A permanent bar is the honest thing a stateless painter can draw, and
/// whether it is on is carried by the row's `accent` edge rather than by its brightness.
pub(super) fn paint_modal_input(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    row: InputRow<'_>,
    popup: bool,
) {
    let InputRow {
        label,
        value,
        selection,
        caret,
        kind,
        focused,
        label_column,
        columns,
        field_w,
        unit,
        placeholder,
    } = row;
    let y = text_y(band, m).round();
    // ## Why the row's text is on a **whole pixel**
    //
    // Because the caret is a **rect** and a rect is drawn on the pixel grid, and
    // the renderer rounds every glyph's quad to a whole pixel as well — so a
    // label left at a fractional `y` and a caret rounded separately can end up a
    // pixel apart, and a caret a pixel above the text it belongs to is a caret
    // in the wrong place. Rounding **once**, here, is what makes the two the
    // same number: the label and the bar are on the same line by construction.
    //
    // Nothing moves on screen: the renderer rounds the glyph's own quad anyway.

    // **The same layout the window measures a click against**, so the value is
    // drawn where a click thinks it is.
    //
    // A **form page** has its own arithmetic: the **one** field width of the
    // form and, in a page too narrow for the label column, a field **under**
    // its label.
    let layout = match columns {
        Some(columns) if popup => {
            input_layout_in_popup(m, cfg, band, kind, label, columns, columns.stacked)
        }
        Some(columns) => input_layout_in(m, cfg, band, kind, label, columns, columns.stacked),
        None if popup => {
            // A **number field that carries a unit** keeps the narrow width
            // the unit stands beside; every other field
            // is the panel's one field width.
            let unit_w = unit
                .map(|text| {
                    m.with_px(crate::design::tokens(cfg).type_size.secondary)
                        .width(text)
                })
                .unwrap_or(0.0);
            let width = if kind == crate::control_width::ControlKind::Number && unit_w > 0.0 {
                Some(crate::design::tokens(cfg).metrics.short_field_w)
            } else {
                field_w
            };
            input_layout_in_width_popup(m, cfg, band, kind, label, label_column, width)
        }
        None => input_layout_in_width(m, cfg, band, kind, label, label_column, field_w),
    };
    let field = layout.field;
    // ## The field is a plate of its own, beside its name
    //
    // The focus edge used to go round the **whole row**, label included, so the
    // label read as text typed into the field.
    //
    // The plate is **one** frame: a `sunken` fill — the content well, so a field
    // reads as a hole a person types into — and a single 1 px `border`. There is
    // no bevel and no second line: the bright double frame the forms polish found
    // is gone.
    //
    // The **focus** is a 1 px `accent` border **and** the same 2 px outer ring
    // the buttons carry, so a field and a button say the same thing when they
    // have the keyboard.
    let tokens = crate::look::FormTokens::from(cfg);
    paint_field_plate(c, cfg, &field, focused);
    // The **name** is primary text: the words a person scans for may not be the
    // faintest thing in the row.
    //
    // A **stacked** row puts the name on the **first** line and the field under it, so
    // the two do not overlap: the name's own y is the row's **first** line and the
    // value's is the field's own line.
    let stacked = columns.is_some_and(|columns| columns.stacked);
    let label_y = if stacked {
        text_y(
            &Band::at(band.x, band.y, band.w, super::modal::modal_line_h(cfg)),
            m,
        )
        .round()
    } else {
        y
    };
    c.labels.push(Label {
        x: band.x,
        y: label_y,
        text: layout.label.clone(),
        color: tokens.label,
        face: FaceId::UI,
        px: m.px,
    });
    // **A gap the layout owns**, and not a hard-coded space: the value starts one
    // density pad inside the field's left edge, and [`crate::control_width::field_width`]
    // added exactly that on both sides.
    let value_x = layout.value_x;
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let room = (field.x + field.w - value_x - pad).max(0.0);
    // The **window**: the part of the value that is on screen.
    //
    // The old code drew the **head** of the value and put an ellipsis where the
    // rest was — and the caret after it, because the bar is drawn after the text
    // that fits. A value that filled the field therefore had the bar standing on
    // its last glyph. The field cannot show a value longer than itself and keep the
    // caret honest at the same time by cutting the end off: it has to **move the
    // text**, so the window is the run of the value that fits **around the caret**,
    // marked with an ellipsis in front when it does not start at the beginning.
    // That is the Files page's path bar ([`crate::path_field`]), and the reason the
    // modal borrows it rather than inventing a second one is the reason the three
    // path bars share it: the painter and the click handler have to read **the
    // same** window, or the caret is drawn at one place and edited at another.
    //
    // This also answers the row's `Path` kind, and answers it **twice**: a path
    // that is only being **read** keeps both of its ends (the middle cut,
    // `modal_content.rs`'s claim: the folder it is in and the file it is called),
    // and a path that has the keyboard is being **edited**, and a path cut in the
    // middle cannot be edited — the characters in the elided middle are not on the
    // screen to be caret-ed between. So the focused path scrolls to its caret like
    // every other value, and the unfocused one is the sentence it always was.
    let caret_at = caret.unwrap_or_else(|| value.chars().count());
    let window = crate::path_field::Window::of(value, caret_at, room, pad * 0.5, m);
    let shown = if kind == crate::control_width::ControlKind::Path && !focused {
        m.ellipsize_middle(value, room)
    } else {
        window.drawn.clone()
    };
    // Where the **value's own characters** begin: after the ellipsis, when the
    // window is cut at its front. The selection and the caret are measured from
    // here, and so is a click — see [`App::modal_input_view`].
    let text_x = window.text_x(value_x, &|t| m.width(t));
    let value_y = if stacked {
        text_y(&field, m).round()
    } else {
        y
    };
    if let Some((start, end)) = selection.filter(|_| shown == value) {
        let parts: Vec<&str> = value.graphemes(true).collect();
        let start = start.min(parts.len());
        let end = end.min(parts.len()).max(start);
        let before: String = parts[..start].concat();
        let selected: String = parts[start..end].concat();
        let after: String = parts[end..].concat();
        let selection_x = text_x + m.width(&before);
        let selection_w = m.width(&selected);
        if selection_w > 0.0 {
            c.rects.push(Rect::solid(
                selection_x,
                value_y,
                selection_w,
                m.line_height().min(field.h),
                cfg.accent,
            ));
        }
        c.labels.push(Label {
            x: text_x,
            y: value_y,
            text: before,
            color: tokens.label,
            // The **regular** face: the unified design system's own field. A
            // value in the strong face reads as a heading, and a field of
            // headings is a form where nothing is a heading.
            face: FaceId::UI,
            px: m.px,
        });
        c.labels.push(Label {
            x: selection_x,
            y: value_y,
            text: selected,
            color: tokens.btn1_text,
            face: FaceId::UI,
            px: m.px,
        });
        c.labels.push(Label {
            x: selection_x + selection_w,
            y: value_y,
            text: after,
            color: tokens.label,
            face: FaceId::UI,
            px: m.px,
        });
    } else {
        c.labels.push(Label {
            x: value_x,
            y: value_y,
            text: shown.to_string(),
            color: tokens.label,
            face: FaceId::UI,
            px: m.px,
        });
        // A selection in a value the field shows **only part of**. The part of
        // the selection that is on screen is painted over the window's own
        // characters; the rest is selected and scrolled out of sight, as in
        // every text box.
        if let Some((start, end)) = selection.filter(|_| focused && shown == window.drawn) {
            let visible: Vec<char> = window.text.chars().collect();
            let from = start.saturating_sub(window.start).min(visible.len());
            let to = end
                .saturating_sub(window.start)
                .min(visible.len())
                .max(from);
            if to > from {
                let before: String = visible[..from].iter().collect();
                let selected: String = visible[from..to].iter().collect();
                let selection_x = text_x + m.width(&before);
                let selection_w = m.width(&selected);
                c.rects.push(Rect::solid(
                    selection_x,
                    value_y,
                    selection_w,
                    m.line_height().min(field.h),
                    cfg.accent,
                ));
                c.labels.push(Label {
                    x: selection_x,
                    y: value_y,
                    text: selected,
                    color: tokens.btn1_text,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }
    }
    // The **placeholder** stands in an empty field, in the muted colour: the
    // default the field would take (`22` for a port), never a value. It goes as soon as there is something to draw.
    if value.is_empty() {
        if let Some(hint) = placeholder {
            c.labels.push(Label {
                x: value_x,
                y: value_y,
                text: m.ellipsize(hint, room),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
    // The **unit** stands **after** the field, on the field's own line
    // (a popup's numeric field is 96 px **with the unit text
    // after**). The words are the Settings page's own convention — the
    // catalogue's unit row in the window's language, the muted colour and the
    // smaller face — and so is the rule the page learned the hard way: the
    // unit is drawn **only while it fits inside the row**, and a row too
    // narrow for the field and its unit shows the field and no unit.
    if popup && kind == crate::control_width::ControlKind::Number {
        if let Some(unit) = unit {
            let unit_m = m.with_px(crate::design::tokens(cfg).type_size.secondary);
            let gap = cfg.density.gap_px(cfg.spacing_unit);
            let unit_x = field.x + field.w + gap;
            let unit_w = unit_m.width(unit);
            if unit_x + unit_w <= band.x + band.w {
                c.labels.push(Label {
                    x: unit_x,
                    y: value_y,
                    text: unit.to_string(),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: unit_m.px,
                });
            }
        }
    }
    if !focused {
        return;
    }
    // The bar stands **at the caret**, inside the window that is on the screen.
    //
    // It used to stand after the text that fits, and the text that fit was the
    // value's **head** — so a value that filled the field had the bar on top of its
    // last glyph, and a value longer than the field had it on the ellipsis. Making
    // the bar thinner only moves where it overlaps, and its width is the schema's
    // `ui.focus_ring_px`; the honest answer is the one the window now takes from
    // the path field: the **text moves** so that the caret's own character is on
    // the screen, with the air the field keeps inside its right edge.
    let before_caret: String = window
        .text
        .chars()
        .take(caret_at.saturating_sub(window.start))
        .collect();
    let _ = pad;
    let w = super::text_caret_w(cfg.scale);
    let caret_x = super::text_caret_x(text_x + m.width(&before_caret), w)
        .min(field.x + field.w - w)
        .max(field.x);
    let line = m.line_height().min(field.h);
    c.rects
        .push(Rect::solid(caret_x, value_y, w, line, tokens.focus));
}

/// The two characters a select row's arrows are drawn with.
///
/// **One function**, because the painter, the hit map and the test that reads
/// the painted labels must all agree on which character is the arrow — and
/// three places that each had their own idea is how a panel ends up drawn with
/// one mark and pressed with another.
pub fn select_arrows(m: &Measurer) -> (char, char) {
    let back = if m.has_glyph('\u{2039}') {
        '\u{2039}'
    } else {
        '<'
    };
    let forward = if m.has_glyph('\u{203A}') {
        '\u{203A}'
    } else {
        '>'
    };
    (back, forward)
}

/// The **gutter** a select's chevron lives in, at the chrome's own scale.
///
/// Twenty-four pixels is the width of a control a person aims at with a pointer
/// and the width a chevron needs room for: the mark is small, and a small mark in
/// a small gutter is a mark nobody finds. The gutter is where the chevron is
/// **drawn** and where it is **pressed** — the same band, from the same function.
pub(super) fn select_gutter(cfg: &ChromeConfig) -> f32 {
    crate::look::FormTokens::from(cfg).select_gutter
}

/// The width of a select row's whole **group**: the value's room and the
/// **one** gutter the drop-down's arrow lives in.
///
/// One function, because the panel's width ([`row_drawn_width`]) and the
/// group's own geometry ([`select_layout`]) must be the same number — the
/// defect [`row_drawn_width`]'s own doc describes, in its newest form.
///
/// **One** gutter and not two: the stepper's back arrow is gone, and a group
/// with an empty gutter on its left would be a group that reserves room for a
/// mark nobody draws.
pub(super) fn select_group_width(cfg: &ChromeConfig, text_w: f32) -> f32 {
    text_w + select_inset(cfg) * 2.0 + select_gutter(cfg)
}

/// Where one `Select` row's value and its **arrow** are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectLayout {
    /// The target that **opens the list** — the drop-down's arrow.
    ///
    /// It is the whole control's own right-hand gutter, and it is the band the
    /// hit map takes its target from, so a press cannot land where no mark is
    /// drawn.
    pub arrow: Band,
    /// The rectangle of the **whole control**: the value's room and the arrow.
    ///
    /// The painter draws the arrow on this band's edge and the hit map's
    /// target is the band itself, so "the select's field" is one rectangle for
    /// both.
    pub field: Band,
    /// Where the value's text starts.
    pub value_x: f32,
    /// The room the value's text has — the **longest** option's width, not the chosen
    /// one's.
    pub value_w: f32,
    /// The width of one gutter.
    pub arrow_w: f32,
    /// The y of the line the row is drawn on.
    pub y: f32,
}

/// The geometry of one `Select` row — and **the one** geometry.
///
/// ## Why the painter and the hit map share it
///
/// Because a target that is not where the arrow is drawn is the "drawn in one
/// place, pressed in another" defect this repository keeps finding: the arrow
/// is the picture of the control, and the target is the control. One function
/// that both read is the only way they cannot disagree.
///
/// ## Why the width is the **longest option's**
///
/// Because a group sized by the chosen option would be as wide as the longest value
/// today and as wide as the shortest one tomorrow: the arrows would move under the
/// pointer as the person stepped through the list, and a control that moves is a control
/// that is sometimes missed. The group is `longest option + the two arrows and their
/// gaps`, right-aligned against the **same column** every typed field ends on
/// ([`crate::control_width::field_band`]'s right edge) — one straight edge down the panel
/// — and clamped to the row when the panel is narrower than that.
///
/// ## Why the targets are the group's **gutters**
///
/// The group is the two chevron gutters and the value between them — the part of the row
/// that is the control. The row's own left part is the row's **name**, and a click on the
/// word "Density" that changed the density would be a control nobody expects. The
/// wording "the left or right third of the row" is read as "of the select's part of the
/// row", because the alternative puts the target where nothing is drawn — and the
/// **gutter** is where the chevron is drawn, which is the only place a target may be.
pub fn select_layout(m: &Measurer, cfg: &ChromeConfig, row: &Band, widest_w: f32) -> SelectLayout {
    select_layout_in(m, cfg, row, widest_w, 0.0)
}

/// [`select_layout`] in a form with a **label column**: the group starts where the
/// column ends, in line with the fields of the same group, and not at the row's right
/// edge. `label_column` is `0.0` for a caller that has none (the right-aligned layout).
pub fn select_layout_in(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    widest_w: f32,
    label_column: f32,
) -> SelectLayout {
    // With one it follows the label column, like a field.
    let gutter = select_gutter(cfg);
    // With a **label column** the select is the panel's **one** field width —
    // the whole column, like the text fields beside it. Without one it keeps
    // the width of its longest option (a sheet's own rule).
    //
    // And it is **never narrower than its longest option**: the group holds
    // the value and the arrow, and a group narrower than the text it holds
    // cuts the text.
    let group_w = if label_column > 0.0 {
        (row.w - label_column)
            .max(select_group_width(cfg, widest_w))
            .min(row.w)
            .max(0.0)
    } else {
        select_group_width(cfg, widest_w).min(row.w).max(0.0)
    };
    let group_x = if label_column > 0.0 {
        (row.x + label_column).min((row.x + row.w - group_w).max(row.x))
    } else {
        let column =
            crate::control_width::field_band(m, row, crate::control_width::ControlKind::Text, cfg);
        (column.x + column.w - group_w).max(row.x)
    };
    let group = Band::at(group_x, row.y, group_w, row.h);
    let value_x = group_x + select_inset(cfg);
    let value_w = (group_w - gutter - 2.0 * select_inset(cfg)).max(0.0);
    SelectLayout {
        arrow: Band::at(group_x + group_w - gutter, row.y, gutter, row.h),
        field: group,
        value_x,
        value_w,
        arrow_w: gutter,
        y: text_y(row, m),
    }
}

/// [`select_layout_in`] in a **form page**.
///
/// The select is the **one** field width of the form — the same width every
/// text field beside it has — so the controls of a form page stand on one
/// straight edge. A **stacked** page puts the select **under** its label, at
/// the label's own x.
pub fn select_layout_in_form(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    columns: &crate::form_page::FormColumns,
) -> SelectLayout {
    select_layout_in_form_with(m, cfg, row, columns, false)
}

/// [`select_layout_in_form`] for a **panel**: the select is the whole value column, like
/// every other control of a panel, where a form page keeps the form's field width.
pub fn select_layout_in_panel_form(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    columns: &crate::form_page::FormColumns,
) -> SelectLayout {
    select_layout_in_form_with(m, cfg, row, columns, true)
}

fn select_layout_in_form_with(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    columns: &crate::form_page::FormColumns,
    whole_column: bool,
) -> SelectLayout {
    let tokens = crate::look::FormTokens::from(cfg);
    let gutter = select_gutter(cfg);
    let h = tokens.button_h.min(row.h);
    let (group_x, group_w) = if columns.stacked {
        let w = if whole_column {
            row.w
        } else {
            columns.field_w.min(columns.content_w)
        };
        (row.x, w.max(0.0))
    } else {
        let x = (row.x + columns.label_col).min(row.x + row.w);
        let room = (row.x + row.w - x).max(0.0);
        (
            x,
            if whole_column {
                room
            } else {
                columns.field_w.min(room).max(0.0)
            },
        )
    };
    // The group is never narrower than its two gutters: a select with no room
    // for a chevron is a select nobody can step.
    let group_w = group_w.max(2.0 * gutter).min(row.w.max(0.0)).max(0.0);
    // A **stacked** row puts the select on the row's **second** line — the
    // label is on the first one, and a select drawn on the first line would
    // be drawn **over** the label.
    let y = if columns.stacked {
        let row_h = super::modal::modal_line_h(cfg);
        row.y + row_h + (row_h - h).max(0.0) * 0.5
    } else {
        row.y + (row.h - h).max(0.0) * 0.5
    };
    let group = Band::at(group_x, y, group_w, h);
    let value_x = group_x + select_inset(cfg);
    let value_w = (group_w - gutter - 2.0 * select_inset(cfg)).max(0.0);
    SelectLayout {
        arrow: Band::at(group_x + group_w - gutter, y, gutter, h),
        field: group,
        value_x,
        value_w,
        arrow_w: gutter,
        y: text_y(&group, m),
    }
}

/// What the painter needs to know about one `Select` row.
///
/// **A struct and not nine arguments**, for the reason [`ModalButtonRow`] is
/// one: the row's own facts belong together, and a list of arguments is a list
/// that can be given in the wrong order.
#[derive(Debug, Clone, Copy)]
pub(super) struct SelectRow<'a> {
    /// The row's own label.
    pub(super) label: &'a str,
    /// The chosen option, as it is drawn.
    pub(super) text: &'a str,
    /// The width of the **longest** option, so the group does not move as the value
    /// steps.
    pub(super) widest_w: f32,
    /// Whether the row has the keyboard.
    pub(super) focused: bool,
    /// The form's label column ([`input_label_columns`]); `0.0` when there is none.
    pub(super) label_column: f32,
    /// The **form page's** columns — `Some` when the row is drawn in a form
    /// page, and `None` for a sheet.
    ///
    /// The form page's select is the **one** field width of the form, like
    /// every other control in it — and not the width of its longest option, so
    /// the selects of a form stand on one straight edge with the fields
    /// beside them.
    pub(super) columns: Option<&'a crate::form_page::FormColumns>,
    /// Whether the row is a panel's (the whole value column) and not a form page's.
    pub(super) popup: bool,
}

/// Draws a **select** row: the name in primary text, the value in strong text,
/// and the two arrows beside it, all on the shared value column's edge.
///
/// ## Why the arrows are **dimmed** at an end
///
/// Because the arrow says "there is something on this side", and at the end of
/// the list there is not: `Left` at the first option does not move, and an
/// arrow that looks the same at the end as in the middle is a promise the
/// panel does not keep. The dimming is `text_muted` — the same role every
/// other piece of secondary text in the window uses.
pub(super) fn paint_modal_select(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    row: SelectRow<'_>,
) {
    let SelectRow {
        label,
        text,
        widest_w,
        focused,
        label_column,
        columns,
        popup,
    } = row;
    // A **form page** has its own arithmetic: the select is the **one** field
    // width of the form, and a stacked page puts it under its label. A sheet
    // keeps the panel's own — the width of the longest option.
    let layout = match columns {
        Some(columns) if popup => select_layout_in_panel_form(m, cfg, band, columns),
        Some(columns) => select_layout_in_form(m, cfg, band, columns),
        None => select_layout_in(m, cfg, band, widest_w, label_column),
    };
    let y = layout.y;
    // ## The group is a **field**
    //
    // A sunken fill and **one** 1 px border — the same frame every typed field
    // carries, so a select and a text field are two kinds of the same control.
    // The focus is a 1 px `accent` border and the same 2 px outer ring the
    // buttons and the fields carry.
    let tokens = crate::look::FormTokens::from(cfg);
    paint_field_plate(c, cfg, &layout.field, focused);
    // A **stacked** row puts the name on the **first** line and the select
    // under it.
    let stacked = columns.is_some_and(|columns| columns.stacked);
    // The name is cut to the **text column**: the room from the row's left edge to the
    // control's, less the one gap every row has. It is no longer half the row — that was
    // a number the field's width knew nothing about.
    //
    // A **stacked** row has **no** text column: the select stands **under** the name, at
    // the name's own x, so the room between them is nothing — and a name cut to no room
    // is a name that is not drawn at all. The stacked row's name has the **whole row**
    // to itself.
    let text_column = if stacked {
        band.w.max(0.0)
    } else {
        (layout.field.x - band.x - MODAL_VALUE_GAP).max(0.0)
    };
    let shown_label = m.ellipsize(label, text_column);
    let label_y = if stacked {
        text_y(
            &Band::at(band.x, band.y, band.w, super::modal::modal_line_h(cfg)),
            m,
        )
        .round()
    } else {
        y
    };
    c.labels.push(Label {
        x: band.x,
        y: label_y,
        text: shown_label,
        color: tokens.label,
        face: FaceId::UI,
        px: m.px,
    });
    // The value's room is the **longest** option's, so the text does not move its own
    // arrow as the person steps through the list.
    let shown = m.ellipsize(text, layout.value_w);
    c.labels.push(Label {
        x: layout.value_x,
        y,
        text: shown,
        color: tokens.label,
        // The **regular** face, for the same reason the field's value is: a
        // select is a field, and its value is a value.
        face: FaceId::UI,
        px: m.px,
    });
    // The **drop-down's arrow**: one chevron in the group's right gutter, in
    // the muted `help` colour, and it is the **list's** door — a click on it
    // opens the shared list, the same list every select in the window opens.
    // The stepper's back arrow is gone: a value that depends on how many times
    // a person pressed an arrow is a value nobody can predict.
    paint_chevron(
        c,
        cfg,
        layout.arrow.x + layout.arrow.w * 0.5,
        layout.field.y + layout.field.h * 0.5,
        tokens.help,
    );
}

/// The gap between two of a dialog's buttons, and the padding inside one.
///
/// **Constants and not settings**, for the reason [`MODAL_VALUE_GAP`] gives: these are
/// how this one row is composed, not distances a person chooses.
/// Draws a **yes/no** row of a panel: a box, and its label beside it.
///
/// It was drawn as the reader's projection, `Remember the password: true` — a sentence
/// where a control belongs. The box is the line's height less a quarter, rounded like
/// every other plate: at rest `surface_0` with the `border`; **selected**, `accent`
/// with a check in `text_on_accent` (a pair `themes.rs` audits at text level) — the
/// face's own `✓` when it has one, a solid inner square when it does not, so the state
/// never depends on a glyph being present. The focused row keeps the `accent` edge
/// every focusable row has. `ModalRow::text()` is unchanged: it is what a test or a
/// screen reader reads, and that is still the right sentence.
#[allow(
    clippy::too_many_arguments,
    reason = "a choice row is drawn from the row's own facts plus the table's columns; a request struct would only rename them"
)]
pub(super) fn paint_modal_choice(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    selected: bool,
    focused: bool,
    cell_columns: &[f32],
    cell_fixed: &[bool],
) {
    if focused {
        let look = crate::look::surface_for(crate::look::Interaction::Focused, cfg);
        if let Some(border) = look.border {
            // The ring stands **around** the box and its label with air on both
            // sides: drawn on the band's own edge it ran through the check box,
            // whose left edge is the band's left edge.
            let air = cfg.units(0.5);
            // It **hugs** the box and its label, not the
            // row's whole width: a plain label ends where its text ends.
            let hug = if label.contains(crate::modal::CELL_SEPARATOR) {
                band.w
            } else {
                (check_side(cfg) + check_gap(cfg) + m.width(label) + air + cfg.units(2.0))
                    .min(band.w)
            };
            // A little air above and below as well: the ring on the row's own
            // edge ran through the glyphs' tops and bottoms.
            let vair = cfg.units(0.5);
            let ring = Band::at(
                band.x - air,
                band.y - vair,
                hug + air * 2.0,
                band.h + vair * 2.0,
            );
            outline(c, &ring, cfg, border);
        }
    }
    let tokens = crate::look::FormTokens::from(cfg);
    // The box is a **control**: a 16 px square with a 1 px rim and a 3 px
    // radius, filled with the accent and carrying a `text_on_accent` tick when
    // it is on. The radius is the box's **own** — three pixels, not the window's
    // corner radius — because a 16 px square with a 6 px radius is a circle and
    // a circle is not a checkbox.
    paint_check_box(c, cfg, band, selected);
    let x = choice_cells_x(band, cfg);
    if label.contains(crate::modal::CELL_SEPARATOR) {
        let room = (band.x + band.w - x).max(0.0);
        let starts = choice_cell_layout_explicit(cell_columns, cell_fixed, room);
        let policy = table_squeeze_columns();
        for (index, (cell, (dx, w))) in label
            .split(crate::modal::CELL_SEPARATOR)
            .zip(starts)
            .enumerate()
        {
            if cell.is_empty() {
                continue;
            }
            let middle = policy.get(index) == Some(&crate::modal::ColumnSqueeze::Middle);
            push_cell_runs_with(c, cfg, m, band, x + dx, w, cell, middle);
        }
        return;
    }
    c.labels.push(Label {
        x,
        y: text_y(band, m),
        text: m.ellipsize(label, (band.x + band.w - x).max(0.0)),
        color: tokens.label,
        face: FaceId::UI,
        px: m.px,
    });
}

/// The accent as **text** on the panel: the accent itself when it reads at 4.5:1
/// on `surface_1`, else the accent mixed towards the body text until it does
/// (Solarized's accent is 4.45:1, and a badge is text).
fn accent_text(cfg: &ChromeConfig) -> [f32; 4] {
    if crate::look::contrast_ratio(cfg.accent, cfg.surface_1) >= 4.5 {
        cfg.accent
    } else {
        crate::look::readable_on(cfg.accent, cfg.text_primary, cfg.surface_1)
    }
}

/// A table cell's **runs** (see [`crate::modal::tone_run`]), each in its own
/// colour: a plain cell is one run in the label colour. The cell is cut to `w`
/// as a whole, so a run is cut where the room ends and the ones after it go.
fn push_cell_runs(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    x: f32,
    w: f32,
    cell: &str,
) {
    push_cell_runs_with(c, cfg, m, band, x, w, cell, false);
}

#[allow(clippy::too_many_arguments)]
fn push_cell_runs_with(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    x: f32,
    w: f32,
    cell: &str,
    middle: bool,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let plain = crate::modal::plain_cell(cell);
    if middle && m.width(&plain) > w {
        c.labels.push(Label {
            x,
            y: text_y(band, m),
            text: m.ellipsize_middle(&plain, w),
            color: tokens.label,
            face: FaceId::UI,
            px: m.px,
        });
        return;
    }
    let shown = m.ellipsize(&plain, w);
    // A cut cell ends in the ellipsis, which belongs to no run: the runs get
    // the characters before it and the last one carries it.
    let cut = shown != plain && shown.ends_with('\u{2026}');
    let mut left = shown.chars().count() - usize::from(cut);
    let mut at = x;
    let runs = crate::modal::cell_runs(cell);
    let last = runs.len().saturating_sub(1);
    for (i, (tone, text)) in runs.into_iter().enumerate() {
        if left == 0 && !(cut && i > 0) {
            break;
        }
        let mut part: String = text.chars().take(left).collect();
        left -= part.chars().count();
        if cut && (left == 0 || i == last) {
            part.push('\u{2026}');
            left = 0;
        }
        let width = m.width(&part);
        let color = match tone {
            crate::modal::Tone::Plain => tokens.label,
            crate::modal::Tone::Warning => cfg.warning,
            crate::modal::Tone::Success => cfg.success,
            crate::modal::Tone::Error => cfg.danger,
            crate::modal::Tone::Accent => accent_text(cfg),
        };
        c.labels.push(Label {
            x: at,
            y: text_y(band, m),
            text: part,
            color,
            face: FaceId::UI,
            px: m.px,
        });
        at += width;
        if cut && left == 0 {
            break;
        }
    }
}

/// Where a table row's first cell starts: after the check box. One function for
/// the rows and the header, so the two share one set of column x positions.
pub(super) fn choice_cells_x(band: &Band, cfg: &ChromeConfig) -> f32 {
    band.x + check_side(cfg) + check_gap(cfg)
}

/// The side of a **check box**, at the chrome's own scale.
///
/// Sixteen pixels is the size of a control a person aims at and the size the
/// mark inside it can be seen at. The box is not the face's line height: a box
/// that grows and shrinks with the font is a box that is not a box.
pub(super) fn check_side(cfg: &ChromeConfig) -> f32 {
    crate::look::FormTokens::from(cfg).check_side
}

/// The gap between a check box and the **label** beside it, at the chrome's own
/// scale.
///
/// Eight pixels: close enough that the label belongs to the box, far enough that
/// the two are two things.
pub(super) fn check_gap(cfg: &ChromeConfig) -> f32 {
    crate::look::FormTokens::from(cfg).check_gap
}

/// The header of a table: its cells in `text_muted`, at the x positions
/// [`paint_modal_choice`] gives the rows' cells.
pub(super) fn paint_column_header(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    cell_columns: &[f32],
    cell_fixed: &[bool],
) {
    let x = choice_cells_x(band, cfg);
    let room = (band.x + band.w - x).max(0.0);
    let starts = choice_cell_layout_explicit(cell_columns, cell_fixed, room);
    let tokens = crate::look::FormTokens::from(cfg);
    for (cell, (dx, w)) in label.split(crate::modal::CELL_SEPARATOR).zip(starts) {
        if cell.is_empty() {
            continue;
        }
        c.labels.push(Label {
            x: x + dx,
            y: text_y(band, m),
            text: m.ellipsize(cell, w),
            // The column's own words are the **help** colour
            // because a table's header is a remark on the rows.
            color: tokens.help,
            face: FaceId::UI_STRONG,
            px: m.px,
        });
    }
}

/// The widest cell of every column over the **table rows** of a panel (the
/// [`ModalRow::Choice`](crate::modal::ModalRow::Choice) rows whose label is
/// cells), measured with the chrome's measurer. Empty when no row is one.
///
/// One function for the painter and the panel's width, so the two never
/// measure different columns.
/// The table widths of the panel whose geometry, paint or hit map is being
/// built on this thread: the dragged column widths (0 = natural) and the
/// dragged dialog width (in the sheet frame). They live in the panel's
/// `Modal`/`DialogView` and are put in scope only for the work of one window,
/// so two windows' tables cannot bleed into each other.
#[derive(Clone, Default)]
struct TableScope {
    columns: Vec<f32>,
    width: Option<f32>,
    squeeze: Vec<crate::modal::ColumnSqueeze>,
}

thread_local! {
    static ACTIVE_TABLE: std::cell::RefCell<TableScope> =
        std::cell::RefCell::new(TableScope::default());
}

/// Runs `f` with one panel's table widths in scope: the dragged column widths
/// (`0` = natural) and the dragged dialog width, in pixels.
pub fn with_table_layout<R>(columns: &[u32], width: Option<u32>, f: impl FnOnce() -> R) -> R {
    with_table_layout_policy(columns, width, &[], f)
}

/// [`with_table_layout`], with the per-column give-way policy (B5) in scope.
pub fn with_table_layout_policy<R>(
    columns: &[u32],
    width: Option<u32>,
    squeeze: &[crate::modal::ColumnSqueeze],
    f: impl FnOnce() -> R,
) -> R {
    struct Restore(TableScope);
    impl Drop for Restore {
        fn drop(&mut self) {
            ACTIVE_TABLE.with(|cell| {
                *cell.borrow_mut() = self.0.clone();
            });
        }
    }
    let previous = ACTIVE_TABLE.with(|cell| {
        std::mem::replace(
            &mut *cell.borrow_mut(),
            TableScope {
                columns: columns.iter().map(|&w| w as f32).collect(),
                width: width.map(|w| w as f32),
                squeeze: squeeze.to_vec(),
            },
        )
    });
    let _restore = Restore(previous);
    f()
}

/// The give-way policy of the table in scope (empty when none was set).
pub fn table_squeeze_columns() -> Vec<crate::modal::ColumnSqueeze> {
    ACTIVE_TABLE.with(|cell| cell.borrow().squeeze.clone())
}

/// The dragged widths of a table's columns, as the layout sees them.
pub fn table_columns() -> Vec<f32> {
    ACTIVE_TABLE.with(|cell| cell.borrow().columns.clone())
}

/// The dragged width of a table dialog, if any.
pub fn table_width() -> Option<f32> {
    ACTIVE_TABLE.with(|cell| cell.borrow().width)
}

/// Whether each leading column was dragged by the person (`true` = keep its
/// width and do not rescale it).
pub fn table_fixed_columns() -> Vec<bool> {
    table_columns().iter().map(|&w| w > 0.0).collect()
}

/// Where the **column separators** of a table dialog's header are, as
/// `(x of the separator, index of the column it ends, that column's width)`,
/// for the header band `band` of a panel whose rows are `rows`.
pub fn table_separators(
    rows: &[crate::modal::ModalRow],
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
) -> Vec<(f32, usize, f32)> {
    let widths = choice_column_widths(rows, m);
    if widths.len() < 2 {
        return Vec::new();
    }
    let x0 = choice_cells_x(band, cfg);
    let room = (band.x + band.w - x0).max(0.0);
    let fixed = table_fixed_columns();
    let cells = choice_cell_layout_explicit(&widths, &fixed, room);
    cells
        .iter()
        .enumerate()
        .take(widths.len() - 1)
        .map(|(i, (dx, w))| (x0 + dx + w + TABLE_CELL_GAP * 0.5, i, *w))
        .collect()
}

/// The widest cell of every column over the table rows, without any dragged
/// width applied. One function for the painter, the panel's width and a
/// double-click on a separator (which fits the column to this width).
pub fn table_natural_columns(rows: &[crate::modal::ModalRow], m: &Measurer) -> Vec<f32> {
    let mut widths: Vec<f32> = Vec::new();
    for row in rows {
        let (crate::modal::ModalRow::Choice { label, .. }
        | crate::modal::ModalRow::ColumnHeader(label)) = row
        else {
            continue;
        };
        if !label.contains(crate::modal::CELL_SEPARATOR) {
            continue;
        }
        for (i, cell) in label.split(crate::modal::CELL_SEPARATOR).enumerate() {
            if widths.len() <= i {
                widths.push(0.0);
            }
            widths[i] = widths[i].max(m.width(&crate::modal::plain_cell(cell)));
        }
    }
    widths
}

/// The measured widths of the table's columns with the panel's dragged widths
/// applied (`0.0` keeps the column's own width).
pub fn choice_column_widths(rows: &[crate::modal::ModalRow], m: &Measurer) -> Vec<f32> {
    let mut widths = table_natural_columns(rows, m);
    for (i, dragged) in table_columns().into_iter().enumerate() {
        if dragged > 0.0 && i < widths.len() {
            widths[i] = dragged;
        }
    }
    widths
}

/// Where every cell of a table row starts (`dx` from the first cell's x) and
/// how wide it may be, in `room` pixels.
///
/// ## The **last** column keeps its own width
///
/// The last column of a table is the fact a person **cannot guess** — the
/// file a host comes from and the line it is on — and it is the one a long
/// alias used to squeeze to nothing: the leading columns took three quarters
/// of the room between them, whatever the last column needed, and a path
/// ellipsized to `C:\Users\…` says nothing about the file it came from.
///
/// So the last column keeps the width of its **own** widest cell, and the
/// leading columns share what is left of the room. A last column longer than
/// three fifths of the room is capped at that: a path may not take the room
/// the alias beside it needs.
///
/// ## A column that cannot show its **own header** names nothing
///
/// The leading columns are scaled down **together** when they do not fit, so
/// the room is shared and no single column eats it — and a scaled-down column
/// is cut, and the table's header is a **fixed word** (`Imported`, `Adresa`):
/// a header drawn as `Impo…` names no column at all, and a table has no
/// tooltip to say the rest of the word.
///
/// So the last column **gives up** the room the leading columns need — down
/// to a quarter of the room, which is the floor below which a column of
/// nothing is not a column — before any leading column is cut. The path in
/// the last column is ellipsized either way, and four pixels of it are worth
/// less than the name of the column beside it.
///
/// The leading columns are scaled down **together** when they do not fit, so
/// the room is shared and no single column eats it.
pub fn choice_cell_layout(widths: &[f32], room: f32) -> Vec<(f32, f32)> {
    choice_cell_layout_explicit(widths, &[], room)
}

/// [`choice_cell_layout`], with the columns a person dragged marked in `fixed`:
/// a fixed column keeps the width the person gave it and the other leading
/// columns give way instead, so the separator stays under the pointer.
pub fn choice_cell_layout_explicit(widths: &[f32], fixed: &[bool], room: f32) -> Vec<(f32, f32)> {
    let n = widths.len();
    let Some(lead) = n.checked_sub(1) else {
        return Vec::new();
    };
    let policy = table_squeeze_columns();
    if policy.len() == n
        && policy
            .iter()
            .any(|p| *p != crate::modal::ColumnSqueeze::Fixed)
    {
        return table_cell_layout_with_policy(widths, fixed, room, &policy);
    }
    let gaps = TABLE_CELL_GAP * lead as f32;
    // The last column's own width, capped at three fifths of the room.
    let mut last = widths[lead].min(((room - gaps) * 0.6).max(0.0));
    // What the leading columns may use between them.
    let mut budget = (room - gaps - last).max(0.0);
    let is_fixed = |i: usize| fixed.get(i).copied().unwrap_or(false);
    // The first column carries the fact the row is about (a key's type, a
    // host's name) and is never silently scaled down: it stays whole unless
    // the person dragged its separator themselves. A dragged column keeps the
    // width the person gave it for the same reason.
    let is_protected = |i: usize| i == 0 || is_fixed(i);
    let fixed_sum: f32 = (0..lead)
        .filter(|&i| is_protected(i))
        .map(|i| widths[i])
        .sum();
    let flex_sum: f32 = (0..lead)
        .filter(|&i| !is_protected(i))
        .map(|i| widths[i])
        .sum();
    let lead_sum: f32 = fixed_sum + flex_sum;
    // The room the leading columns would need to keep their own widths —
    // and their own **headers**.
    if lead_sum > budget {
        // The last column's floor: a quarter of the room. Below it the column
        // is not a column, and the leading columns are cut instead.
        // The last column (a comment, a path) gives way before the facts
        // do, down to 96 px.
        let floor = ((room - gaps) * 0.25).clamp(0.0, crate::design::fixed::TABLE_LAST_FLOOR);
        if lead_sum + gaps + floor <= room {
            last = (room - gaps - lead_sum).max(floor);
            budget = (room - gaps - last).max(0.0);
        }
    }
    let flex_budget = (budget - fixed_sum).max(0.0);
    let scale = if flex_sum > flex_budget && flex_sum > 0.0 {
        // A dragged column keeps its own width (the person chose it); only
        // the other leading columns are scaled down to make room.
        (flex_budget / flex_sum).min(1.0)
    } else {
        1.0
    };
    let mut out = Vec::with_capacity(n);
    let mut dx = 0.0;
    for (i, w) in widths[..lead].iter().enumerate() {
        let w = if is_protected(i) { *w } else { w * scale };
        out.push((dx, w));
        dx += w + TABLE_CELL_GAP;
    }
    out.push((dx, (room - dx).max(0.0)));
    out
}

/// The table layout with an explicit per-column give-way policy (B5):
/// fixed columns keep their width (type, account, status); the last column
/// gives way first (comment), then the middle-ellipsis columns (fingerprint).
fn table_cell_layout_with_policy(
    widths: &[f32],
    fixed: &[bool],
    room: f32,
    policy: &[crate::modal::ColumnSqueeze],
) -> Vec<(f32, f32)> {
    use crate::modal::ColumnSqueeze as S;
    let n = widths.len();
    let lead = n - 1;
    let gaps = TABLE_CELL_GAP * lead as f32;
    let budget = (room - gaps).max(0.0);
    let is_fixed_drag = |i: usize| fixed.get(i).copied().unwrap_or(false);
    let protected = |i: usize| policy[i] == S::Fixed || is_fixed_drag(i);
    let natural_sum: f32 = widths.iter().sum();
    let build = |column_widths: &[f32]| -> Vec<(f32, f32)> {
        let mut out = Vec::with_capacity(n);
        let mut dx = 0.0;
        let mut used = 0.0;
        for w in &column_widths[..lead] {
            out.push((dx, *w));
            dx += *w + TABLE_CELL_GAP;
            used += *w;
        }
        let last = if natural_sum <= budget {
            (budget - used).max(0.0)
        } else {
            column_widths[lead]
        };
        out.push((dx, last));
        out
    };
    if natural_sum <= budget {
        return build(widths);
    }
    let mut out_widths = widths.to_vec();
    let fixed_sum: f32 = (0..lead).filter(|&i| protected(i)).map(|i| widths[i]).sum();
    let flex_lead: Vec<usize> = (0..lead).filter(|&i| !protected(i)).collect();
    let flex_nat: f32 = flex_lead.iter().map(|&i| widths[i]).sum();
    let avail = (budget - fixed_sum).max(0.0);
    let flex_floor = |w: f32| crate::design::fixed::TABLE_LAST_FLOOR.min(w);
    let floors: f32 = flex_lead.iter().map(|&i| flex_floor(widths[i])).sum();
    let last_nat = widths[lead];
    let last_protected = protected(lead);
    // 1. The last column (comment/path) gives way first, down to its floor,
    //    while the flexible leading columns keep their natural width if they can.
    let mut last_w = last_nat;
    let flex_room: f32 = if last_protected {
        (avail - last_w).max(0.0)
    } else {
        let last_floor = flex_floor(last_nat);
        let after_flex = (avail - flex_nat).max(0.0);
        last_w = if after_flex >= last_nat {
            last_nat
        } else if after_flex >= last_floor {
            after_flex
        } else {
            last_floor
        };
        (avail - last_w).max(0.0)
    };
    // 2. Then the flexible leading columns (fingerprint) give way.
    if flex_nat > 0.0 {
        let scale = if flex_room >= floors && flex_nat > floors {
            ((flex_room - floors) / (flex_nat - floors)).clamp(0.0, 1.0)
        } else {
            (flex_room / flex_nat).clamp(0.0, 1.0)
        };
        for &i in &flex_lead {
            let floor = flex_floor(widths[i]);
            out_widths[i] = if flex_room >= floors {
                floor + (widths[i] - floor) * scale
            } else {
                widths[i] * scale
            };
        }
    }
    if !last_protected {
        // If even the floors did not fit, the last column keeps whatever room
        // is left rather than pushing a protected fact off the table.
        if last_w + flex_room > avail {
            last_w = (avail - flex_room.min(avail - last_w.min(avail))).max(0.0);
        }
        last_w = last_w.min(avail.max(last_w) + 1.0);
    }
    out_widths[lead] = last_w;
    build(&out_widths)
}

/// The width of the **marker** that says which item of a list is chosen, in px.
///
/// **A constant and not a setting**, for the reason [`MODAL_VALUE_GAP`] gives: it is
/// a part of how this one row is composed — a bar beside the chosen item's label —
/// and not a distance a person chooses.
///
/// It is the **tree's** selection bar, and the same width, because it is the same
/// mark: a bar of the accent colour at the left of the chosen line.
pub(super) const MODAL_LIST_MARKER_PX: f32 = crate::design::fixed::LIST_MARKER;

/// The **frame's** inset from the panel's content edge, in px.
///
/// A list's frame does **not** hug the panel's content edge: it stands at the
/// **same content inset a field has**, so a list and a field in one panel
/// begin at the same place. The focus ring is drawn around this frame, and
/// the rows' text stands **inside** it.
pub(super) const MODAL_LIST_FRAME_INSET: f32 = crate::design::fixed::LIST_FRAME_INSET;

/// The inset of a list item's **text** from the list's frame, in px.
///
/// **Twelve pixels** on **both** sides: the row text touched the frame — the
/// *Keybindings* panel's first row began three pixels from the ring, and the
/// AI palette's and the command palette's rows did the same. A row of text
/// that touches the frame reads as a label of the frame and not as a row of
/// the list.
pub(super) const MODAL_LIST_INSET: f32 = crate::design::fixed::LIST_INSET;

/// The bands of the items a list row draws, with each item's own index.
///
/// ## The **one** geometry, and both the painter and the hit map call it
///
/// For the reason [`modal_button_bands`] gives: an item drawn at `y` and clicked at
/// `y + 4` is a window where clicking an item does nothing, and no screenshot
/// reveals it. So the bands come from the row's own band and the **line height**,
/// and both sides read this function.
///
/// The list's **frame** — the band the focus ring is drawn around.
///
/// The frame does **not** hug the panel's content edge: it stands at the **same
/// content inset a field has**, so a list and a field in one panel begin at the
/// same place. The painter draws the ring around this band and the hit map gives
/// the items their bands inside it, so the ring and the rows cannot disagree about
/// where the list is.
pub fn modal_list_frame(row: &Band) -> Band {
    Band::at(
        row.x + MODAL_LIST_FRAME_INSET,
        row.y,
        (row.w - MODAL_LIST_FRAME_INSET * 2.0).max(0.0),
        row.h,
    )
}

/// How many items a list row shows: as many as its band holds (more in a window
/// the person made taller, fewer in a short one).
pub fn modal_list_visible_in(m: &Measurer, band: &Band, visible: usize) -> usize {
    let line_h = (m.px * 1.85).round().max(m.line_height().max(1.0));
    let fits = ((band.h + 0.01) / line_h).floor() as usize;
    if fits == 0 {
        visible
    } else {
        fits
    }
}

/// The items of a list row, with each item's own index.
///
/// The items that are **not** on the screen are not in the answer: the list's own
/// scroll decides which items are drawn, and a band for an item that is not drawn
/// is a click that does nothing.
///
/// `bar_w` is the room the list's **scrollbar** takes from the items — zero when
/// the list fits and no bar is drawn. The items stop before the bar, so a
/// detail drawn at the items' right edge does not run under the thumb.
pub fn modal_list_item_bands(
    m: &Measurer,
    row: &Band,
    count: usize,
    scroll: usize,
    visible: usize,
    bar_w: f32,
) -> Vec<(usize, Band)> {
    // The item's line is the **row's** own line: the row's band is `lines` row heights
    // tall, so one item occupies `row.h / lines` and the list fills its row rather
    // than hugging its top with the padding below. The painter and the hit map both
    // read this function, so an item is clicked where it is drawn.
    let line_h = (m.px * 1.85).round().max(m.line_height().max(1.0));
    // The items stand **inside** the list's frame — the frame is the field's
    // own content inset inside the panel's content edge.
    let frame = modal_list_frame(row);
    let items_w = (frame.w - bar_w.max(0.0)).max(0.0);
    let mut out = Vec::new();
    for i in 0..visible {
        let index = scroll + i;
        if index >= count {
            break;
        }
        out.push((
            index,
            Band::at(frame.x, row.y + line_h * i as f32, items_w, line_h),
        ));
    }
    out
}

/// The **scrollbar** of a list row — the **thumb's** band, or `None` when the
/// list fits and no bar is drawn.
///
/// ## Why a list needs one
///
/// A list that shows **8 of 58** items and says nothing about the other fifty is
/// a list a person cannot read: the panel looks like a list of eight. The
/// scrollbar is the list's own answer — the same bar the terminal's grid and
/// the Settings page draw, in the same width (`ui.scrollbar_width`).
///
/// ## Where it stands
///
/// Inside the list's **frame**, at its right edge — the frame is the field's own
/// content inset inside the panel's content edge, and a bar that stood on the
/// panel's edge would be a bar of the panel and not of the list.
///
/// ## The thumb's arithmetic
///
/// The thumb is as tall as the **fraction of the list that is on the screen**,
/// and it stands where the **scroll** is: at the top of the track for the first
/// page and at the bottom for the last. A thumb that is a fixed size would say
/// nothing about how much is left.
pub fn modal_list_scrollbar(
    cfg: &ChromeConfig,
    row: &Band,
    count: usize,
    scroll: usize,
    visible: usize,
) -> Option<Band> {
    if count <= visible.max(1) || visible == 0 {
        return None;
    }
    let frame = modal_list_frame(row);
    let w = modal_list_scrollbar_width(cfg);
    let track_h = frame.h;
    let thumb_h = (track_h * visible as f32 / count as f32)
        .max(crate::design::fixed::LIST_THUMB_MIN)
        .min(track_h);
    let travel = track_h - thumb_h;
    let max_scroll = count.saturating_sub(visible);
    let y = if max_scroll == 0 {
        frame.y
    } else {
        frame.y + travel * (scroll.min(max_scroll) as f32 / max_scroll as f32)
    };
    Some(Band::at(frame.x + frame.w - w, y, w, thumb_h))
}

/// The width a list row's **scrollbar** takes from its items, in pixels.
///
/// The window's own scrollbar width (`ui.scrollbar_width`), and never less than
/// four — a bar thinner than that cannot be seen.
pub fn modal_list_scrollbar_width(cfg: &ChromeConfig) -> f32 {
    cfg.scrollbar_width
        .max(crate::design::fixed::LIST_BAR_MIN_W)
}

/// Everything a list row's drawing needs beside the panel's own geometry.
///
/// **A struct and not seven more arguments**, for the reason
/// [`ModalButtonRow`] gives: they are one fact — *this row* — and passed
/// separately they can be crossed (the `selected` of one list and the `scroll`
/// of another is a list that marks the wrong item).
pub(super) struct ModalListRow<'a> {
    /// The items, in the order they are drawn.
    pub(super) items: &'a [crate::modal::ListItem],
    /// Which item is chosen.
    pub(super) selected: usize,
    /// Which item is the first one drawn.
    pub(super) scroll: usize,
    /// How many items are drawn at once.
    pub(super) visible: usize,
    /// What the list says when it has no items.
    pub(super) empty: &'a str,
    /// Whether the **row** has the keyboard.
    pub(super) focused_row: bool,
}

/// Everything a **labelled** row's drawing needs beside the panel's own geometry.
///
/// A struct and not four more arguments, for the reason [`ModalListRow`] gives:
/// they are one fact — *this row* — and passed separately they can be crossed.
pub(super) struct LabelledRow<'a> {
    /// What the row is **about**.
    pub(super) label: &'a str,
    /// What the row **says**.
    pub(super) value: &'a str,
    /// The **label column** of a panel that is not a form.
    pub(super) label_column: f32,
    /// The form's own columns, when the panel **is** a form.
    pub(super) columns: Option<&'a crate::form_page::FormColumns>,
}

/// Draws a **labelled** row: the label in the label column, the value in the
/// control column.
///
/// ## The **one** label column
///
/// The label stands at the **row's** left edge — the label column's own edge —
/// and the value at the **control column's** x, wrapped to that column's width.
/// A form too narrow for both puts the value **under** the label, on the row's
/// **second** line, and the row is two lines tall — the same rule the form
/// pages keep.
pub(super) fn paint_modal_labelled(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    row: LabelledRow<'_>,
) {
    let LabelledRow {
        label,
        value,
        label_column,
        columns,
    } = row;
    let tokens = crate::look::FormTokens::from(cfg);
    let row_h = super::modal::modal_line_h(cfg);
    let stacked = columns.is_some_and(|columns| columns.stacked);
    // The **label column** and the **control column**: the form's own when the
    // panel is a form, and the panel's per-group column when it is not.
    let (label_x, value_x, value_w) = match columns {
        Some(columns) => (band.x, band.x + columns.control_x(), columns.control_room()),
        None => (
            band.x,
            band.x + label_column,
            (band.x + band.w - (band.x + label_column)).max(0.0),
        ),
    };
    let first = Band::at(band.x, band.y, band.w, row_h);
    let label_y = text_y(&first, m).round();
    c.labels.push(Label {
        x: label_x,
        y: label_y,
        text: m.ellipsize(label, (value_x - label_x - MODAL_VALUE_GAP).max(0.0)),
        color: tokens.label,
        face: FaceId::UI,
        px: m.px,
    });
    // The **value**: in the control column, wrapped to that column's width —
    // and **under the label** when the form is too narrow for both.
    let value_y = if stacked {
        text_y(&Band::at(band.x, band.y + row_h, band.w, row_h), m).round()
    } else {
        label_y
    };
    for (k, line) in wrap_row_text(m, value, value_w).into_iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        c.labels.push(Label {
            x: value_x,
            y: value_y + row_h * k as f32,
            text: line,
            color: tokens.label,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// Draws a **list** row: one item per line, of which one is chosen.
///
/// ## The chosen item is marked **twice**
///
/// With the **accent bar** at the left of its line — the tree's own selection mark,
/// the same width and the same colour — and with its label in `text_primary` where
/// the others are in `text_muted`. One of the two is a colour and the other is a
/// colour too, but the bar is a **mark** and the brightness is a shade, and a person
/// who cannot tell the two apart still sees the bar.
///
/// ## The **detail** is on the right
///
/// The label is what the item **is** and the detail is what else is true about it,
/// and the detail is right-aligned so that a column of details is a column — the
/// same rule the context menu's key hints follow.
pub(super) fn paint_modal_list(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    row: ModalListRow<'_>,
) {
    let ModalListRow {
        items,
        selected,
        scroll,
        visible,
        empty,
        focused_row,
    } = row;
    // A window taller than the list's own rows shows more of them.
    let visible = modal_list_visible_in(m, band, visible);
    if focused_row {
        // The focused row's plate is `surface_for(Focused)`'s own answer — an `accent`
        // border and no fill — the same rule every focusable row of the window obeys.
        //
        // The ring is drawn around the list's **frame** and not around the row's whole
        // band: the frame is the field's own content inset inside the panel's content
        // edge, and the rows' text stands twelve pixels inside the frame.
        focus_ring(c, &modal_list_frame(band), cfg);
    }
    // The frame: one hairline in the divider colour, as wide as the fields and
    // the section dividers.
    c.rects.push(Rect {
        x: modal_list_frame(band).x,
        y: band.y,
        w: modal_list_frame(band).w,
        h: band.h,
        color: [0.0; 4],
        radius: design_tokens(cfg).radius.control,
        border: crate::look::FormTokens::from(cfg).hairline,
        border_color: crate::look::FormTokens::from(cfg).divider,
    });
    let bar_w = if modal_list_scrollbar(cfg, band, items.len(), scroll, visible).is_some() {
        modal_list_scrollbar_width(cfg)
    } else {
        0.0
    };
    let bands = modal_list_item_bands(m, band, items.len(), scroll, visible, bar_w);
    if bands.is_empty() {
        // An **empty** list says so in **its own** sentence: the row carries
        // it, because one sentence for every list in the program is the
        // defect. A blank line reads as a panel that failed
        // to draw.
        c.labels.push(Label {
            x: band.x,
            y: text_y(band, m),
            text: empty.to_string(),
            color: cfg.text_muted,
            face: FaceId::UI,
            px: m.px,
        });
        return;
    }
    for (index, line) in bands {
        let Some(item) = items.get(index) else {
            continue;
        };
        let chosen = index == selected;
        if chosen {
            fill(
                c,
                &Band::at(line.x, line.y, MODAL_LIST_MARKER_PX, line.h),
                cfg.accent,
            );
        }
        let label_x = line.x + MODAL_LIST_INSET;
        let detail_w = if item.detail.is_empty() {
            0.0
        } else {
            m.width(&item.detail)
        };
        let room =
            (line.x + line.w - label_x - detail_w - MODAL_VALUE_GAP - MODAL_LIST_INSET).max(0.0);
        c.labels.push(Label {
            x: label_x,
            y: text_y(&line, m),
            text: m.ellipsize(&item.label, room),
            color: if chosen {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: FaceId::UI,
            px: m.px,
        });
        if !item.detail.is_empty() {
            c.labels.push(Label {
                x: line.x + line.w - detail_w - MODAL_LIST_INSET,
                y: text_y(&line, m),
                text: item.detail.clone(),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }
    // The list's **scrollbar**: the thumb, and the track it stands in.
    //
    // A list that shows eight of its fifty-eight items and says nothing about
    // the other fifty is a list of eight — and the bar is the list's own
    // answer, in the window's own scrollbar width.
    if let Some(thumb) = modal_list_scrollbar(cfg, band, items.len(), scroll, visible) {
        let frame = modal_list_frame(band);
        let track = Band::at(thumb.x, frame.y, thumb.w, frame.h);
        fill(c, &track, cfg.surface_2);
        fill(c, &thumb, cfg.border);
    }
}

/// The gap between a select row's value and its arrows, in px.
///
/// **A constant and not a setting**, for the reason [`MODAL_VALUE_GAP`] gives: this
/// is a part of how this one row is composed — a space between a word and the
/// mark beside it — not a distance a person chooses.
/// A select's text starts as far inside its frame as a text field's does.
pub(super) fn select_inset(cfg: &ChromeConfig) -> f32 {
    cfg.density.pad_px(cfg.spacing_unit)
}

/// Where each button of a panel's buttons row sits.
///
/// ## **The one** geometry, and both the painter and the hit map call it
///
/// A button drawn at `x` and clicked at `x + 4` is a window where clicking does nothing
/// and no screenshot reveals it — the failure this map exists to make impossible (see
/// [`HitMap`]). So the widths come from [`Measurer::width`] of the labels, the buttons
/// run left to right from the row's own band, and both sides read this function.
///
/// Buttons that do not fit inside the row are **dropped**, not squeezed: a button
/// narrower than its own label is a button whose text is cut off, and a dialog with no
/// room is one the caller built wrong.
pub fn modal_button_bands(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    buttons: &[crate::modal::ModalButton],
) -> Vec<Band> {
    modal_button_bands_in(m, cfg, row, buttons, false)
}

/// The **gap between two lines of buttons**, in pixels.
///
/// A foot that does not fit on one line wraps onto a **second** one, and the
/// two lines are eight pixels apart — the same air a row of the panel's own
/// text has between it and the next.
pub const BUTTON_LINE_GAP: f32 = crate::design::fixed::BUTTON_LINE_GAP;

/// Whether a row of buttons is the panel's **foot**.
///
/// The **last** row of buttons is the foot — and so is a row whose buttons all
/// say they are in a foot, which is how a caller marks a foot that is not the
/// last row.
///
/// ## Why the answer is asked **once**
///
/// Because the foot is painted in the **role order** and the other rows are
/// painted in the caller's order, and a row that is sometimes one and
/// sometimes the other would be painted in two orders.
pub(super) fn row_is_foot(buttons: &[crate::modal::ModalButton], is_foot: bool) -> bool {
    crate::modal::row_is_foot(buttons, is_foot)
}

/// The order a row of buttons is **packed** in — the paint order of a foot and
/// the caller's own order for every other row.
///
/// The paint order of a foot is the **stable partition** of the roles
/// ([`crate::modal::button_paint_order`]): the **Primary** one first, then the
/// ordinary buttons, then the plain **Danger** ones.
pub(super) fn button_pack_order(
    buttons: &[crate::modal::ModalButton],
    is_foot: bool,
) -> Vec<usize> {
    if row_is_foot(buttons, is_foot) {
        crate::modal::button_paint_order(buttons)
    } else {
        (0..buttons.len()).collect()
    }
}

/// How many **lines** a row of buttons takes in `available` pixels.
///
/// The buttons keep their **own order** and a line is closed when the next
/// button does not fit on it — the greedy packing a person expects when a row
/// of actions is too wide for the space it has.
///
/// ## Why **no button is ever dropped**
///
/// Because a dropped button is a button that is not on the screen and not in
/// the hit map: the *Syntax definition*'s foot lost *Export* and *Save* at
/// 800×600 — and a form that cannot be saved is a form that cannot be used. A
/// button that does not fit **wraps**; it does not disappear.
///
/// ## Why the **paint order** and not the caller's order
///
/// Because the foot is painted in the role order and the packing must be the
/// packing of what is **painted**: a foot whose height was counted with one
/// order and drawn in another wraps on a different line.
pub fn button_lines(
    m: &Measurer,
    cfg: &ChromeConfig,
    buttons: &[crate::modal::ModalButton],
    available: f32,
) -> usize {
    button_pack_lines(m, cfg, buttons, available).len()
}

/// A button's width: its label plus the token's padding, at least the token's
/// minimum; a **compact** inline action takes the inline tokens.
pub(super) fn button_width(
    m: &Measurer,
    tokens: &crate::look::FormTokens,
    b: &crate::modal::ModalButton,
) -> f32 {
    let (pad, min_w) = if b.compact {
        (tokens.inline_button_pad, tokens.inline_button_min_w)
    } else {
        (tokens.button_pad, tokens.button_min_w)
    };
    (m.width(&b.label) + pad * 2.0).max(min_w)
}

/// The **lines** a row of buttons is packed into — the buttons' own indices,
/// line by line.
///
/// The buttons keep their **paint order** and a line is closed when the next
/// button does not fit on it: the greedy packing a person expects when a row
/// of actions is too wide for the space it has.
///
/// **Nothing is ever dropped**: a button that does not fit **wraps** onto the
/// next line.
pub fn button_pack_lines(
    m: &Measurer,
    cfg: &ChromeConfig,
    buttons: &[crate::modal::ModalButton],
    available: f32,
) -> Vec<Vec<usize>> {
    let tokens = crate::look::FormTokens::from(cfg);
    let gap = tokens.button_gap;
    let width_of = |b: &crate::modal::ModalButton| button_width(m, &tokens, b);
    if buttons.is_empty() {
        return Vec::new();
    }
    let order = button_pack_order(buttons, true);
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut used = 0.0f32;
    for index in order {
        let w = width_of(&buttons[index]);
        let extra = if current.is_empty() {
            w
        } else {
            (if buttons[index].separated {
                crate::design::tokens(cfg).spacing.xl
            } else {
                gap
            }) + w
        };
        if !current.is_empty() && used + extra > available + 0.01 {
            lines.push(std::mem::take(&mut current));
            used = w;
        } else {
            used += extra;
        }
        current.push(index);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// How many **band lines** a row of buttons takes in `available` pixels.
///
/// The band's height is a whole number of **rows** — the panel's rows are
/// counted in lines, and a row that is taller than the rest would need a
/// second arithmetic for its height. So the buttons' own height (the lines of
/// buttons **and** the eight pixels between them) is rounded **up** to the
/// next whole row, and the buttons are centred in the band the rows leave.
pub fn buttons_row_band_lines(
    m: &Measurer,
    cfg: &ChromeConfig,
    buttons: &[crate::modal::ModalButton],
    available: f32,
) -> usize {
    let lines = button_lines(m, cfg, buttons, available);
    if lines == 0 {
        return 0;
    }
    let tokens = crate::look::FormTokens::from(cfg);
    let row_h = super::modal::modal_line_h(cfg);
    let total = lines as f32 * tokens.button_h + (lines as f32 - 1.0) * BUTTON_LINE_GAP;
    ((total / row_h).ceil() as usize).max(1)
}

/// The same bands, and whether this row is the panel's **foot**.
///
/// ## Why the foot is a **fact of the row** and not of the buttons
///
/// Because a foot is the panel's **last** row of buttons and every panel's foot
/// is right-aligned. A caller that had to mark its own foot would be a second
/// answer to "where does a panel's foot start", and the panels that forgot it
/// would have their buttons on the left — which is exactly what the real window
/// showed.
///
/// The `in_foot` flag on a button is still read: a button that says it is in a
/// foot is right-aligned **whatever** row it is in, and a button that does not
/// is right-aligned when its row is the foot. The two rules agree on the foot
/// and the flag covers the rest.
///
/// ## Why a button is **wrapped** and not **dropped**
///
/// So the buttons keep their order, a line is closed when the next button does
/// not fit on it, and the **second** line stands **eight pixels** below the
/// first. The foot is right-aligned on **every** line, so the primary action —
/// the last button of the list — is the **bottom-right** one.
pub fn modal_button_bands_in(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    buttons: &[crate::modal::ModalButton],
    is_foot: bool,
) -> Vec<Band> {
    modal_button_spots_in(m, cfg, row, buttons, is_foot)
        .into_iter()
        .map(|(_, band)| band)
        .collect()
}

/// The bands of a row of buttons, **with each button's own index**.
///
/// ## Why the index travels with the band
///
/// Because a foot is painted in the **role order** and the caller's own vector
/// is in **its** order: the band at the left of the foot is not the button at
/// index `0`. The painter needs the button's **label** and **role**, and the hit
/// map needs the button's **number** — and both are the caller's index, so it
/// travels with the band.
///
/// The pairs come in the **painted** order, so the `k`-th pair is the `k`-th
/// button on the screen — which is what the keyboard's order follows.
pub fn modal_button_spots_in(
    m: &Measurer,
    cfg: &ChromeConfig,
    row: &Band,
    buttons: &[crate::modal::ModalButton],
    is_foot: bool,
) -> Vec<(usize, Band)> {
    // The **foot's** buttons stand together at the row's right edge, in their
    // own order (the primary action last); the others run from the left.
    //
    // Every button is **framed at rest** now, so what the flag says is only
    // *where the button sits* — the foot's right edge or the row's left one.
    let tokens = crate::look::FormTokens::from(cfg);
    let gap = tokens.button_gap;
    // The button's **height** is the token's own — `round(font_px × 2.0)`
    // — and the button is **centred** in its row, so a row that
    // is taller than a button has air above and below it rather than a button
    // stretched to the row's height.
    let h = tokens.button_h.min(row.h);
    let width_of = |b: &crate::modal::ModalButton| button_width(m, &tokens, b);
    // A button is in the foot when it says so **or** when its row is the foot.
    let in_foot = |b: &crate::modal::ModalButton| is_foot || b.in_foot;
    // The **paint order**: a foot is packed in the role order — the left
    // group first, then the **Primary**, the **destructive primary** and the
    // ordinary buttons — and every other row in the caller's own order.
    let order = button_pack_order(buttons, is_foot);
    // The foot's **two groups**: the whole-window commands at the left edge
    // and the panel's own answers at the right. A row that is not the foot
    // has no left group.
    let left_group: Vec<usize> = order
        .iter()
        .copied()
        .filter(|index| is_foot && buttons[*index].foot_left)
        .collect();
    let right_group: Vec<usize> = order
        .iter()
        .copied()
        .filter(|index| !(is_foot && buttons[*index].foot_left))
        .collect();
    // The **lines**: the buttons keep their own order and a line is closed
    // when the next one does not fit on it. **Nothing is dropped.**
    let pack = |group: &[usize]| -> Vec<Vec<usize>> {
        let mut lines: Vec<Vec<usize>> = Vec::new();
        let mut current: Vec<usize> = Vec::new();
        let mut used = 0.0f32;
        for index in group {
            let b = &buttons[*index];
            let w = width_of(b);
            let extra = if current.is_empty() {
                w
            } else {
                (if b.separated {
                    crate::design::tokens(cfg).spacing.xl
                } else {
                    gap
                }) + w
            };
            if !current.is_empty() && used + extra > row.w + 0.01 {
                lines.push(std::mem::take(&mut current));
                used = w;
            } else {
                used += extra;
            }
            current.push(*index);
        }
        if !current.is_empty() {
            lines.push(current);
        }
        lines
    };
    let left_lines = pack(&left_group);
    let right_lines = pack(&right_group);
    // The **lines' own height** — the buttons and the eight pixels between
    // them — and the place the first line starts at: the group is **centred**
    // in the row, so a row taller than the buttons has air above and below.
    // The two groups share a line only when they fit on it **together**; a
    // foot too narrow for both stacks the right group under the left one (the
    // same count `button_pack_lines` makes for the row's height), instead of
    // drawing the two over each other.
    let gap_before = |b: &crate::modal::ModalButton| {
        if b.separated {
            crate::design::tokens(cfg).spacing.xl
        } else {
            gap
        }
    };
    let group_w = |group: &[usize]| -> f32 {
        group.iter().map(|i| width_of(&buttons[*i])).sum::<f32>()
            + group
                .iter()
                .skip(1)
                .map(|i| gap_before(&buttons[*i]))
                .sum::<f32>()
    };
    let stacked = !left_group.is_empty()
        && !right_group.is_empty()
        && group_w(&left_group) + gap + group_w(&right_group) > row.w + 0.01;
    let right_first_line = if stacked { left_lines.len() } else { 0 };
    let line_count = if stacked {
        left_lines.len() + right_lines.len()
    } else {
        left_lines.len().max(right_lines.len())
    };
    let total_h = line_count as f32 * h + (line_count as f32 - 1.0) * BUTTON_LINE_GAP;
    let first_y = row.y + (row.h - total_h) * 0.5;
    let mut out = Vec::with_capacity(buttons.len());
    // The **left group** stands at the row's left edge.
    for (line_index, line) in left_lines.iter().enumerate() {
        let y = first_y + line_index as f32 * (h + BUTTON_LINE_GAP);
        let mut x = row.x;
        for (pos, index) in line.iter().enumerate() {
            let b = &buttons[*index];
            let w = width_of(b).min(row.w.max(0.0));
            if w > 0.0 {
                out.push((*index, Band::at(x, y, w, h)));
            }
            let gap_after = line
                .get(pos + 1)
                .map_or(0.0, |next| gap_before(&buttons[*next]));
            x += w + gap_after;
        }
    }
    for (line_index, line) in right_lines.iter().enumerate() {
        let y = first_y + (right_first_line + line_index) as f32 * (h + BUTTON_LINE_GAP);
        // The line's own width, and where it starts: the **foot**'s lines are
        // right-aligned and the others run from the left.
        let line_w: f32 = line
            .iter()
            .map(|index| width_of(&buttons[*index]))
            .sum::<f32>()
            + line
                .iter()
                .skip(1)
                .map(|index| gap_before(&buttons[*index]))
                .sum::<f32>();
        let right = line.iter().all(|index| in_foot(&buttons[*index]));
        let mut x = if right {
            (row.x + row.w - line_w).max(row.x)
        } else {
            row.x
        };
        for (pos, index) in line.iter().enumerate() {
            let b = &buttons[*index];
            // A button **wider than the row** is cut to the row's width: a
            // plate that runs past the frame is a plate outside the panel,
            // and the painter ellipsizes the label to whatever room the
            // plate has.
            let w = width_of(b).min(row.w.max(0.0));
            if w > 0.0 {
                out.push((*index, Band::at(x, y, w, h)));
            }
            let gap_after = line
                .get(pos + 1)
                .map_or(0.0, |next| gap_before(&buttons[*next]));
            x += w + gap_after;
        }
    }
    out
}

/// Draws a dialog's buttons, and the edge on the one `Enter` would press.
///
/// ## The five looks come from [`crate::look`], and only the selection is ours
///
/// Hover and pressed are [`crate::look::interaction_of`]'s answer for the button's own
/// [`Hit::ModalButton`], and the **selected** one gets [`crate::look::surface_for`]'s
/// `Focused` — no fill, an `accent` border — when the row has the keyboard.
///
/// **The ring only while the row has the keyboard.** A dialog that is scrolled with the
/// buttons row off the keyboard, or a panel whose focus landed on a field, draws the
/// buttons at rest; otherwise a dialog would show a "default" the keyboard would not
/// press.
/// Everything a dialog's buttons row needs besides its geometry.
///
/// **A struct and not four more arguments**, for the reason it is worth naming: the four
/// are one fact — *this row* — and passed separately they can be crossed by accident
/// (`selected` is an index into `buttons`, `ordinal` is not, and nothing in a call site
/// says which is which). With one value there is one way to hand them over.
pub(super) struct ModalButtonRow<'a> {
    /// The row's own buttons, in the order they are drawn.
    pub(super) buttons: &'a [crate::modal::ModalButton],
    /// Which one `Enter` would press.
    pub(super) selected: usize,
    /// Whether the **row** has the keyboard. A panel whose focus is on a field draws its
    /// buttons at rest, because it would otherwise draw a "default" the keyboard will
    /// not press.
    pub(super) focused_row: bool,
    /// The panel-wide number of this row's **first** button, which is the numbering
    /// [`crate::modal::Modal::button_at`] counts with and the one the hit map gives
    /// [`Hit::ModalButton`].
    pub(super) ordinal: usize,
    /// Whether this row is the panel's **foot** — the last row, when it is a row
    /// of buttons. The foot stands on a **rule** and the rule is drawn from the
    /// buttons' own bands, so it is the rule the buttons actually stand on and
    /// not the row's own top edge.
    pub(super) is_foot: bool,
}

/// The band of a **secondary button** whose label is `label`, in a row that is
/// `room` wide and starts at `x`.
///
/// ## Why the button has a **size** at all
///
/// A word with no plate is a word, not a button, and a person cannot tell what
/// is pressable.
///
/// The **height** is the token's `button_h` — `round(font_px × 2.0)`, the same
/// number the modal buttons and the fields use — and the **width** is the
/// label's own width plus the token's `button_pad` on each side, at least
/// `button_min_w` (eighty-eight pixels).
///
/// ## Why the row may narrow it
///
/// Because a row of four buttons in a narrow sidebar cannot hold four
/// eighty-eight-pixel plates, and a button that is squeezed to nothing is a
/// button nobody sees. When the row is too narrow the **minimum** is the
/// label's own width plus eight pixels on each side: the label still fits and
/// the plate still says "this is a button".
pub fn secondary_button_band(
    m: &Measurer,
    cfg: &ChromeConfig,
    label: &str,
    x: f32,
    y: f32,
    room: f32,
) -> Band {
    let tokens = crate::look::FormTokens::from(cfg);
    let text_w = m.width(label);
    // The narrowest plate that still holds the label: the label's own width
    // and eight pixels of air on each side.
    let narrow = text_w + 2.0 * crate::design::tokens(cfg).spacing.sm;
    let wanted = (text_w + 2.0 * tokens.button_pad).max(tokens.button_min_w);
    let w = wanted.min(room).max(narrow.min(room)).max(0.0);
    Band::at(x, y, w, tokens.button_h)
}

/// Draws a **secondary button**: the `btn2_fill` plate, a **one** pixel
/// `divider` rim, the theme's corner radius and the label at the token's
/// `button_pad`.
///
/// ## Why this is **one** function
///
/// The **look** is [`crate::look::button_look`]'s — the same table the modal
/// buttons read — so a `Secondary` in a sidebar and a `Secondary` in a panel
/// are the same picture.
///
/// ## Why the label is **left** aligned
///
/// Because a button's label stands at the token's `button_pad` from the plate's
/// left edge, and that is where every other button's label stands. The one
/// exception is the tunnel row's action, whose word is **centred** — and that
/// one says so with [`paint_secondary_button_centred`].
pub fn paint_secondary_button(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    hit: &Hit,
    state: &ChromeState<'_>,
) {
    paint_secondary_button_at(c, cfg, m, band, label, hit, state, true, true);
}

/// The same button, **enabled** or **disabled**.
///
/// A button that cannot be pressed is **drawn** in the disabled look: the
/// disabled fill, a one pixel `divider` rim and the disabled text — and
/// **never** a hover look, because a control that lights up under the
/// pointer and does nothing is the defect the disabled look exists to
/// remove.
///
/// The button is still a **target**: a person must be able to see that the
/// action exists and that it is not available yet.
// The drawing boundary mirrors the shared painter's context and geometry;
// keeping those inputs together preserves the common button styling.
#[allow(clippy::too_many_arguments)]
pub fn paint_secondary_button_enabled(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    hit: &Hit,
    state: &ChromeState<'_>,
    enabled: bool,
) {
    paint_secondary_button_at(c, cfg, m, band, label, hit, state, true, enabled);
}

/// The same button with its label **centred** in the plate.
///
/// The tunnel row's action is the one that needs it: its plate stands at the
/// row's **right** edge, and a person aiming at the row's right-hand label
/// aims at the plate's far edge — which is where the sidebar's resize grip
/// is.
pub fn paint_secondary_button_centred(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    hit: &Hit,
    state: &ChromeState<'_>,
) {
    paint_secondary_button_at(c, cfg, m, band, label, hit, state, true, true);
}

/// The one painter both of the above read.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly instead of reading a struct of globals; the signature is the state"
)]
pub(super) fn paint_secondary_button_at(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    hit: &Hit,
    state: &ChromeState<'_>,
    centred: bool,
    enabled: bool,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let look = crate::look::button_look(
        crate::modal::ButtonRole::Secondary,
        crate::look::interaction_of(hit, state, enabled),
        &tokens,
    );
    plate_with_radius_and_width(c, band, &look, cfg, cfg.corner_radius, tokens.hairline);
    // The **air** on each side of the label is the token's `button_pad` — and
    // **less** than that when the plate cannot hold it.
    //
    // Because a row that is too narrow gets a plate of the **label's own width
    // plus eight pixels on each side**, and a painter that reserved the
    // token's fourteen pixels on each side would ellipsize a label that fits:
    // the four macros panel's buttons are `Record`, `Stop`, `Play` and
    // `Delete`, and their plates are as narrow as their words — so the words
    // must fit.
    let text_w = m.width(label);
    // A compact inline action is sized with the inline padding, so the label's room
    // must not reserve more than that or it would be ellipsized in its own plate.
    let pad = tokens
        .button_pad
        .min(tokens.inline_button_pad)
        .min((band.w - text_w) * 0.5)
        .max(0.0);
    let text = m.ellipsize(label, (band.w - 2.0 * pad).max(0.0));
    let x = if centred {
        band.x + (band.w - m.width(&text)).max(0.0) * 0.5
    } else {
        band.x + pad
    };
    c.labels.push(Label {
        x,
        y: text_y(band, m),
        text,
        color: look.text,
        face: FaceId::UI,
        px: m.px,
    });
}

/// Draws a **selected row** of a list: the `surface_3` plate, the theme's
/// corner radius and — on the selected row — the **three pixel** `accent` bar
/// on the left edge, inset two pixels from the row's top and bottom.
///
/// ## Why one painter
///
/// The Settings side menu had it right already, and this is that painter.
pub fn paint_selected_row(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    band: &Band,
    selected: bool,
    hovered: bool,
    accent: Option<&Band>,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let look = crate::look::selected_row_look(selected, hovered, &tokens);
    if let Some(fill) = look.fill {
        c.rects
            .push(Rect::solid(band.x, band.y, band.w, band.h, fill).rounded(cfg.corner_radius));
    }
    // The **accent bar**: three pixels wide, inside the plate, two pixels in
    // from the top and the bottom.
    if selected {
        if let Some(bar) = accent {
            fill(c, bar, cfg.accent);
        }
    }
}

pub(super) fn paint_modal_buttons(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    row: &Band,
    spec: ModalButtonRow<'_>,
    state: &ChromeState<'_>,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let pad = tokens.button_pad;
    // The foot's one rule is drawn by `paint_modal` from the geometry's
    // `foot_rule`; a second one here stood four pixels from it.
    for (index, band) in modal_button_spots_in(m, cfg, row, spec.buttons, spec.is_foot) {
        let button = &spec.buttons[index];
        let hit = crate::chrome::Hit::ModalButton(spec.ordinal + index);
        // The button's **role** decides what it looks like, and the hit's
        // **state** decides which of the role's five looks it is. Two facts, and
        // the painter reads both: a role that carried its own hover would need a
        // second table, and a state that carried its own fill would be a second
        // answer to "what does a button look like".
        //
        // A **disabled** button is drawn in the disabled look and **never** in a
        // hover one: a control that lights up under the
        // pointer and does nothing is the defect the disabled look removes.
        let interaction = crate::look::interaction_of(&hit, state, button.enabled);
        // The **filled** danger belongs to the one case the design system gives
        // it: the primary action of a destructive confirm.
        let look = if button.role == crate::modal::ButtonRole::Danger && button.destructive_primary
        {
            crate::look::danger_filled_look(interaction, &tokens)
        } else {
            crate::look::button_look(button.role, interaction, &tokens)
        };
        // The button is **one** rounded plate with a **one** pixel rim: the
        // `Secondary` carries a `divider` rim and the `Primary` and the
        // `Danger` carry none. The window's `border_px` is the grid's step —
        // four pixels — and a four-pixel rim around a button reads as a dark
        // edge along its right and bottom, which is the bevel the polish
        // removed.
        plate_with_radius_and_width(c, &band, &look, cfg, cfg.corner_radius, tokens.hairline);
        // The **focus ring** is drawn **outside** the plate, so the button keeps
        // the shape its role gave it and the ring only says where the keyboard
        // is.
        if spec.focused_row && index == spec.selected {
            focus_ring_outside(c, &band, cfg);
        }
        // The **foot's rule**: a **one** pixel line in the token's `divider`
        // colour at the **foot's own top edge**, so the foot stands on a rule
        // instead of floating in the panel's body.
        //
        // It is the **row's** top and not the **button's**: the button is
        // centred in the foot's row, and a rule drawn on the button's own edge
        // would touch its rim — two `divider` lines side by side, which read as
        // one two-pixel rule.
        //
        // The label is **centred** in the plate: a plate is at least
        // 88 px wide, so a short label ("OK") left-aligned at the padding sat
        // off-centre with the spare room on its right.
        let y = text_y(&band, m);
        // A compact inline action is sized with the inline padding: reserve no more.
        let pad = if button.compact {
            tokens.inline_button_pad.min(pad)
        } else {
            pad
        };
        let label = m.ellipsize(&button.label, band.w - pad * 2.0);
        let label_x = band.x + ((band.w - m.width(&label)) * 0.5).max(0.0);
        c.labels.push(Label {
            x: label_x.round(),
            y,
            text: label,
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// The gap between a panel input row's key and its value, in px.
///
/// Every *band*, *row height*, *padding* and *width* in the window is a key; this is the
/// space between two words.
pub(super) const MODAL_VALUE_GAP: f32 = crate::design::fixed::VALUE_GAP;
/// The gap between two **cells of a table row**: a half again of the value gap,
/// so the words of neighbouring columns do not run together and a column
/// separator stands clear of both. One number for the painter, the
/// separators, the hit map and the panel's width.
pub const TABLE_CELL_GAP: f32 = MODAL_VALUE_GAP * 1.5;
/// The narrowest an input field is drawn, in ems of the panel's face — wide enough
/// for a password or a host name to be typed into without the field scrolling at
/// once, narrow enough that a two-row panel stays a small panel.
pub(super) const MODAL_FIELD_MIN_EM: f32 = crate::design::fixed::FIELD_MIN_EM;

/// The bottom bar.
///
/// ## What this replaced, and why it was the worst thing in the window
///
/// Three saturated chips: the date on `accent_muted`, the time on `success`, the path on
/// `warning`. `themes.rs`'s audit measured the path chip's text on `warning` at **1.45:1** in
/// the table as it stood, and `text_on_accent` on `accent_muted` at 3.88 and on `success` at
/// 4.02. The bar is **one `surface_2` strip** now, with the active session as unboxed text and
/// no decorative state marker.
///
/// ## The strip is a run of **cells**
///
/// The status bar is *cells* — session, state, encoding, transfers, clock — separated by
/// **sunken grooves**, and the strip's text moves into them. The cells are
/// [`crate::widgets::status_cell`]'s: the vocabulary measures one (its band, its text and the
/// groove at its trailing edge) and this painter only places it, so a cell cannot be two sizes
/// in two places.
///
/// The run this build draws is `session | messages | status cells | clock`:
///
/// * **session** — the active session's name, from [`status_facts`], flush to the strip's
///   left edge. Its trailing spacing is retained, but its groove is not painted: the strip
///   presents the name as quiet text, not as a separate boxed cell.
/// * **messages** — the broadcast chip, the scrollback offset, the note and the URL
///   under the pointer. **Not** a cell: a message is about something that happened and
///   not a fact about the session, so it takes the room between the session and the
///   right-hand cells. The note keeps its old guarantee — it is **ellipsized**, never dropped.
/// * **status cells** — latency and the other compact facts, between messages and clock.
/// * **clock** — renderer or time information, right-aligned against the window's edge.
///
/// **Encoding** and **transfers** are the two classic cells with no fact behind them in
/// this build; [`StatusFact`] says why, and neither is drawn as an empty well.
///
/// A groove is drawn at every band's **trailing** edge except the last: the last one's
/// unit is the strip's right-hand padding, which is [`crate::widgets::status_cell`]'s own
/// rule for a run of cells.
///
/// ## The session name is unboxed text
///
/// The status line begins with the active session name and does not paint a connection
/// marker or state cell. Visible grooves remain the highlight and shadow of the status
/// strip's own surface, not a separate colour role.
///
/// ## The texts come from [`status_facts`]
///
/// Not from arithmetic in here. The painter draws exactly the facts that pure function
/// builds, so `tests/layout_shell.rs::the_bottom_bar_says_how_far_back_the_view_is` can
/// ask about the bar without painting a window and reading every label out of it.
///
/// ## Why a message is **ellipsized** and not dropped
///
/// The old strip dropped any segment that did not fit, and the note — "gitlab-1:
/// this build cannot open sessions" — is the one thing on it a person needs. Pressing
/// `Enter` in the quick-connect field produced **no visible change at all**, which is
/// the exact defect the quick-connect slice exists to remove, one layer down. A cut
/// message keeps the beginning, and the beginning is the part that names the session;
/// `tests/chrome_layout.rs::a_message_too_long_for_the_strip_is_shown_rather_than_
/// dropped` is what holds that.
pub(super) fn paint_status(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    status: &StatusStrip,
) {
    fill(c, &l.status_bar, cfg.surface_2);
    if l.status_bar.is_empty() {
        return;
    }
    let px = m.px;
    let bar = l.status_bar;
    let h = bar.h;
    let right = bar.x + bar.w;
    let facts = status_facts(status);

    // The clock is measured **first**: it is right-aligned against the window's edge, and
    // the room the session and the messages may use ends where its cell begins. A cell
    // wider than the whole strip is not drawn — a cell outside its own strip is a label
    // written over the sidebar.
    let clock = facts
        .iter()
        .find_map(|fact| match fact {
            StatusFact::Clock(time) => Some(time.as_str()),
            _ => None,
        })
        .map(|time| (time, crate::widgets::status_cell(m, cfg, time, h)))
        .filter(|(_, cell)| cell.band.w <= bar.w);
    let clock_left = match &clock {
        Some((_, cell)) => right - cell.band.w,
        // With no clock the run ends where a last cell's trailing groove would: one
        // `ui.spacing_unit` in from the window's edge.
        None => right - cfg.units(1.0),
    };
    // The cells left of the clock, packed against it right to left: a cell that
    // does not fit in the room the strip has is not drawn.
    let (side_cells, run_right) = status_side_cells(m, cfg, &bar, &facts, clock_left);

    // There is no state box at the left edge of its status line. Start the session
    // name at the bar's own edge and keep grooves only between visible segments.
    let unit = cfg.units(1.0);
    let mut grooves = Vec::new();
    let mut x = bar.x;

    // The **session** name: plain text at the left edge, with no state marker or cell before it.
    if let Some(name) = facts.iter().find_map(|fact| match fact {
        StatusFact::Session(name) => Some(name.as_str()),
        _ => None,
    }) {
        // Keep the measured frame (padding plus the trailing unit) so the session name
        // does not crowd the next fact, but leave its groove unpainted: a separator after
        // `Local` reads as a boxed cell, unlike a quiet status line.
        let whole = crate::widgets::status_cell(m, cfg, name, h);
        let frame = whole.band.w - whole.text.w;
        let room = (run_right - x - frame).max(0.0);
        let shown = m.ellipsize(name, room);
        if !shown.is_empty() {
            let cell = place_cell(crate::widgets::status_cell(m, cfg, &shown, h), x, &bar);
            c.labels.push(Label {
                x: cell.text.x,
                y: text_y(&cell.text, m),
                text: shown,
                color: cfg.text_primary,
                face: FaceId::UI,
                px,
            });
            x = cell.band.x + cell.band.w;
        }
    }

    // The **messages**, left to right in the order [`status_facts`] gives them. Their room
    // is the band's **whole** room up to its own line: the messages are not a cell, so
    // there is no text box with a padding on each side to sit in — the last one is cut
    // where the groove that separates them from the clock's cell begins, and a message
    // that fits ends where it ends.
    let area = Band::at(x, bar.y, (run_right - x).max(0.0), h);
    let text_right = area.x + area.w - unit;
    let mut mx = area.x;
    let mut drew_message = false;
    for (i, text) in facts
        .iter()
        .filter_map(|fact| match fact {
            StatusFact::Message(text) => Some(text.as_str()),
            _ => None,
        })
        .enumerate()
    {
        let room = text_right - mx;
        if room <= 0.0 {
            break;
        }
        let shown = m.ellipsize(text, room);
        if shown.is_empty() {
            break;
        }
        c.labels.push(Label {
            x: mx,
            y: text_y(&area, m),
            text: shown.clone(),
            // The mode chip is not muted — see [`status_text_color`], which is the whole
            // rule and is asked as a question so the painter and the test cannot drift.
            // A message's ordinal here is its index in `bottom_bar_texts`'s right-hand
            // list: the state and the session are not in that list and the clock is last.
            color: status_text_color(status, i, cfg),
            face: FaceId::UI,
            px,
        });
        mx += m.width(&shown) + cfg.units(2.0);
        drew_message = true;
    }
    if drew_message {
        grooves.push((
            Band::at(area.x + area.w - unit, area.y, unit, area.h),
            // The messages' band is not a cell; use the same sunken edge as the
            // status-cell vocabulary for its divider.
            crate::look::Edge::Sunken,
        ));
    }

    // The side cells (latency, ...) between the messages and the clock, in reading
    // order: muted text, like the clock — the only colour on the strip is the dot.
    for (_, text, cell) in &side_cells {
        c.labels.push(Label {
            x: cell.text.x,
            y: text_y(&cell.text, m),
            text: text.clone(),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
        grooves.push((cell.groove, cell.edge));
    }

    // The **clock**'s cell, flush with the strip's right-hand edge: its own padding and
    // the groove it does not draw are the strip's right-hand padding.
    if let Some((time, cell)) = clock {
        let cell = place_cell(cell, clock_left, &bar);
        c.labels.push(Label {
            x: cell.text.x,
            y: text_y(&cell.text, m),
            text: time.to_string(),
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
        grooves.push((cell.groove, cell.edge));
    }

    // **A groove between two bands, and nowhere else**: the line at a band's trailing
    // edge divides it from the next one, and the last band has nothing after it.
    for (groove, edge) in &grooves[..grooves.len().saturating_sub(1)] {
        paint_groove(c, groove, *edge, cfg);
    }
}

fn tone_colour(cfg: &ChromeConfig, tone: crate::modal::Tone) -> [f32; 4] {
    match tone {
        crate::modal::Tone::Plain => cfg.text_muted,
        crate::modal::Tone::Warning => cfg.warning,
        crate::modal::Tone::Success => cfg.success,
        crate::modal::Tone::Error => cfg.danger,
        crate::modal::Tone::Accent => cfg.accent,
    }
}

/// A colour mixed `amount` of the way from `base` to `tone`, opaque.
fn tint(base: [f32; 4], tone: [f32; 4], amount: f32) -> [f32; 4] {
    [
        base[0] + (tone[0] - base[0]) * amount,
        base[1] + (tone[1] - base[1]) * amount,
        base[2] + (tone[2] - base[2]) * amount,
        1.0,
    ]
}

/// A stroke from `(x0, y0)` to `(x1, y1)` drawn as overlapping square dots.
fn stroke_line(c: &mut Chrome, from: (f32, f32), to: (f32, f32), width: f32, colour: [f32; 4]) {
    let length = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
    let steps = (length.ceil() as usize).max(1);
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        c.rects.push(Rect::solid(
            from.0 + (to.0 - from.0) * t - width * 0.5,
            from.1 + (to.1 - from.1) * t - width * 0.5,
            width,
            width,
            colour,
        ));
    }
}

/// The severity icon of an info bar: a tone-coloured disc `size` wide
/// with an `i`, `!`, `x` or check mark in the panel colour, centred on `(cx, cy)`.
pub(super) fn paint_severity_icon(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    cx: f32,
    cy: f32,
    size: f32,
    tone: crate::modal::Tone,
) {
    let colour = tone_colour(cfg, tone);
    let ink = cfg.surface_1;
    c.rects.push(Rect {
        x: cx - size * 0.5,
        y: cy - size * 0.5,
        w: size,
        h: size,
        color: colour,
        radius: size * 0.5,
        border: 0.0,
        border_color: colour,
    });
    // The glyph's geometry as fractions of the disc.
    let w = (size * 0.1).max(1.0).round();
    match tone {
        crate::modal::Tone::Plain | crate::modal::Tone::Accent => {
            // i: a dot over a bar.
            c.rects
                .push(Rect::solid(cx - w * 0.5, cy - size * 0.28, w, w, ink));
            c.rects.push(Rect::solid(
                cx - w * 0.5,
                cy - size * 0.09,
                w,
                size * 0.34,
                ink,
            ));
        }
        crate::modal::Tone::Warning => {
            // !: a bar over a dot.
            c.rects.push(Rect::solid(
                cx - w * 0.5,
                cy - size * 0.28,
                w,
                size * 0.34,
                ink,
            ));
            c.rects
                .push(Rect::solid(cx - w * 0.5, cy + size * 0.16, w, w, ink));
        }
        crate::modal::Tone::Error => {
            // x: two diagonals.
            let d = size * 0.19;
            stroke_line(c, (cx - d, cy - d), (cx + d, cy + d), w, ink);
            stroke_line(c, (cx - d, cy + d), (cx + d, cy - d), w, ink);
        }
        crate::modal::Tone::Success => {
            // check: a short and a long stroke.
            let short = (cx - size * 0.22, cy);
            let corner = (cx - size * 0.06, cy + size * 0.16);
            let tip = (cx + size * 0.22, cy - size * 0.16);
            stroke_line(c, short, corner, w, ink);
            stroke_line(c, corner, tip, w, ink);
        }
    }
}

/// A chevron of two clean strokes `side` px tall: right when closed, down when
/// open, centred on `(cx, cy)`.
fn paint_chevron_strokes(
    c: &mut Chrome,
    cx: f32,
    cy: f32,
    side: f32,
    open: bool,
    colour: [f32; 4],
) {
    let half = side * 0.5;
    let reach = side * 0.28;
    let width = (side * 0.2).max(1.0).round();
    let points = if open {
        [
            (cx - half * 0.9, cy - reach),
            (cx, cy + reach),
            (cx + half * 0.9, cy - reach),
        ]
    } else {
        [
            (cx - reach, cy - half * 0.9),
            (cx + reach, cy),
            (cx - reach, cy + half * 0.9),
        ]
    };
    stroke_line(c, points[0], points[1], width, colour);
    stroke_line(c, points[1], points[2], width, colour);
}

/// The info bar's plate: the tone at 12 % over the panel as the fill, a
/// 1 px border of the tone, a 4 px radius, 12 px of padding, a 16 px severity icon
/// centred on the first line and the sentence wrapped beside it. The bar is as
/// tall as its text and its padding.
fn paint_info_bar(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    tone: crate::modal::Tone,
    text: &str,
) {
    let tokens = design_tokens(cfg);
    let colour = tone_colour(cfg, tone);
    let hairline = crate::look::FormTokens::from(cfg).hairline;
    c.rects.push(Rect {
        x: band.x,
        y: band.y,
        w: band.w,
        h: band.h,
        color: tint(cfg.surface_1, colour, 0.12),
        radius: tokens.radius.control,
        border: hairline,
        border_color: colour,
    });
    let line_h = tokens.type_size.body_line;
    let pad_h = tokens.metrics.infobar_pad_h;
    let pad_v = tokens.metrics.infobar_pad_v;
    let icon = crate::design::fixed::INFOBAR_ICON * cfg.scale;
    paint_severity_icon(
        c,
        cfg,
        band.x + pad_h + icon * 0.5,
        band.y + pad_v + line_h * 0.5,
        icon,
        tone,
    );
    let x = band.x + pad_h + super::modal::INFOBAR_ICON_W * cfg.scale;
    let room = (band.x + band.w - pad_h - x).max(0.0);
    for (k, line) in wrap_row_text(m, text, room).iter().enumerate() {
        let line_band = Band::at(x, band.y + pad_v + line_h * k as f32, room, line_h);
        c.labels.push(Label {
            x,
            y: text_y(&line_band, m),
            text: m.ellipsize(line, room),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

fn design_tokens(cfg: &ChromeConfig) -> crate::design::DesignTokens {
    crate::design::tokens(cfg)
}

fn modal_line_h_of(cfg: &ChromeConfig) -> f32 {
    super::modal::modal_line_h(cfg)
}

/// The expander's 48 px header — chevron, title, summary at the right — and, when it
/// is open, its rows as indented lines under it.
#[allow(
    clippy::too_many_arguments,
    reason = "the row's own facts plus the painter's context"
)]
fn paint_expander(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    title: &str,
    summary: &str,
    open: bool,
    rows: &[crate::modal::ModalRow],
    focused: bool,
) {
    let tokens = design_tokens(cfg);
    let header = Band::at(
        band.x,
        band.y,
        band.w,
        tokens.metrics.expander_h.min(band.h),
    );
    let hairline = crate::look::FormTokens::from(cfg).hairline;
    let divider = crate::look::FormTokens::from(cfg).divider;
    c.rects.push(Rect {
        x: header.x,
        y: header.y,
        w: header.w,
        h: header.h,
        color: cfg.surface_2,
        radius: tokens.radius.control,
        border: hairline,
        border_color: divider,
    });
    if focused {
        focus_ring(c, &header, cfg);
    }
    let pad = tokens.spacing.md;
    let side = (m.px * 0.6).round().max(crate::design::fixed::MIN_CHEVRON);
    let chevron = Band::at(
        header.x + pad,
        header.y + (header.h - side) * 0.5,
        side,
        side,
    );
    // A chevron: right when closed, down when open.
    paint_chevron_strokes(
        c,
        chevron.x + side * 0.5,
        chevron.y + side * 0.5,
        side,
        open,
        cfg.text_muted,
    );
    let title_x = chevron.x + side + pad;
    let summary_w = m.width(summary).min(header.w * 0.4);
    let title_room = (header.x + header.w - pad - summary_w - pad - title_x).max(0.0);
    c.labels.push(Label {
        x: title_x,
        y: text_y(&header, m),
        text: m.ellipsize(title, title_room),
        color: cfg.text_primary,
        face: FaceId::UI_STRONG,
        px: m.px,
    });
    c.labels.push(Label {
        x: header.x + header.w - pad - summary_w,
        y: text_y(&header, m),
        text: m.ellipsize(summary, summary_w),
        color: cfg.text_muted,
        face: FaceId::UI,
        px: m.px,
    });
    if open {
        let line_h = modal_line_h_of(cfg);
        let mut y = header.y + header.h;
        for row in rows {
            let line_band = Band::at(title_x, y, (band.x + band.w - title_x).max(0.0), line_h);
            c.labels.push(Label {
                x: title_x,
                y: text_y(&line_band, m),
                text: m.ellipsize(&row.text(), line_band.w),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
            y += line_h;
        }
    }
}

/// The bands of a nav list's items: one 36 px band each, from the row's top.
pub fn nav_item_bands(cfg: &ChromeConfig, band: &Band, count: usize) -> Vec<Band> {
    let h = design_tokens(cfg).metrics.nav_item_h;
    (0..count)
        .map(|i| Band::at(band.x, band.y + h * i as f32, band.w, h))
        .collect()
}

/// A navigation list: the selected item on a `surface_3` plate with the 3 px accent
/// bar, the others flat.
fn paint_nav(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    items: &[String],
    selected: usize,
    focused: bool,
) {
    let pad = design_tokens(cfg).spacing.md;
    for (i, item_band) in nav_item_bands(cfg, band, items.len()).iter().enumerate() {
        if i == selected {
            fill(c, item_band, cfg.surface_3);
            if focused {
                focus_ring(c, item_band, cfg);
            }
            fill(
                c,
                &Band::at(
                    item_band.x,
                    item_band.y + 2.0 * cfg.scale,
                    crate::design::fixed::LIST_MARKER * cfg.scale,
                    (item_band.h - 2.0 * design_tokens(cfg).spacing.xs).max(0.0),
                ),
                cfg.accent,
            );
        }
        c.labels.push(Label {
            x: item_band.x + pad,
            y: text_y(item_band, m),
            text: m.ellipsize(&items[i], (item_band.w - 2.0 * pad).max(0.0)),
            color: if i == selected {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: if i == selected {
                FaceId::UI_STRONG
            } else {
                FaceId::UI
            },
            px: m.px,
        });
    }
}

/// A step indicator: 16 px dots joined by a hairline, the steps up to the current one
/// filled with the accent, each step's label under its dot.
fn paint_steps(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    labels: &[String],
    current: usize,
) {
    if labels.is_empty() {
        return;
    }
    let dot = crate::design::fixed::STEP_DOT * cfg.scale;
    let cell = band.w / labels.len() as f32;
    let dot_y = band.y + design_tokens(cfg).spacing.xs;
    let hair = crate::look::FormTokens::from(cfg).hairline;
    for (i, label) in labels.iter().enumerate() {
        let cx = band.x + cell * (i as f32 + 0.5);
        if i + 1 < labels.len() {
            fill(
                c,
                &Band::at(cx + dot * 0.5, dot_y + (dot - hair) * 0.5, cell - dot, hair),
                if i < current {
                    cfg.accent
                } else {
                    crate::look::FormTokens::from(cfg).divider
                },
            );
        }
        c.rects.push(Rect {
            x: cx - dot * 0.5,
            y: dot_y,
            w: dot,
            h: dot,
            color: if i <= current {
                cfg.accent
            } else {
                cfg.surface_3
            },
            radius: dot * 0.5,
            border: hair,
            border_color: if i <= current {
                cfg.accent
            } else {
                crate::look::FormTokens::from(cfg).divider
            },
        });
        let label_band = Band::at(
            band.x + cell * i as f32,
            dot_y + dot + design_tokens(cfg).spacing.xs,
            cell,
            modal_line_h_of(cfg),
        );
        let shown = m.ellipsize(label, (cell - design_tokens(cfg).spacing.sm).max(0.0));
        c.labels.push(Label {
            x: label_band.x + ((cell - m.width(&shown)) * 0.5).max(0.0),
            y: text_y(&label_band, m),
            text: shown,
            color: if i == current {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            face: if i == current {
                FaceId::UI_STRONG
            } else {
                FaceId::UI
            },
            px: m.px,
        });
    }
}

/// A multi-line field: a plate as tall as its rows, the value wrapped by word
/// at the plate's width, the view scrolled to keep the caret's line, and the caret on
/// its own line.
#[allow(
    clippy::too_many_arguments,
    reason = "the row's facts plus the painter's context"
)]
fn paint_modal_multiline(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    band: &Band,
    label: &str,
    field: &crate::field::Field,
    (focused, popup): (bool, bool),
    (label_column, columns, field_w): (f32, Option<&crate::form_page::FormColumns>, Option<f32>),
) {
    let kind = crate::control_width::ControlKind::Text;
    let layout = match columns {
        // A box with no label (the crash report) takes the content's whole width.
        _ if label.is_empty() => super::modal::full_width_input_layout(cfg, band),
        Some(columns) if popup => {
            input_layout_in_popup(m, cfg, band, kind, label, columns, columns.stacked)
        }
        Some(columns) => input_layout_in(m, cfg, band, kind, label, columns, columns.stacked),
        None if popup => {
            input_layout_in_width_popup(m, cfg, band, kind, label, label_column, field_w)
        }
        None => input_layout_in_width(m, cfg, band, kind, label, label_column, field_w),
    };
    let tokens = crate::look::FormTokens::from(cfg);
    let plate = Band::at(layout.field.x, band.y, layout.field.w, band.h);
    paint_field_plate(c, cfg, &plate, focused);
    c.labels.push(Label {
        x: band.x,
        y: text_y(
            &Band::at(band.x, band.y, band.w, super::modal::modal_line_h(cfg)),
            m,
        )
        .round(),
        text: layout.label.clone(),
        color: tokens.label,
        face: FaceId::UI,
        px: m.px,
    });
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let room = (plate.x + plate.w - layout.value_x - pad).max(0.0);
    let line_h = super::modal::modal_line_h(cfg);
    let top = plate.y + crate::design::tokens(cfg).spacing.sm;
    // A read-only box shows a report or a command: monospace, no caret.
    let mono = field.is_read_only();
    let width_of = |t: &str| {
        if mono {
            super::modal::mono_width(t, m)
        } else {
            m.width(t)
        }
    };
    let lines = field.wrapped_lines(&width_of, room);
    let first = field.first_visible_line(&width_of, room);
    let chars: Vec<char> = field.value().chars().collect();
    let selection = field.selection();
    // The rows the plate shows: the field's own, or more in a taller window.
    let fits =
        ((plate.h - 2.0 * crate::design::tokens(cfg).spacing.sm + 0.01) / line_h).floor() as usize;
    let shown_rows = if fits == 0 { field.rows() } else { fits };
    for (row, &(a, b)) in lines.iter().enumerate().skip(first).take(shown_rows) {
        let line_band = Band::at(
            layout.value_x,
            top + line_h * (row - first) as f32,
            room,
            line_h,
        );
        let text: String = chars[a..b].iter().collect();
        if let Some((s, e)) = selection {
            let (s, e) = (s.max(a).min(b), e.max(a).min(b));
            if e > s {
                let before: String = chars[a..s].iter().collect();
                let inside: String = chars[s..e].iter().collect();
                c.rects.push(Rect::solid(
                    layout.value_x + width_of(&before),
                    line_band.y,
                    width_of(&inside),
                    line_h,
                    cfg.accent,
                ));
            }
        }
        c.labels.push(Label {
            x: layout.value_x,
            y: text_y(&line_band, m).round(),
            text,
            color: tokens.label,
            face: if mono { FaceId::TERMINAL } else { FaceId::UI },
            px: m.px,
        });
        if focused && !mono && field.caret() >= a && field.caret() <= b {
            let is_last_candidate = lines
                .iter()
                .rposition(|&(x, y)| x <= field.caret() && field.caret() <= y)
                == Some(row);
            if is_last_candidate {
                let before: String = chars[a..field.caret()].iter().collect();
                c.rects.push(Rect::solid(
                    layout.value_x + width_of(&before),
                    line_band.y,
                    cfg.units(1.0).max(1.0),
                    line_h,
                    tokens.label,
                ));
            }
        }
    }
}

/// Whether the help at `at` stands under a field with **no label** (the Edit session's
/// note): such a help starts at the field's left edge, not at the value column.
fn help_follows_unlabelled(rows: &[crate::modal::ModalRow], at: usize) -> bool {
    at > 0
        && matches!(&rows[at], crate::modal::ModalRow::Help(_))
        && matches!(&rows[at - 1], crate::modal::ModalRow::Input { label, .. } if label.is_empty())
}
