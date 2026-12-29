use super::*;

/// Measures the page into `band`.
///
/// `groups` is [`SettingsPage::rows`]' answer for the selected category. See
/// [`PageLayout`] for why it is here.
///
/// `settings` is the image **on disk**: the effective colour of a colour row
/// reads the theme roles off `cfg` and the palette fallbacks off the file, so
/// the chip, the accessible value and the picker's starting colour agree with
/// the picture — and none of the three re-derives the rule.
pub fn page_layout(
    band: &Band,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    settings: &Settings,
    page: &SettingsPage,
    groups: &[PageGroup],
) -> PageLayout {
    let window_cfg = cfg;
    let dense = page_density(cfg);
    let cfg = &dense;
    let pad = window_cfg.density.pad_px(cfg.spacing_unit);
    let gap = window_cfg.density.gap_px(cfg.spacing_unit);
    let row_h = widgets::row_height(m, cfg);
    let help_m = m.with_px(help_px(m));
    let title_m = m.with_px(title_px(m));
    let line_h = on_grid(help_m.line_height(), cfg);
    let title_h = on_grid(title_m.line_height(), cfg);

    let (foot_pad, foot, foot_buttons, foot_sentence) = page_foot(band, m, window_cfg);
    let tokens = crate::look::FormTokens::from(cfg);
    let (body_top, body_bottom, list, nav) =
        page_nav(band, m, window_cfg, page, &foot, foot_pad, gap, pad, row_h);

    // --- the content: search, heading, property page -------------------------
    let content_x = list.x + list.w + gap + pad;
    let content = Band::at(
        content_x,
        body_top,
        (band.x + band.w - pad - content_x).max(0.0),
        (body_bottom - body_top).max(0.0),
    );
    let search_line = Band::at(content.x, content.y, content.w, row_h);
    let mut search = widgets::field(m, cfg, search_line.w);
    shift_field(&mut search, search_line.x, search_line.y);
    // The magnifier the window's other search boxes carry, inside the well.
    let icon_edge = on_grid(cfg.small_icon_px, cfg).min(search.well.h);
    let search_icon = Band::at(
        search.text.x,
        search.well.y + (search.well.h - icon_edge) * 0.5,
        icon_edge,
        icon_edge,
    );
    let text_right = search.text.x + search.text.w;
    search.text.x = (search_icon.x + search_icon.w + cfg.spacing_unit).min(text_right);
    search.text.w = text_right - search.text.x;
    // The clear (×) button stands inside the well's right end, only while there
    // is a query to clear; the typed text stops short of it.
    let search_clear = if page.search.display().is_empty() {
        Band::at(search.well.x + search.well.w, search.well.y, 0.0, 0.0)
    } else {
        let side = row_h.min(search.well.w);
        Band::at(
            search.well.x + search.well.w - side,
            search.well.y,
            side,
            search.well.h,
        )
    };
    if !search_clear.is_empty() {
        search.text.w = (search_clear.x - gap - search.text.x).max(0.0);
    }
    let heading = Band::at(
        content.x,
        search.well.y + search.well.h + gap,
        content.w,
        title_h,
    );
    // The old rule clamped the plate to the content and kept it on the
    // title's line, so a link wider than the room right of the title was
    // drawn **over** the heading — the Windows gallery's 800×600 pair, in
    // both catalogues (`Keyboard`, `Tastatura`). When they do not fit, the
    // link takes a line of its own **under** the heading, and the property
    // page starts under the link, so no row scrolls into it either.
    let is_keyboard = SECTIONS.get(page.category).copied() == Some("Keyboard");
    let link_width = (on_grid(m.width(&keybindings_link_label()), cfg) + 2.0 * pad).min(content.w);
    let heading_width = SECTIONS
        .get(page.category)
        .map(|section| on_grid(title_m.width(&category_title(section)), cfg))
        .unwrap_or(0.0);
    let link_inline = is_keyboard && heading_width + gap + link_width <= content.w;
    let keybindings_link = if is_keyboard {
        if link_inline {
            Band::at(
                content.x + content.w - link_width,
                heading.y + heading.h - row_h.min(heading.h),
                link_width,
                row_h.min(heading.h),
            )
        } else {
            Band::at(
                content.x + content.w - link_width,
                heading.y + heading.h + gap,
                link_width,
                row_h,
            )
        }
    } else {
        Band::at(content.x + content.w, heading.y, 0.0, 0.0)
    };
    // Whether the link sits on its own line under the heading — the fact the
    // property page's top reads, and `false` for a degenerate band.
    let link_below = is_keyboard && !link_inline && link_width > 0.0;

    // The **help disclosure**: a toggle that opens or
    // closes the rows' help. It shares the heading's right end when it fits
    // beside the title; otherwise it takes a line of its own under the
    // heading, at the **left** end so the Keyboard link keeps the right.
    let disclosure_label = help_disclosure_label(page.help_expanded);
    // The chevron icon and its gap come before the word.
    let disclosure_icon = on_grid(cfg.small_icon_px, cfg).min(row_h);
    let disclosure_w = (on_grid(m.width(&disclosure_label), cfg)
        + disclosure_icon
        + on_grid(cfg.spacing_unit, cfg)
        + 2.0 * pad)
        .min(content.w);
    let disclosure_inline = !is_keyboard && heading_width + gap + disclosure_w <= content.w;
    let help_disclosure = if disclosure_inline {
        Band::at(
            content.x + content.w - disclosure_w,
            heading.y + heading.h - row_h.min(heading.h),
            disclosure_w,
            row_h.min(heading.h),
        )
    } else {
        Band::at(content.x, heading.y + heading.h + gap, disclosure_w, row_h)
    };
    let disclosure_below = !disclosure_inline && disclosure_w > 0.0;

    // --- ONE label column for the whole **visible section** --------------------
    //
    // It was a column per group before, and two groups of the same section
    // put their controls at two different x — the defect the picture showed.
    let label_col = section_label_column(groups, m, cfg);

    // --- the property page and its scrollbar --------------------------------
    // The content's **viewport** starts a little below the section
    // title: the rows scroll **under** the title, and a row that touched it
    // read as a part of it. When the Keyboard link took its own line under the
    // title, that air sits under the link instead — the rows scroll
    // clear of both.
    let heading_bottom = {
        let mut bottom = heading.y + heading.h;
        if link_below {
            bottom = bottom.max(keybindings_link.y + keybindings_link.h);
        }
        if disclosure_below {
            bottom = bottom.max(help_disclosure.y + help_disclosure.h);
        }
        bottom
    };
    let property_y = heading_bottom + SETTINGS_HEADING_AIR * cfg.scale;
    let property_h = (body_bottom - property_y).max(0.0);
    // The group's **title** is its own level: `font_px × 1.05`
    // so it is a little larger than a row's text without
    // pretending to be the page's heading.
    let group_m = m.with_px(crate::design::tokens(cfg).type_size.section);
    let legend_h = on_grid(group_m.line_height(), cfg);
    // A group is separated from the one above it by **eighteen** pixels.
    let design = crate::design::tokens(cfg);
    let rule_gap = design.metrics.group_lead;
    let title_gap = design.spacing.md;
    let group_gap = design.metrics.section_gap;

    // --- the **terminal preview** ----------------------
    //
    // The *Terminal* page's *Text* box carries a picture of the terminal it is
    // configuring: the family, the size, the line height and the sample are one
    // reading, and a person who makes the terminal easier to read does not have
    // to imagine the result.
    //
    // The preview is the **pending** image — the values the page holds *now* —
    // so it answers "what will this look like?", and `Cancel`, which drops the
    // pending values, puts the saved ones back in it.
    let preview: Option<crate::settings_preview::TerminalPreview> =
        if SECTIONS.get(page.category).copied() == Some(sections::TERMINAL) {
            Some(crate::settings_preview::terminal_preview(
                settings,
                &page.pending,
            ))
        } else {
            None
        };
    // The caption's own line and the well's height: the well holds the sample
    // at the **chosen** size, and it is bounded so that a 96-point font cannot
    // make the page taller than its window.
    let preview_caption_h = line_h;
    let preview_well_h = |preview: &crate::settings_preview::TerminalPreview| -> f32 {
        (2.0 * crate::settings_preview::PREVIEW_PAD + preview.lines.len() as f32 * preview.line_px)
            .min(crate::settings_preview::PREVIEW_MAX_H)
    };
    // The room the preview takes **inside** its group: the caption's line and the
    // gap under it, the well, and the air under the well — the same twelve
    // pixels the rows have under their group's rule.
    let preview_extra = |group: &PageGroup| -> f32 {
        match (&preview, group.id.as_str()) {
            (Some(preview), "text") => {
                preview_caption_h + gap + preview_well_h(preview) + title_gap
            }
            _ => 0.0,
        }
    };

    // A window too narrow for the label column **and** the field's minimum
    // width side by side puts the control **under** its label (see
    // `GroupColumns::stacked`): a control that does not fit is a control that
    // is not drawn, and a setting whose control is not drawn is a setting a
    // person cannot change.
    //
    // The width the question is asked of is the content's own width less the
    // room a scrollbar may take — the **narrowest** the property page can be,
    // so a page that grows past it keeps the side-by-side columns and a page
    // that shrinks below it stacks.
    let narrowest_property_w = (content.w - gap - on_grid(cfg.scrollbar_width, cfg)).max(0.0);
    let stacked = narrowest_property_w < label_col + crate::look::FormTokens::from(cfg).field_min_w;

    // The rows' own heights are measured out of the **narrowest** width the
    // property page can be, so the height of a row does not depend on whether
    // a scrollbar happens to be drawn — and every row's description is
    // wrapped at the width it is actually drawn at.
    let measure_default_w = section_default_line_width(groups, &help_m, cfg);
    let measure_field_w = section_field_width(
        section_available_width(
            narrowest_property_w,
            row_h,
            measure_default_w,
            pad,
            gap,
            cfg,
        ),
        label_col,
        cfg,
    );
    let combo_gap = crate::look::FormTokens::from(cfg).button_gap;
    let measure_reset_side = row_h.min(on_grid(cfg.small_icon_px, cfg) + 2.0 * pad);
    let measure_reset_x = (narrowest_property_w - measure_default_w - gap - measure_reset_side)
        .max(label_col + measure_field_w + combo_gap)
        .min((narrowest_property_w - measure_reset_side).max(0.0));
    let default_under = measure_reset_x + measure_reset_side + gap + measure_default_w
        > narrowest_property_w + 0.01;
    let measure_combo_x = if stacked { 0.0 } else { label_col };
    let measure_cols = GroupColumns {
        inner_x: 0.0,
        inner_w: narrowest_property_w,
        control_x: label_col.min(narrowest_property_w),
        field_w: measure_field_w,
        combo_w: (measure_reset_x - measure_combo_x - combo_gap).max(0.0),
        stacked,
        default_under,
    };
    let row_heights: Vec<Vec<f32>> = groups
        .iter()
        .map(|group| {
            group
                .rows
                .iter()
                .map(|row| {
                    row_height_for(
                        row,
                        &measure_cols,
                        row_h,
                        line_h,
                        // A row that ends in a sentence needs more air than
                        // one that ends in a control.
                        if page.help_expanded {
                            SETTINGS_HELP_AIR * cfg.scale
                        } else {
                            SETTINGS_ROW_AIR * cfg.scale
                        },
                        m,
                        &help_m,
                        cfg,
                        page.help_expanded,
                    )
                })
                .collect()
        })
        .collect();

    let group_heights: Vec<f32> = groups
        .iter()
        .zip(&row_heights)
        .map(|(group, heights)| {
            on_grid(
                legend_h
                    + rule_gap
                    + tokens.hairline
                    + title_gap
                    + heights.iter().copied().sum::<f32>()
                    + preview_extra(group),
                cfg,
            )
        })
        .collect();
    let content_height = on_grid(
        group_heights.iter().copied().sum::<f32>()
            + group_gap * groups.len().saturating_sub(1) as f32,
        cfg,
    );
    let total_rows: usize = groups.iter().map(|group| group.rows.len()).sum();
    let fits = content_height <= property_h + 0.01;
    let scrollbar_w = if fits {
        0.0
    } else {
        on_grid(cfg.scrollbar_width, cfg)
    };
    let property_w = (content.w - if fits { 0.0 } else { gap + scrollbar_w }).max(0.0);
    let property = Band::at(content.x, property_y, property_w, property_h);

    let mut group_tops: Vec<f32> = Vec::with_capacity(groups.len());
    let mut row_tops: Vec<f32> = Vec::with_capacity(total_rows);
    let mut row_bottoms: Vec<f32> = Vec::with_capacity(total_rows);
    let mut content_y = 0.0;
    for (index, (height, heights)) in group_heights.iter().zip(&row_heights).enumerate() {
        group_tops.push(content_y);
        // The rows start under the preview, when the box carries one, and the
        // scroll's offsets are measured from the same place: the row tops are
        // the coordinates the scroll's offset is measured in, so a preview
        // that stood between the rule and the rows and was not in them would
        // put every scrolled row a preview's height too low.
        let inner_y = on_grid(
            property.y + content_y + legend_h + rule_gap + tokens.hairline + title_gap,
            cfg,
        );
        let mut row_top = on_grid(inner_y + preview_extra(&groups[index]), cfg) - property.y;
        for row_height in heights {
            row_tops.push(row_top);
            row_bottoms.push(row_top + row_height);
            row_top += row_height;
        }
        content_y = on_grid(content_y + height + group_gap, cfg);
    }
    let max_offset = (content_height - property_h).max(0.0);
    // The **furthest scroll**: the first row that stands at or below the
    // content's end, so the scroll at that index shows the content's last
    // screenful and the thumb reaches the rail's foot exactly then.
    //
    // It is the **first** such row and not the last one above the end: the
    // scroll's offset is clamped to `max_offset`, so every index from here on
    // shows the same screenful — and the row **above** the end would leave the
    // last row of the section below the fold, where its ring is never drawn.
    let max_scroll = row_tops
        .iter()
        .position(|top| *top >= max_offset - 0.01)
        .unwrap_or_else(|| row_tops.len().saturating_sub(1));
    // The **last row must be reachable**: a row the keyboard walked to and
    // never saw is a row whose ring is never drawn.
    //
    // The rule above stops the scroll at the content's end, so the last
    // screenful is shown whole — but when the **last row is taller than the
    // room the end leaves it**, the last screenful does not hold it and the
    // row is below the fold for good. The scroll may then go one step further
    // than the end: the page shows a little air under the content instead of
    // hiding a row.
    let flat_heights: Vec<f32> = row_heights
        .iter()
        .flat_map(|heights| heights.iter().copied())
        .collect();
    let max_scroll = match row_tops.last() {
        Some(_) => {
            let last_row = row_tops.len() - 1;
            let last_h = flat_heights.last().copied().unwrap_or(0.0);
            let wanted = row_tops[last_row] + last_h - property_h;
            let last_scroll = row_tops
                .iter()
                .rposition(|top| *top <= wanted + 0.01)
                .unwrap_or(last_row);
            max_scroll.max(last_scroll)
        }
        None => max_scroll,
    };
    let scroll = if total_rows == 0 {
        0
    } else {
        page.scroll.min(max_scroll)
    };
    let offset = if scroll == 0 {
        0.0
    } else {
        let grid = cfg.spacing_unit.max(f32::EPSILON);
        ((row_tops.get(scroll).copied().unwrap_or(0.0) / grid).floor() * grid).min(max_offset)
    };
    let property_foot = property.y + property.h;

    let (hits_plate, drawn_hits, hit_rows) =
        page_search_hits(m, cfg, gap, pad, page, &property, row_h);

    let (group_layouts, row_colour_hex, visible_rows) = page_groups(
        m,
        cfg,
        settings,
        page,
        groups,
        &help_m,
        pad,
        gap,
        row_h,
        line_h,
        label_col,
        stacked,
        default_under,
        combo_gap,
        legend_h,
        rule_gap,
        title_gap,
        &property,
        property_foot,
        offset,
        &group_heights,
        &group_tops,
        &row_heights,
        &preview,
        preview_caption_h,
        &preview_well_h,
    );

    let (scrollbar, scroll_rail, scroll_up, scroll_down, scroll_thumb) = page_scrollbar(
        m,
        cfg,
        fits,
        gap,
        max_scroll,
        &property,
        property_h,
        property_y,
        scroll,
        scrollbar_w,
        total_rows,
        visible_rows,
    );

    let popup = page_popup(
        m,
        cfg,
        band,
        pad,
        row_h,
        &property,
        page,
        groups,
        &group_layouts,
    );

    // --- the open colour sheet ------------------------------------------------
    //
    // Measured against the **property page** — the band it must stand inside at
    // every window the design allows, no scroll. The sheet has no anchor on a
    // row: it is a sheet, centred, and it stays while its row scrolls; closing
    // it puts the keyboard back on the row that opened it.
    let colour = page
        .colour
        .as_ref()
        .map(|sheet| colour_sheet_layout(sheet, m, cfg, &property));

    PageLayout {
        page: *band,
        nav,
        content,
        heading,
        search,
        search_icon,
        keybindings_link,
        help_disclosure,
        search_clear,
        hits: drawn_hits,
        hits_plate,
        hit_rows,
        foot,
        foot_sentence,
        foot_buttons,
        property,
        scrollbar,
        scroll_rail,
        scroll_up,
        scroll_down,
        scroll_thumb,
        popup,
        colour,
        row_colour_hex,
        groups: group_layouts,
        content_height,
        total_rows,
        visible_rows,
        scroll,
        max_scroll,
        row_tops,
        row_bottoms,
        row_h,
        grid: cfg.spacing_unit,
        offset,
    }
}

/// The page's own density: one step denser than a comfortable window.
///
/// The settings are a long list, and a list row in this window is as tall as
/// its line and a little air; a compact or a dense window is left as it is.
pub fn page_density(cfg: &ChromeConfig) -> ChromeConfig {
    let mut dense = cfg.clone();
    if dense.density == emuterra_session::design::Density::Comfortable {
        dense.density = emuterra_session::design::Density::Compact;
    }
    dense
}

#[allow(
    clippy::too_many_arguments,
    reason = "one part of the page measured from the same inputs as the whole"
)]
/// The group boxes: each group's title, rule and rows, and the effective colour of every row.
pub(super) fn page_groups(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    settings: &Settings,
    page: &SettingsPage,
    groups: &[PageGroup],
    help_m: &Measurer<'_>,
    pad: f32,
    gap: f32,
    row_h: f32,
    line_h: f32,
    label_col: f32,
    stacked: bool,
    default_under: bool,
    combo_gap: f32,
    legend_h: f32,
    rule_gap: f32,
    title_gap: f32,
    property: &Band,
    property_foot: f32,
    offset: f32,
    group_heights: &[f32],
    group_tops: &[f32],
    row_heights: &[Vec<f32>],
    preview: &Option<crate::settings_preview::TerminalPreview>,
    preview_caption_h: f32,
    preview_well_h: &dyn Fn(&crate::settings_preview::TerminalPreview) -> f32,
) -> (Vec<PageGroupLayout>, Vec<Option<String>>, usize) {
    let tokens = crate::look::FormTokens::from(cfg);
    // --- the group boxes -----------------------------------------------------
    let reset_side = row_h.min(on_grid(cfg.small_icon_px, cfg) + 2.0 * pad);
    let mut group_layouts = Vec::with_capacity(groups.len());
    // The effective colour of every drawn row, in the flat drawn order — the
    // index space `Hit::PageRow` names. One entry per row of every group,
    // whether the page shows it or not, so the painter's index and this list's
    // never part ways.
    let mut row_colour_hex: Vec<Option<String>> = Vec::new();
    let mut visible_rows = 0usize;

    let control_x = (property.x + label_col).min(property.x + property.w);
    // The **one** field width: `clamp(available − label column, 280, 520)`.
    // The **available** width is the row's own room for the control area less
    // the **Reset column**, which every row reserves whether it draws a Reset
    // or not — so the Reset and the `Default:` line after it always have
    // somewhere to stand.
    //
    // A number may be narrower only when it is a deliberate short field with
    // a unit after it, and the unit stays.
    let available = section_available_width(
        property.w,
        row_h,
        section_default_line_width(groups, help_m, cfg),
        pad,
        gap,
        cfg,
    );
    let field_w = section_field_width(available, label_col, cfg);
    // A **stacked** row's field stands under its label, so it has the row's
    // whole width to itself.
    let field_w = if stacked {
        field_w.max(0.0).min(property.w)
    } else {
        field_w
    };
    // The **Reset column** is reserved on the **right** of the row, so the
    // `Default:` line after it always has the room its own text needs — and
    // the line is drawn at the same place on every row of the section.
    let default_w = section_default_line_width(groups, help_m, cfg);
    let property_right = property.x + property.w;
    let reset_column_x = (property_right - default_w - gap - reset_side)
        .max(control_x + field_w + combo_gap)
        .min((property_right - reset_side).max(property.x));
    // In stacked mode the field moves under its label, but it still shares the
    // upper line with the Reset action. Keep the same density gap before that
    // reserved column; using the whole property width makes wide selects run
    // underneath the Reset button at narrow window sizes.
    let combo_x = if stacked { property.x } else { control_x };
    let combo_w = (reset_column_x - combo_x - combo_gap).max(0.0);
    // A select is as wide as the section's one field, never wider: the two are
    // lined up on both edges.
    let combo_w = if stacked {
        combo_w
    } else {
        combo_w.min(field_w)
    };

    for index in 0..groups.len() {
        let group = &groups[index];
        let height = group_heights[index];
        let heights = row_heights[index].clone();
        let group_top = group_tops[index];
        let frame = Band::at(
            property.x,
            property.y + group_top - offset,
            property.w,
            height,
        );
        // The group's **title** and the **rule** under it. There is no frame:
        // a group is a title, a rule and its rows.
        let title = Band::at(frame.x, frame.y, frame.w, legend_h);
        let rule = Band::at(
            frame.x,
            title.y + title.h + rule_gap,
            frame.w,
            tokens.hairline,
        );

        // The band's own height is measured from the rounded line, so the last
        // row is inside it.
        let inner_y = on_grid(
            frame.y + legend_h + rule_gap + tokens.hairline + title_gap,
            cfg,
        );
        let inner = Band::at(
            frame.x,
            inner_y,
            frame.w,
            (frame.y + frame.h - inner_y).max(0.0),
        );
        // The group's **visible** band is its **content** — the rows' place —
        // and not the title's band: a row that the grid rounded down by a
        // pixel still belongs to the group.
        let visible = clip_band(&inner, property);
        let columns = GroupColumns {
            inner_x: inner.x,
            inner_w: inner.w,
            control_x,
            field_w,
            combo_w,
            stacked,
            default_under,
        };

        let mut rows = Vec::with_capacity(group.rows.len());
        // The **preview** stands at the **top** of the *Text* box — under the
        // box's title, above its rows — in the *Terminal* page and nowhere
        // else.
        //
        // **Above** the rows and not under them: the box's rows are long, and
        // a picture under the last of them is below the fold of a window that
        // shows the box's title — a preview nobody sees is not a preview. And
        // the picture is the **answer** to the controls under it, so it reads
        // as the box's headline rather than as its footnote.
        let preview_layout = match (&preview, group.id.as_str()) {
            (Some(preview), "text") => {
                let caption = Band::at(inner.x, inner.y, inner.w, preview_caption_h);
                let well = Band::at(
                    inner.x,
                    caption.y + caption.h + gap,
                    inner.w,
                    preview_well_h(preview),
                );
                Some(PreviewLayout {
                    caption,
                    well,
                    preview: preview.clone(),
                })
            }
            _ => None,
        };
        // The rows start **under** the preview, when the box carries one, and
        // they stand on the window's **grid**, the way every other row does.
        let mut row_y = match &preview_layout {
            Some(preview) => on_grid(preview.well.y + preview.well.h + title_gap, cfg),
            None => inner.y,
        };
        // The reset column of the section: the same place on every row, so a
        // row that becomes modified does not move the rows below it.
        let mut built: Vec<PageRowLayout> = Vec::with_capacity(group.rows.len());
        for (row, height) in group.rows.iter().zip(heights.iter()) {
            let layout = row_layout(
                row,
                &columns,
                row_y,
                row_h,
                line_h,
                gap,
                m,
                help_m,
                cfg,
                page.help_expanded,
            );
            built.push(layout);
            if row_y >= property.y && row_y + height <= property_foot {
                visible_rows += 1;
            }
            row_y += height;
        }
        for (mut layout, row) in built.into_iter().zip(&group.rows) {
            layout.reset = Band::at(
                reset_column_x,
                layout.upper.y + centred(layout.upper.h - reset_side, cfg),
                reset_side,
                reset_side,
            );
            // The description and its message take the line under the control
            // row, from the control column to the row's end.
            finish_second_line(&mut layout, row, &columns, gap, help_m, cfg);
            if is_colour_key(row.key) {
                row_colour_hex.push(Some(effective_colour_hex(
                    cfg,
                    settings,
                    row.key,
                    row.value(),
                )));
            } else {
                row_colour_hex.push(None);
            }
            rows.push(layout);
        }
        group_layouts.push(PageGroupLayout {
            title,
            rule,
            visible,
            rows,
            preview: preview_layout,
        });
    }
    (group_layouts, row_colour_hex, visible_rows)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one part of the page measured from the same inputs as the whole"
)]
/// The open select, placed below or above its control inside the page.
pub(super) fn page_popup(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    band: &Band,
    pad: f32,
    row_h: f32,
    property: &Band,
    page: &SettingsPage,
    groups: &[PageGroup],
    group_layouts: &[PageGroupLayout],
) -> Option<PagePopupLayout> {
    // --- the open select -----------------------------------------------------
    //
    // **The window's own dropdown** ([`crate::chrome::dropdown_layout`]): the
    // page's combo and its font select open the same list, and the list is
    // placed below or above its control so that it stays inside the page.
    let popup_bounds = Band::at(
        property.x,
        property.y,
        (band.x + band.w - pad - property.x).max(0.0),
        property.h,
    );
    page.popup.as_ref().and_then(|open| {
        let (row, row_layout) = group_layouts
            .iter()
            .zip(groups)
            .flat_map(|(layout, group)| layout.rows.iter().zip(&group.rows))
            .find(|(_, row)| row.key == open.key)
            .map(|(layout, row)| (row, layout))?;
        let control = row_layout.control.band();
        if control.is_empty()
            || control.y < property.y - 0.01
            || control.y + control.h > property.y + property.h + 0.01
        {
            return None;
        }
        let options = select_options(row, page.families.as_deref());
        Some(crate::chrome::dropdown_layout(
            m,
            cfg,
            &control,
            &popup_bounds,
            &options,
            open.list.scroll,
            row_h,
        ))
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "one part of the page measured from the same inputs as the whole"
)]
/// The scrollbar, its rail, its arrows and its thumb.
pub(super) fn page_scrollbar(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    fits: bool,
    gap: f32,
    max_scroll: usize,
    property: &Band,
    property_h: f32,
    property_y: f32,
    scroll: usize,
    scrollbar_w: f32,
    total_rows: usize,
    visible_rows: usize,
) -> (Band, Band, Band, Band, Option<Band>) {
    // --- the scrollbar and its thumb ----------------------------------------
    let (scrollbar, scroll_rail, scroll_up, scroll_down) = if fits {
        let empty = Band::at(property.x + property.w, property.y, 0.0, 0.0);
        (empty, empty, empty, empty)
    } else {
        let scrollbar = Band::at(
            property.x + property.w + gap,
            property_y,
            scrollbar_w,
            property_h,
        );
        // The arrows never eat the **whole** bar: a page too short for even one
        // row still has content, and a bar that vanished — or a rail with no
        // room for a thumb — would say the content fits.
        let arrow_h = on_grid(m.line_height(), cfg).min(scrollbar.h / 3.0);
        let scroll_up = Band::at(scrollbar.x, scrollbar.y, scrollbar.w, arrow_h);
        let scroll_down = Band::at(
            scrollbar.x,
            scrollbar.y + scrollbar.h - arrow_h,
            scrollbar.w,
            arrow_h,
        );
        let scroll_rail = Band::at(
            scrollbar.x,
            scrollbar.y + arrow_h,
            scrollbar.w,
            (scrollbar.h - 2.0 * arrow_h).max(0.0),
        );
        (scrollbar, scroll_rail, scroll_up, scroll_down)
    };
    let scroll_thumb = if !fits {
        page_thumb(
            total_rows,
            visible_rows,
            max_scroll,
            scroll,
            scroll_rail.h,
            cfg.tree_row_height,
        )
        .map(|(thumb_y, thumb_h)| {
            Band::at(
                scroll_rail.x,
                scroll_rail.y + thumb_y,
                scroll_rail.w,
                thumb_h.min(scroll_rail.h),
            )
        })
    } else {
        None
    };
    (scrollbar, scroll_rail, scroll_up, scroll_down, scroll_thumb)
}

/// The search's hits: the plate over the property page and one row per drawn hit.
pub(super) fn page_search_hits(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    gap: f32,
    pad: f32,
    page: &SettingsPage,
    property: &Band,
    row_h: f32,
) -> (Option<Band>, Vec<SearchHit>, Vec<PageHitLayout>) {
    // --- the search's hits ---------------------------------------------------
    // The list is drawn **over** the property page, starting at its top and cut
    // at its foot; a window of the whole answer that always holds the selected
    // hit, shown while the search field has the focus.
    let hits = page.hits();
    let plate_h = (hits.len() as f32 * row_h + 2.0 * pad).min(property.h);
    let on_search = page.focus == PageFocus::Search;
    let hits_plate = if !on_search || hits.is_empty() || plate_h < row_h + 2.0 * pad {
        None
    } else {
        Some(Band::at(property.x, property.y, property.w, plate_h))
    };
    let mut drawn_hits: Vec<SearchHit> = Vec::new();
    let mut hit_rows = Vec::new();
    if let Some(plate) = hits_plate {
        let row_w = (plate.w - 2.0 * pad).max(0.0);
        let fit = ((plate.h - 2.0 * pad).max(0.0) / row_h).floor() as usize;
        let start = hits_window_start(page.hit_selection, fit).min(hits.len().saturating_sub(fit));
        let end = (start + fit).min(hits.len());
        drawn_hits.extend(hits[start..end].iter().cloned());
        for (offset, hit) in hits[start..end].iter().enumerate() {
            let index = start + offset;
            let row = Band::at(
                plate.x + pad,
                plate.y + pad + offset as f32 * row_h,
                row_w,
                row_h,
            );
            let path_w = on_grid(m.width(&hit.path), cfg).min(on_grid(row.w * 0.5, cfg));
            let path_gap = if path_w > 0.0 { gap } else { 0.0 };
            let label = Band::at(row.x, row.y, (row.w - path_w - path_gap).max(0.0), row.h);
            let path = Band::at(row.x + label.w + path_gap, row.y, path_w, row.h);
            hit_rows.push(PageHitLayout {
                index,
                key: hit.key,
                row,
                label,
                path,
            });
        }
    }
    (hits_plate, drawn_hits, hit_rows)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one part of the page measured from the same inputs as the whole"
)]
/// The left category list and its scrolling items.
pub(super) fn page_nav(
    band: &Band,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    page: &SettingsPage,
    foot: &Band,
    foot_pad: f32,
    gap: f32,
    pad: f32,
    row_h: f32,
) -> (f32, f32, Band, PageNav) {
    let tokens = crate::look::FormTokens::from(cfg);
    // --- the left category list ----------------------------------------------
    // Fixed width: the widest name plus its icon and padding, the same on every
    // section, so the content never shifts when the selection moves.
    let body_top = band.y + pad;
    let body_bottom = (foot.y - foot_pad).max(body_top);
    let icon_edge = on_grid(cfg.small_icon_px, cfg).min(row_h);
    let widest = SECTIONS
        .iter()
        .map(|category| on_grid(m.width(&category_title(category)), cfg))
        .fold(0.0, f32::max);
    // The selected row's **accent bar** is **three** pixels wide and the
    // row's height is the **button** height; the bar sits inside the row's
    // plate, two pixels in from the top and the bottom.
    let accent_w = crate::design::fixed::LIST_MARKER * cfg.scale;
    let bar_inset = 2.0 * cfg.scale;
    // ## The side menu's **own** width
    //
    // The width is the **widest item + the icon + the paddings** — and it is
    // **clamped to [180, 260]**: a side menu narrower than 180 pixels cuts
    // *Mouse & clipboard* and *Shell & sessions* into *Mouse & clip…* and
    // *Shell & sessio…* at 800×600, and one wider than 260 takes the room the
    // **controls** need away from them for no gain.
    //
    // **Only above 260 does an item ellipsize**.
    //
    // The **content** keeps the room it needs: the page's rows and their help
    // lines are what the page is for, and a side menu that squeezes them out
    // would trade one cut for another. So the menu never takes the last of
    // the content's room — and at 800×600, where the page has little, that is
    // what decides it.
    let nav_wanted = accent_w + pad + icon_edge + gap + widest + pad;
    let nav_max = (band.w - 2.0 * pad - SETTINGS_CONTENT_MIN_W * cfg.scale).max(0.0);
    // A narrow page collapses the menu to **icons only**:
    // the names are the heading's and the tooltip's, and the controls keep the
    // room the named menu would have taken.
    let icons_only = band.w < SIDE_MENU_ICON_BELOW_W * cfg.scale;
    let nav_w = if icons_only {
        on_grid(
            (accent_w + pad + icon_edge + pad)
                .min(nav_max)
                .min(band.w * 0.5),
            cfg,
        )
    } else {
        on_grid(
            nav_wanted
                .clamp(
                    (SIDE_MENU_MIN_W * cfg.scale).min(nav_max),
                    SIDE_MENU_MAX_W * cfg.scale,
                )
                .min(band.w * 0.5),
            cfg,
        )
    };
    let list = Band::at(band.x + pad, body_top, nav_w, body_bottom - body_top);
    // Rows keep their **full** height; a short window scrolls the list instead of
    // shrinking the rows. The row's height is the **button** height, so the side
    // menu and the foot carry the same control.
    let item_h = tokens.button_h;
    let total_items = SECTIONS.len();
    let nav_visible = ((list.h / item_h.max(1.0)).floor() as usize).clamp(1, total_items.max(1));
    let nav_fits = total_items <= nav_visible;
    let nav_max_scroll = if nav_fits {
        0
    } else {
        total_items - nav_visible
    };
    let nav_scroll = page.nav_scroll.min(nav_max_scroll);
    let nav_bar_w = if nav_fits {
        0.0
    } else {
        on_grid(cfg.scrollbar_width, cfg).min(list.w)
    };
    let items: Vec<PageNavItem> = SECTIONS
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let shown = index >= nav_scroll && index < nav_scroll + nav_visible;
            let top = list.y + index.saturating_sub(nav_scroll) as f32 * item_h;
            let row = if shown {
                Band::at(list.x, top, list.w - nav_bar_w, item_h)
            } else {
                Band::at(list.x, list.y, 0.0, 0.0)
            };
            let icon = Band::at(
                row.x + accent_w + pad,
                row.y + centred(row.h - icon_edge, cfg),
                icon_edge.min(row.h),
                icon_edge.min(row.h),
            );
            let title_x = icon.x + icon.w + gap;
            PageNavItem {
                index,
                band: row,
                // The bar is **inside** the row's plate, inset two pixels from
                // its top and bottom.
                accent: Band::at(
                    row.x,
                    row.y + bar_inset,
                    accent_w,
                    (row.h - 2.0 * bar_inset).max(0.0),
                ),
                icon,
                title: if icons_only {
                    Band::at(title_x, row.y, 0.0, row.h)
                } else {
                    Band::at(
                        title_x,
                        row.y,
                        (row.x + row.w - pad - title_x).max(0.0),
                        row.h,
                    )
                },
                active: index == page.category,
            }
        })
        .collect();
    let nav_bar = if nav_fits {
        Band::at(list.x + list.w, list.y, 0.0, 0.0)
    } else {
        Band::at(list.x + list.w - nav_bar_w, list.y, nav_bar_w, list.h)
    };
    let nav_thumb = if nav_fits {
        None
    } else {
        page_thumb(
            total_items,
            nav_visible,
            nav_max_scroll,
            nav_scroll,
            nav_bar.h,
            cfg.tree_row_height,
        )
        .map(|(y, h)| Band::at(nav_bar.x, nav_bar.y + y, nav_bar.w, h.min(nav_bar.h)))
    };
    let nav = PageNav {
        list,
        items,
        visible: nav_visible,
        scroll: nav_scroll,
        max_scroll: nav_max_scroll,
        scrollbar: nav_bar,
        thumb: nav_thumb,
        icons_only,
    };
    (body_top, body_bottom, list, nav)
}

/// The foot across the page's whole width: its rule, its sentence and its buttons.
pub(super) fn page_foot(
    band: &Band,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> (f32, Band, [Option<Band>; SETTINGS_BUTTONS.len()], Band) {
    // A **one pixel** `divider` rule on top, twelve pixels of padding, and the
    // buttons **right-aligned** in the order **OK · Cancel** — the primary
    // action first of the group.
    //
    // The rule is the foot's own top edge and the buttons stand below it, so
    // the rule and a button's rim are two lines with the foot's padding
    // between them — and not one two-pixel band.
    let tokens = crate::look::FormTokens::from(cfg);
    let foot_pad = tokens.foot_pad;
    let foot_h = tokens.button_h + 2.0 * foot_pad;
    let foot = Band::at(band.x, band.y + band.h - foot_h, band.w, foot_h);
    let foot_inner = Band::at(
        foot.x + foot_pad,
        foot.y + foot_pad,
        (foot.w - 2.0 * foot_pad).max(0.0),
        tokens.button_h,
    );
    let foot_buttons = foot_button_bands(
        &foot_inner,
        tokens.button_h,
        m,
        cfg,
        &SETTINGS_BUTTONS.map(|button| button.label()),
    );
    let sentence_right = foot_buttons
        .iter()
        .flatten()
        .next()
        .map(|first| first.x - foot_pad)
        .unwrap_or(foot_inner.x + foot_inner.w);
    let foot_sentence = Band::at(
        foot_inner.x,
        foot_inner.y,
        (sentence_right - foot_inner.x).max(0.0),
        foot_inner.h,
    );

    (foot_pad, foot, foot_buttons, foot_sentence)
}

/// A foot's buttons, **right-aligned** in the order they are drawn and hit,
/// each in its own slot: the page's foot is **OK · Cancel**, and the
/// colour sheet's is **OK · Cancel · Reset** — the **primary** action first and
/// the secondary ones after it.
///
/// The widths are the localised labels' own, measured the way the window's
/// dialogs measure theirs — the label plus the page's padding on both sides — and
/// every distance is the density's or the grid's, so the page draws no constant
/// of its own. The row is walked from its **right** edge because that is what
/// right-aligned means: the last label's right edge is the foot's, and the
/// others follow to its left.
///
/// A button that does not fit the foot is left out — the page is as narrow as the
/// window, and a band pushed past the left edge would be a button nobody can
/// press. Its slot stays `None`, so the others keep their identity and their
/// order; a dropped *Cancel* cannot make *OK* answer as *Cancel*.
///
/// The **labels** became an argument with the colour sheet (settings-input
/// **T4**) for the same reason: a second foot-fitter would be a second "how wide
/// is a button".
pub(crate) fn foot_button_bands<const N: usize>(
    foot: &Band,
    row_h: f32,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    labels: &[String; N],
) -> [Option<Band>; N] {
    // The buttons are the **forms polish's** buttons: the token's own padding,
    // gap and narrowest width. The density's numbers are the page's own — the
    // rows' and the groups' — and a foot whose buttons were composed by a
    // second set of numbers would be the second answer to "how wide is a
    // button" that this repository keeps finding.
    let tokens = crate::look::FormTokens::from(cfg);
    let button_pad = tokens.button_pad;
    let button_gap = tokens.button_gap;
    let button_min_w = tokens.button_min_w;
    let mut bands: [Option<Band>; N] = [None; N];
    let mut right = foot.x + foot.w;
    for (index, label) in labels.iter().enumerate().rev() {
        let width = (on_grid(m.width(label), cfg) + 2.0 * button_pad).max(button_min_w);
        let left = right - width;
        if width <= 0.0 || left < foot.x {
            break;
        }
        bands[index] = Some(Band::at(left, foot.y, width, row_h.min(foot.h)));
        right = left - button_gap;
    }
    bands
}

/// The sheet's own width for a row of foot **labels** — the same widths
/// [`foot_button_bands`] gives and the sum of them plus the gaps, so the sheet
/// is measured to hold its foot and no second arithmetic decides the fit.
pub(super) fn foot_labels_width(labels: &[String; 3], m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    let tokens = crate::look::FormTokens::from(cfg);
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            (on_grid(m.width(label), cfg) + 2.0 * tokens.button_pad).max(tokens.button_min_w)
        })
        .collect();
    widths.iter().sum::<f32>() + tokens.button_gap * (widths.len() as f32 - 1.0)
}
