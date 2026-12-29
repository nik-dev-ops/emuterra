use super::*;

/// The **Settings page**, when its tab is the one showing.
///
/// ## Why the layout is handed over and not measured here
///
/// Because the painter and the hit map have to read the **same** bands: a page
/// whose category tab was drawn at `x` and clicked at `x + 4` is a control that
/// does nothing, and it is the defect the whole [`HitMap`] exists to prevent. So
/// the window measures the page **once** per frame ([`crate::settings_page::page_layout`])
/// and hands the answer to both.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsPageView<'a> {
    /// The page's model — its category, its scroll, its pending values.
    pub page: &'a crate::settings_page::SettingsPage,
    /// The effective settings image, including what is currently on disk.
    pub settings: &'a emuterra_session::Settings,
    /// The rows the layout was measured from, in the model's order.
    pub groups: &'a [crate::settings_page::PageGroup],
    /// Where every band of the page is.
    pub layout: &'a crate::settings_page::PageLayout,
}

pub(crate) fn settings_page_hits(view: &SettingsPageView<'_>) -> Vec<Spot> {
    use crate::settings_page::SETTINGS_BUTTONS;

    let layout = view.layout;
    let mut hits: Vec<Spot> = Vec::new();
    let foot = layout.property.y + layout.property.h;
    let on_page = |band: &Band| {
        !band.is_empty() && band.y >= layout.property.y - 0.01 && band.y + band.h <= foot + 0.01
    };

    for item in &layout.nav.items {
        if !item.band.is_empty() {
            hits.push(Spot {
                hit: Hit::PageCategory(item.index),
                band: item.band,
            });
        }
    }

    // The search field, and the hits' list drawn **over** the property page: a
    // click on a hit must reach the hit and not the row the plate covers.
    //
    // The hits are pushed **before** the rows below on purpose: the plate is
    // painted **over** them, and the smallest-area rule keeps the **first** of two
    // equal bands — so on the rows where the plate's row and a property row have
    // exactly the plate's width, the click has to be the hit's. The plate's rows
    // are the same width as the property's, so this tie is the ordinary case, not
    // an edge.
    if !layout.search.well.is_empty() {
        hits.push(Spot {
            hit: Hit::PageSearch,
            band: layout.search.well,
        });
    }
    if !layout.keybindings_link.is_empty() {
        hits.push(Spot {
            hit: Hit::PageKeybindings,
            band: layout.keybindings_link,
        });
    }
    if !layout.help_disclosure.is_empty() {
        hits.push(Spot {
            hit: Hit::PageHelpDisclosure,
            band: layout.help_disclosure,
        });
    }
    if !layout.search_clear.is_empty() {
        hits.push(Spot {
            hit: Hit::PageSearchClear,
            band: layout.search_clear,
        });
    }
    for row in &layout.hit_rows {
        if !row.row.is_empty() {
            hits.push(Spot {
                hit: Hit::PageHit(row.index),
                band: row.row,
            });
        }
    }

    // The open **colour sheet** and its controls come **first**, before every
    // row band below: the sheet is drawn over the page, and a click aimed at
    // the sheet must not be answered by the row under it (the floating panels'
    // own rule, `hit_test`'s comment) — the pointer's intercept closes the sheet
    // on a click *outside* it, so inside the plate these are the only answers.
    if let Some(sheet) = layout.colour.as_ref() {
        hits.push(Spot {
            hit: Hit::PageColourHue,
            band: sheet.hue,
        });
        hits.push(Spot {
            hit: Hit::PageColourSquare,
            band: sheet.square,
        });
        hits.push(Spot {
            hit: Hit::PageColourHex,
            band: sheet.hex.well,
        });
        for (slot, button) in sheet.foot.iter().zip(crate::settings_page::COLOUR_FOOT) {
            if let Some(band) = slot {
                hits.push(Spot {
                    hit: Hit::PageColourButton(button),
                    band: *band,
                });
            }
        }
    }

    // A band the **hits plate** or the open sheet covers is not a target: the
    // rule the plate already keeps — a click that reached a control the person
    // cannot see would change what is hidden. Their controls, Resets and swatches
    // wait for the plate.
    let sheet_band = layout.colour.map(|sheet| sheet.panel);
    let covered_by_plate = |band: &Band| {
        layout
            .hits_plate
            .is_some_and(|plate| overlaps(band, &plate))
            || sheet_band.is_some_and(|sheet| overlaps(band, &sheet))
    };
    // While the **colour sheet** is open the page's own rows are not targets at
    // all. The sheet is modal for the pointer — `app/mouse/pointer.rs` answers a
    // click inside it from the sheet's own bands and spends a click outside it on
    // closing it — and the row the sheet sits on is the *smaller* band of the two,
    // so leaving the rows in the map let the smallest-area rule answer a press in
    // the middle of the saturation/value square with `Hit::PageRow`: the sheet
    // never saw the click, the draft never moved, and *OK* wrote the colour that
    // was already there. The map therefore says what the pointer answers.
    let sheet_is_open = layout.colour.is_some();

    let mut row_index = 0usize;
    for (group_layout, group) in layout.groups.iter().zip(view.groups) {
        for (row_layout, row) in group_layout.rows.iter().zip(&group.rows) {
            let index = row_index;
            row_index += 1;
            if sheet_is_open {
                // The index space still walks every row — the sheet's own targets
                // name the row they opened on by that index.
                continue;
            }
            if on_page(&row_layout.upper) {
                // The **swatch** of a colour row is pushed **before** the row's
                // own band: it is the smallest target on the line, its door opens
                // the picker, and the smallest-area rule with the first-band
                // tie-break is what keeps it answerable.
                if !row_layout.swatch.is_empty()
                    && on_page(&row_layout.swatch)
                    && !covered_by_plate(&row_layout.swatch)
                {
                    hits.push(Spot {
                        hit: Hit::PageColourChip(index),
                        band: row_layout.swatch,
                    });
                }
                hits.push(Spot {
                    hit: Hit::PageRow(index),
                    band: row_layout.upper,
                });
                // The row's **control** and **Reset** are drawn under the hits'
                // plate, so while the plate covers them they are not targets: a
                // click that reached one would change a control the person cannot
                // see (the rule this function's own doc gives — a target for
                // something that is not on screen is a click on a control nobody
                // can see). The row itself stays a target, so the page is never a
                // hole under the plate.
                if !covered_by_plate(&row_layout.control.band()) {
                    hits.push(Spot {
                        hit: Hit::PageControl(index),
                        band: row_layout.control.band(),
                    });
                }
            }
            if row.is_modified()
                && !row_layout.reset.is_empty()
                && on_page(&row_layout.reset)
                && !covered_by_plate(&row_layout.reset)
            {
                hits.push(Spot {
                    hit: Hit::PageReset(index),
                    band: row_layout.reset,
                });
            }
        }
    }

    // The scrollbar: the two arrows and the rail, only while the bar is drawn.
    if !layout.scroll_up.is_empty() {
        hits.push(Spot {
            hit: Hit::PageScrollUp,
            band: layout.scroll_up,
        });
        hits.push(Spot {
            hit: Hit::PageScrollDown,
            band: layout.scroll_down,
        });
        hits.push(Spot {
            hit: Hit::PageScroll,
            band: layout.scroll_rail,
        });
        // The **thumb** is a target of its own, and it is pushed
        // **after** the rail: the smallest-area rule is what decides between them
        // and the thumb is the smaller band, but the order keeps the two visible in
        // `HitMap::spots` the way they are drawn.
        if let Some(thumb) = layout.scroll_thumb {
            hits.push(Spot {
                hit: Hit::PageScrollThumb,
                band: thumb,
            });
        }
    }

    // The foot buttons, each in the slot the layout kept for it — a slot is
    // `None` only when the foot is too narrow for that button, and a button that is
    // not drawn is not a target.
    for (slot, button) in layout.foot_buttons.iter().zip(SETTINGS_BUTTONS) {
        if let Some(band) = slot {
            hits.push(Spot {
                hit: Hit::SettingsButton(button),
                band: *band,
            });
        }
    }
    hits
}

#[allow(
    clippy::too_many_arguments,
    reason = "the page is one picture drawn from the model, the layout, the groups it was measured from, the icons and the window's state; a request struct would only rename the last five"
)]
pub fn paint_settings_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    settings: &emuterra_session::Settings,
    groups: &[crate::settings_page::PageGroup],
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
) {
    if layout.page.is_empty() {
        return;
    }

    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    paint_page_nav(m, c, cfg, layout, page, icons, state);

    paint_page_search(m, c, cfg, layout, page, icons, state);

    paint_page_groups(m, c, cfg, layout, page, groups, icons, state);

    paint_page_search_hits(m, c, cfg, layout, page, settings, state);

    paint_page_scrollbar(c, cfg, layout, state);

    paint_page_foot(m, c, cfg, layout, page, state);
    paint_page_popup(m, c, cfg, layout, page);

    paint_page_colour_sheet(m, c, cfg, layout, page, state);
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The left category list and the heading.
fn paint_page_nav(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
) {
    use emuterra_session::sections::SECTIONS;

    // --- the left category list ---------------------------------------------
    // One row per section: a small icon and the name. The hover row is
    // `mix(surface_1, surface_3, 0.5)`, and the 2 px focus ring is around the
    // selected row **only while the list has the keyboard**.
    let title_m = m.with_px(crate::settings_page::title_px(m));
    let tokens = crate::look::FormTokens::from(cfg);
    let nav_hover = crate::look::mix(cfg.surface_1, cfg.surface_3, 0.5);
    fill(c, &layout.nav.list, cfg.surface_0);
    for item in &layout.nav.items {
        if item.band.is_empty() {
            continue;
        }
        let hit = crate::chrome::Hit::PageCategory(item.index);
        let interaction = crate::look::interaction_of(&hit, state, true);
        if item.active {
            // The selected row is a plate of its own: `surface_3`, the theme's
            // own corner radius, and **no border**.
            c.rects.push(
                Rect::solid(
                    item.band.x,
                    item.band.y,
                    item.band.w,
                    item.band.h,
                    cfg.surface_3,
                )
                .rounded(cfg.corner_radius),
            );
            // The **accent bar**: three pixels wide, inside the plate, two
            // pixels in from the top and the bottom.
            fill(c, &item.accent, cfg.accent);
        } else if interaction == crate::look::Interaction::Hover {
            fill(c, &item.band, nav_hover);
        }
        if page.focus == crate::settings_page::PageFocus::Categories
            && page.nav_focused
            && item.active
        {
            focus_ring(c, &item.band, cfg);
        }
        let section = SECTIONS.get(item.index).copied().unwrap_or("");
        icon_quad(
            c,
            icons,
            crate::icons::IconId(crate::settings_page::section_icon(section)),
            item.icon.x,
            item.icon.y,
            item.icon.w,
        );
        let color = if item.active {
            tokens.label
        } else {
            cfg.text_muted
        };
        // Icons-only on a narrow page: the name is the
        // heading's and the tooltip's, not the row's.
        if !layout.nav.icons_only {
            push_page_label(
                c,
                m,
                &item.title,
                &crate::settings_page::category_title(section),
                color,
                FaceId::UI,
            );
        }
    }
    if !layout.nav.scrollbar.is_empty() {
        fill(c, &layout.nav.scrollbar, cfg.surface_2);
        if let Some(thumb) = layout.nav.thumb {
            c.rects.push(
                Rect::solid(thumb.x, thumb.y, thumb.w, thumb.h, cfg.text_muted)
                    .rounded(thumb.w * 0.5),
            );
        }
    }
    // The category's heading: the one title-size line of the content.
    let heading = SECTIONS
        .get(page.category)
        .map(|section| crate::settings_page::category_title(section))
        .unwrap_or_default();
    push_page_label(
        c,
        &title_m,
        &layout.heading,
        &heading,
        cfg.text_primary,
        FaceId::UI_STRONG,
    );
    // The Keyboard section's link: the accent, underlined, at the heading's right
    // end — the way to the Keybindings dialog, where a key is recorded.
    if !layout.keybindings_link.is_empty() {
        let link = layout.keybindings_link;
        let hit = crate::chrome::Hit::PageKeybindings;
        let look = crate::look::surface_for(crate::look::interaction_of(&hit, state, true), cfg);
        plate(c, &link, &look, cfg);
        let text = crate::settings_page::keybindings_link_label();
        let inset = cfg.density.pad_px(cfg.spacing_unit);
        let band = Band::at(
            link.x + inset,
            link.y,
            (link.w - 2.0 * inset).max(0.0),
            link.h,
        );
        push_page_label(c, m, &band, &text, cfg.accent, FaceId::UI);
        let width = m.width(&text).min(band.w);
        let underline = cfg.border_px.max(1.0);
        fill(
            c,
            &Band::at(band.x, text_y(&band, m) + m.line_height(), width, underline),
            cfg.accent,
        );
    }

    // The **help disclosure**: a quiet plate that opens
    // or closes the rows' help, beside the heading or on a line under it.
    if !layout.help_disclosure.is_empty() {
        let disc = layout.help_disclosure;
        let hit = crate::chrome::Hit::PageHelpDisclosure;
        let look = crate::look::surface_for(crate::look::interaction_of(&hit, state, true), cfg);
        plate(c, &disc, &look, cfg);
        let text = crate::settings_page::help_disclosure_label(page.help_expanded);
        let inset = cfg.density.pad_px(cfg.spacing_unit);
        // The chevron is an **icon**: the interface font has no arrow glyph,
        // and the one it was drew an empty box before the word.
        let edge = crate::type_scale::on_grid(cfg.small_icon_px, cfg).min(disc.h);
        icon_quad(
            c,
            icons,
            crate::settings_page::help_disclosure_icon(page.help_expanded),
            disc.x + inset,
            disc.y + (disc.h - edge) * 0.5,
            edge,
        );
        let after = edge + crate::type_scale::on_grid(cfg.spacing_unit, cfg);
        let band = Band::at(
            disc.x + inset + after,
            disc.y,
            (disc.w - 2.0 * inset - after).max(0.0),
            disc.h,
        );
        push_page_label(c, m, &band, &text, look.text, FaceId::UI);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The search field.
fn paint_page_search(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
) {
    // --- the search field ---------------------------------------------------
    // The **one** field painter: the search box is a field like every other,
    // and a field with a bevel is a field with a chisel-cut edge. The keyboard
    // is **in** it: the accent border and the outer ring say where the next
    // letter will go.
    paint_field_plate(
        c,
        cfg,
        &layout.search.well,
        page.focus == crate::settings_page::PageFocus::Search,
    );
    icon_quad(
        c,
        icons,
        crate::icons::IconId("search"),
        layout.search_icon.x,
        layout.search_icon.y,
        layout.search_icon.w,
    );
    // The **field's** display, and its caret: the value goes
    // through `Field::display` — the one projection every field in this window is
    // drawn from — and the caret is in the same unit, `display_caret()`.
    //
    // A query longer than the well is drawn **scrolled to the caret**, so the bar
    // a person is moving stays on the line: `search_window` is the one place that
    // decides how much of it is shown, and the caret is placed by the width of the
    // shown text **before** it, measured in the face the text is drawn with.
    let display = page.search.display();
    let focused = page.focus == crate::settings_page::PageFocus::Search;
    let (start, shown) = if focused {
        crate::settings_page::search_window(
            &display,
            page.search.display_caret(),
            layout.search.text.w,
            &|text| m.width(text),
        )
    } else {
        (0, display.clone())
    };
    if !display.is_empty() {
        let selection = page.search.display_selection().and_then(|(from, to)| {
            let visible_end = start + shown.graphemes(true).count();
            let from = from.max(start);
            let to = to.min(visible_end);
            (from < to).then_some((from - start, to - start))
        });
        super::form::paint_field_text(
            c,
            m,
            cfg,
            &layout.search.text,
            super::form::FieldText {
                value: &shown,
                selection,
            },
            cfg.text_primary,
            FaceId::UI,
        );
    } else {
        // An empty sunken box is a box nobody knows the use of,
        // so the field says what it is. The placeholder is the **catalogue's**
        // word in the **muted** colour, so it reads as a hint and not as a
        // value.
        let placeholder = crate::settings_page::search_placeholder();
        push_page_label(
            c,
            m,
            &layout.search.text,
            &placeholder,
            cfg.text_muted,
            FaceId::UI,
        );
    }
    // The caret, while the field has the keyboard — with an empty query too, so a
    // person who clicked the well can see where the first letter will land. Its `x`
    // is the width of the shown text **before** it, in the unit the text is drawn
    // in, and the bar is [`field_caret_band`]'s — the one home the modal's input
    // row, the quick-connect field and the row's edit draw with.
    if focused {
        let before: String = shown
            .graphemes(true)
            .take(page.search.display_caret().saturating_sub(start))
            .collect();
        let caret_x = layout.search.text.x + m.width(&before);
        if caret_x <= layout.search.text.x + layout.search.text.w {
            fill(
                c,
                &field_caret_band(layout.search.text, caret_x, m),
                cfg.text_primary,
            );
        }
    }

    // The clear (×) button inside the well's right end.
    if !layout.search_clear.is_empty() {
        let clear_hit = crate::chrome::Hit::PageSearchClear;
        let look =
            crate::look::surface_for(crate::look::interaction_of(&clear_hit, state, true), cfg);
        plate(c, &layout.search_clear, &look, cfg);
        let edge = cfg
            .small_icon_px
            .min(layout.search_clear.w)
            .min(layout.search_clear.h);
        icon_quad(
            c,
            icons,
            crate::icons::IconId("close"),
            layout.search_clear.x + (layout.search_clear.w - edge) * 0.5,
            layout.search_clear.y + (layout.search_clear.h - edge) * 0.5,
            edge,
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The groups and their rows.
fn paint_page_groups(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    groups: &[crate::settings_page::PageGroup],
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
) {
    let help_m = m.with_px(crate::settings_page::help_px(m));
    let tokens = crate::look::FormTokens::from(cfg);
    // --- the groups and their rows ------------------------------------------
    let foot = layout.property.y + layout.property.h;
    // The row's index **in the page's drawn order** — the index every page hit is
    // named by (`Hit::PageRow`, `Hit::PageControl`), so the row this loop paints is
    // the row a click on it names.
    let mut row_index = 0usize;
    for (group_layout, group) in layout.groups.iter().zip(groups) {
        if group_layout.visible.is_empty() {
            continue;
        }
        // A group is a **title**, a **one pixel** `divider` rule six pixels
        // under it, and the rows — there is **no frame** and no etched edge
        // around it. The title is `font_px × 1.05` in the `heading` colour,
        // and the rule is the token's own hairline.
        let group_m = m.with_px(crate::design::tokens(cfg).type_size.section);
        // The group's title is **clipped** with the rest of the content: the
        // rows scroll under the page's **section title**, and a title that
        // scrolled under it was drawn **over** it — the row's indent was glued
        // to the title's words. A title that is not wholly inside the viewport
        // is not drawn at all, the same rule the rows follow.
        let title_fits = group_layout.title.y >= layout.property.y
            && group_layout.title.y + group_layout.title.h <= foot + 0.01;
        if title_fits {
            push_page_label(
                c,
                &group_m,
                &group_layout.title,
                &group.legend,
                tokens.label,
                FaceId::UI_STRONG,
            );
            fill(c, &group_layout.rule, tokens.divider);
        }

        for (row_layout, row) in group_layout.rows.iter().zip(&group.rows) {
            let index = row_index;
            row_index += 1;
            paint_page_row(
                m, c, cfg, layout, page, icons, state, &help_m, row_layout, row, index, foot,
            );
        }

        paint_group_preview(m, c, cfg, layout, &help_m, group_layout, foot);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// One row of a group: its plate, label, control, description and message.
fn paint_page_row(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    icons: crate::icons::IconResolver<'_>,
    state: &ChromeState<'_>,
    help_m: &Measurer,
    row_layout: &crate::settings_page::PageRowLayout,
    row: &crate::settings_page::PageRow,
    index: usize,
    foot: f32,
) {
    let upper_fits = row_layout.upper.y >= layout.property.y
        && row_layout.upper.y + row_layout.upper.h <= foot + 0.01;
    let lower_fits = row_layout.lower.y >= layout.property.y
        && row_layout.lower.y + row_layout.lower.h <= foot + 0.01;
    // A row is drawn **whole** or not at all: a row whose help block does
    // not fit was drawn with its label and its control and **without** its
    // description, and a setting that shows half of itself reads as a
    // setting with no description at all.
    let row_fits = upper_fits && lower_fits;

    // The row's own interaction: a hover or a held press takes the window's
    // plate, the same answer a tree row gives, so a row the person is
    // pointing at is a row they can see they are pointing at.
    //
    // A row that does **not** fit whole is not drawn at all: half a row is
    // a row with no description and a control nobody can read as a whole.
    let row_hit = crate::chrome::Hit::PageRow(index);
    let row_look =
        crate::look::surface_for(crate::look::interaction_of(&row_hit, state, true), cfg);
    if row_fits {
        plate(c, &row_layout.upper, &row_look, cfg);
        // The control is a target of its own, drawn inside the row, and it takes
        // its own interaction plate for the same reason.
        let control_hit = crate::chrome::Hit::PageControl(index);
        let control_look =
            crate::look::surface_for(crate::look::interaction_of(&control_hit, state, true), cfg);
        plate(c, &row_layout.control.band(), &control_look, cfg);
    }

    // The selected row is drawn as the window's
    // `surface_2` plate: the same fill the window uses for a row that is
    // above the band. It is filled before the text, so the words stay
    // readable on it.
    //
    // **Not** while one of the row's controls has the caret: the focus is
    // then the **field's own** two pixel ring, and a row that is filled and
    // ringed from the label to the scrollbar says something else — that the
    // whole row is the thing being typed into.
    let editing = page.edit.as_ref().is_some_and(|edit| edit.key == row.key);
    if page.selected_row == Some(row.key) && row_fits && !editing {
        fill(c, &row_layout.upper, cfg.surface_2);
        // And while the **rows** have the keyboard it carries the window's
        // focus ring, so *this is the row `Up`/`Down` will move from* is a
        // mark a person can see. Row selection is a fill only; only a
        // concrete control gets a ring.
    }

    if row_fits {
        // A label is **wrapped** into the label column, never cut: the first
        // line stands where a one-line label does, the others under it.
        let label_lines = crate::chrome::wrap_row_text(m, &row.label, row_layout.label.w);
        let label_line_h = crate::type_scale::on_grid(m.line_height(), cfg);
        for (n, line) in label_lines.iter().enumerate() {
            let band = Band::at(
                row_layout.label.x,
                row_layout.label.y + n as f32 * label_line_h,
                row_layout.label.w,
                row_layout.label.h,
            );
            push_page_label(c, m, &band, line, cfg.text_primary, FaceId::UI);
        }
        // The caret the **field** holds, in the unit the text is drawn in; the display and the caret come from the same
        // field and the same projection, and the pending value stays the
        // value (a mask must never reach the file).
        let edited = page
            .edit
            .as_ref()
            .filter(|edit| edit.key == row.key)
            .map(|edit| {
                (
                    edit.field.display(),
                    edit.field.display_caret(),
                    edit.field.display_selection(),
                )
            });
        // **Listening**: the field's plate shows the pending first step
        // **with its modifiers** — the spelling is the grammar's own —
        // while the chord waits for its second. The draft keeps the text:
        // the plate shows what the capture has heard, and the capture's
        // result later replaces the selection in the draft itself.
        let listening = page
            .capture
            .as_ref()
            .filter(|capture| capture.key == row.key)
            .and_then(|capture| capture.pending_step());
        // A colour nobody changed says the colour that is **drawn**, muted:
        // the stored default is another theme's.
        let inherited = (edited.is_none() && listening.is_none() && !row.is_modified())
            .then(|| layout.row_colour_hex.get(index).cloned().flatten())
            .flatten();
        let (text, edit) = match listening {
            Some(step) => (step, None),
            None => match edited {
                Some((display, caret, selection)) => {
                    (display, Some(super::form::FieldEdit { caret, selection }))
                }
                None => (inherited.clone().unwrap_or_else(|| row.shown_value()), None),
            },
        };
        // A colour's **chip**: the swatch and a button — the picker's
        // second door. What it wears is the **effective** colour — what the
        // window draws now — not the row's string, because a theme-role key
        // that equals the schema default draws the *theme*, and a chip
        // painted from the file's hex would be the chip that lies (the
        // analysis's R1). The plate on hover and press says it is a
        // control, the same answer every other target on the page gives.
        if !row_layout.swatch.is_empty() {
            let sw = row_layout.swatch;
            let effective = layout
                .row_colour_hex
                .get(index)
                .and_then(|slot| slot.as_deref())
                .and_then(emuterra_session::colour::hex_to_rgba);
            let tint = effective.unwrap_or(cfg.surface_0);
            let chip_hit = crate::chrome::Hit::PageColourChip(index);
            let interaction = crate::look::interaction_of(&chip_hit, state, true);
            if interaction != crate::look::Interaction::Rest {
                let lift = 2.0 * cfg.scale;
                let around = Band::at(
                    sw.x - lift,
                    sw.y - lift,
                    sw.w + 2.0 * lift,
                    sw.h + 2.0 * lift,
                );
                plate(c, &around, &crate::look::surface_for(interaction, cfg), cfg);
            }
            // One hairline rim in the border's colour, so a chip as dark as the page
            // is still a chip.
            c.rects.push(
                Rect::solid(sw.x, sw.y, sw.w, sw.h, tint)
                    .bordered(crate::look::FormTokens::from(cfg).hairline, cfg.border)
                    .rounded(cfg.corner_radius),
            );
        }
        // The **focused control** carries the focus ring: only the control
        // the keyboard is on is ringed — never the whole row, whose label
        // the row-wide ring used to sit on.
        let focused_control = page.focus == crate::settings_page::PageFocus::Rows
            && page.selected_row == Some(row.key);
        let first_label = c.labels.len();
        paint_page_control(c, m, cfg, &row_layout.control, &text, edit, focused_control);
        if inherited.is_some() {
            for label in &mut c.labels[first_label..] {
                label.color = cfg.text_muted;
            }
        }
        if !row_layout.unit.is_empty() {
            if let Some(unit) = crate::settings_page::unit_label(row.key) {
                push_page_label(
                    c,
                    help_m,
                    &row_layout.unit,
                    &unit,
                    cfg.text_muted,
                    FaceId::UI,
                );
            }
        }
        // The **reset**: a small icon button after the group's widest
        // control, drawn only while the row differs from its default, and
        // with the default beside it (`Default: 6`) so the button says what
        // it restores. The column is the same on every row of the group.
        if row.is_modified() && !row_layout.reset.is_empty() {
            let reset_hit = crate::chrome::Hit::PageReset(index);
            let reset_look =
                crate::look::surface_for(crate::look::interaction_of(&reset_hit, state, true), cfg);
            plate(c, &row_layout.reset, &reset_look, cfg);
            let edge = cfg
                .small_icon_px
                .min(row_layout.reset.w)
                .min(row_layout.reset.h);
            icon_quad(
                c,
                icons,
                crate::icons::IconId("sftp_refresh"),
                row_layout.reset.x + (row_layout.reset.w - edge) * 0.5,
                row_layout.reset.y + (row_layout.reset.h - edge) * 0.5,
                edge,
            );
            if !row_layout.default_text.is_empty() {
                push_page_label(
                    c,
                    help_m,
                    &row_layout.default_text,
                    &row.default_line(),
                    cfg.text_muted,
                    FaceId::UI,
                );
            }
        }
    }

    if !row_fits {
        return;
    }
    if let Some(doc) = row.doc {
        // The description is **wrapped**, not cut: a row's own words end
        // in a sentence, and a sentence with a `…` in it says nothing.
        // The layout measured how many lines the words take, and the
        // painter draws them one under the other.
        let lines = crate::chrome::wrap_row_text(help_m, doc, row_layout.doc.w);
        let line_h = help_m.line_height();
        if row_layout.doc_lines == 0 {
            // Collapsed: the sentence is the row's tooltip.
        } else if row_layout.doc_lines == 1 && lines.len() > 1 {
            // One line beside a message, cut with an ellipsis.
            let band = Band::at(row_layout.doc.x, row_layout.doc.y, row_layout.doc.w, line_h);
            push_page_label(
                c,
                help_m,
                &band,
                &help_m.ellipsize(doc, row_layout.doc.w),
                cfg.text_muted,
                FaceId::UI,
            );
        } else {
            for (index, line) in lines.iter().enumerate() {
                let band = Band::at(
                    row_layout.doc.x,
                    row_layout.doc.y + line_h * index as f32,
                    row_layout.doc.w,
                    line_h,
                );
                push_page_label(c, help_m, &band, line, cfg.text_muted, FaceId::UI);
            }
        }
    }
    // The row's message sits beside the description, in the second
    // line's right half. A clamp is a warning and a
    // refusal is a value the schema would not take; the colour says which
    // and the words say it too, so the colour is never the only signal.
    if let Some(message) = &row.message {
        let color = match message {
            crate::settings_page::RowMessage::Clamped { .. } => cfg.warning,
            crate::settings_page::RowMessage::Refused { .. } => cfg.danger,
        };
        let text = message.shown(row.key);
        push_page_label(c, help_m, &row_layout.message, &text, color, FaceId::UI);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// A group's terminal preview, whole or not at all.
fn paint_group_preview(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    help_m: &Measurer,
    group_layout: &crate::settings_page::PageGroupLayout,
    foot: f32,
) {
    // The **terminal preview**: the *Terminal* page's *Text* box carries a
    // picture of the terminal it is configuring, so the family, the size
    // and the line height are read together with what they make.
    //
    // The preview is drawn **whole or not at all**, like a row: a sample
    // cut in half says nothing about the size it is a sample of.
    if let Some(preview) = &group_layout.preview {
        let well = preview.well;
        let fits = well.y >= layout.property.y && well.y + well.h <= foot + 0.01;
        if fits {
            push_page_label(
                c,
                help_m,
                &preview.caption,
                &crate::settings_page::preview_caption(),
                cfg.text_muted,
                FaceId::UI,
            );
            // The well is the **terminal's** own background — the palette's,
            // with the override — so the picture is the terminal the page is
            // configuring and not a decoration beside it.
            fill(c, &well, preview.preview.background);
            // The sample is drawn in the **terminal's own face**, at the size
            // the page holds: the point of the picture is the size.
            let sample_m = m.with_px(preview.preview.glyph_px);
            let pad = crate::settings_preview::PREVIEW_PAD;
            let mut y = well.y + pad;
            let shown = preview.preview.lines_that_fit(well.h);
            for line in preview.preview.lines.iter().take(shown) {
                let band = Band::at(
                    well.x + pad,
                    y,
                    (well.w - 2.0 * pad).max(0.0),
                    preview.preview.line_px,
                );
                c.labels.push(Label {
                    x: band.x,
                    y: band.y,
                    text: sample_m.ellipsize(line, band.w),
                    color: preview.preview.foreground,
                    face: FaceId::TERMINAL,
                    px: preview.preview.glyph_px,
                });
                y += preview.preview.line_px;
            }
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The search's hits.
fn paint_page_search_hits(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    settings: &emuterra_session::Settings,
    state: &ChromeState<'_>,
) {
    // --- the search's hits ---------------------------------------------------
    // A list of the hits, drawn **over** the property page, under
    // the search field. The page behind it is still the page — the plate is the
    // window's one floating-list panel (`paint_popup_panel`), the same panel a
    // select's list and a menu stand in — and its words go through `push_page_label`, the page's one
    // text path.
    if let Some(hits_plate) = layout.hits_plate {
        // A layer of its own: the rows' words belong to the base layer and a label is
        // drawn after **every** rectangle of its layer, so on the same layer the page's
        // words showed through the plate. Opaque fill and a visible border.
        c.push_layer();
        crate::chrome::paint_popup_panel(c, cfg, &hits_plate);
        for (hit, row) in layout.hits.iter().zip(&layout.hit_rows) {
            let hit_look = crate::look::surface_for(
                crate::look::interaction_of(&crate::chrome::Hit::PageHit(row.index), state, true),
                cfg,
            );
            plate(c, &row.row, &hit_look, cfg);
            // The hit the list is **on** is drawn as the window's
            // selected row: the same `sunken` fill a tree row takes, so "this is the
            // one `Enter` jumps to" is a mark a person can see. The index is the
            // hit's place in the **whole** list: with a window the
            // drawn row's place and the hit's place differ, and the mark has to be
            // the selection's.
            if page.hit_selection == Some(row.index) {
                // The window's **one** selected-row look: the `surface_3`
                // plate and the accent bar, as in a select's list.
                let bar = Band::at(
                    row.row.x,
                    row.row.y + 2.0 * cfg.scale,
                    3.0 * cfg.scale,
                    (row.row.h - 4.0 * cfg.scale).max(0.0),
                );
                crate::chrome::paint_selected_row(c, cfg, &row.row, true, false, Some(&bar));
            }
            let value = page.search_value(hit.category, hit.key, settings);
            let label = m.ellipsize(
                &format!("{} · {}", crate::setting_labels::label_for(hit.key), value),
                row.label.w,
            );
            push_page_label(c, m, &row.label, &label, cfg.text_primary, FaceId::UI);
            let section = crate::settings_page::category_title(hit.category);
            push_page_label(c, m, &row.path, &section, cfg.text_muted, FaceId::UI);
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The scrollbar.
fn paint_page_scrollbar(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    state: &ChromeState<'_>,
) {
    // --- the scrollbar ------------------------------------------------------
    fill(c, &layout.scrollbar, cfg.surface_2);
    for (band, up, hit) in [
        (layout.scroll_up, true, crate::chrome::Hit::PageScrollUp),
        (
            layout.scroll_down,
            false,
            crate::chrome::Hit::PageScrollDown,
        ),
    ] {
        if !band.is_empty() {
            let look =
                crate::look::surface_for(crate::look::interaction_of(&hit, state, true), cfg);
            plate(c, &band, &look, cfg);
            paint_triangle(
                c,
                &band,
                if up {
                    TriangleDir::Up
                } else {
                    TriangleDir::Down
                },
                cfg.text_muted,
            );
        }
    }
    if let Some(thumb) = layout.scroll_thumb {
        // A **stadium**, the same shape the window's own bar draws: a square
        // thumb on a narrow track reads as a misaligned rectangle.
        c.rects.push(
            Rect::solid(thumb.x, thumb.y, thumb.w, thumb.h, cfg.text_muted).rounded(thumb.w * 0.5),
        );
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The foot.
fn paint_page_foot(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    state: &ChromeState<'_>,
) {
    // It is a **one pixel** `divider` rule on top, **twelve** pixels of padding
    // and the buttons right-aligned in the order **OK · Cancel**,
    // with *OK* — the page's primary action — first of the right-aligned group.
    //
    // The rule is the foot's **own top edge**, so the rule and a button's
    // rim are two lines with the foot's padding between them and not one
    // two-pixel band.
    let foot_tokens = crate::look::FormTokens::from(cfg);
    fill(
        c,
        &Band::at(
            layout.foot.x,
            layout.foot.y,
            layout.foot.w,
            foot_tokens.hairline,
        ),
        foot_tokens.divider,
    );
    push_page_label(
        c,
        m,
        &layout.foot_sentence,
        &page.foot_sentence(layout),
        cfg.text_muted,
        FaceId::UI,
    );
    // The buttons are the window's **own** button idiom: the same
    // role table the panel's row uses, so "what does a button look like" has one
    // answer in this window. Every button is **framed at rest**: the `Secondary`
    // carries a `surface_3` fill and a `border` rim, and **OK** — the page's
    // primary action — carries the accent fill.
    let tokens = foot_tokens;
    let pad = tokens.button_pad;
    for (slot, button) in layout
        .foot_buttons
        .iter()
        .zip(crate::settings_page::SETTINGS_BUTTONS)
    {
        let Some(band) = slot else {
            continue;
        };
        let hit = crate::chrome::Hit::SettingsButton(button);
        let look = crate::look::button_look(
            button.role(),
            crate::look::interaction_of(&hit, state, true),
            &tokens,
        );
        // **One** hairline rim — the window's `border_px` is the grid's step
        // and a four-pixel rim around a button reads as a bevel.
        plate_with_radius_and_width(c, band, &look, cfg, cfg.corner_radius, tokens.hairline);
        // The button the `Tab` order is **on** carries the window's focus ring, so a stop a person cannot see is not a stop they can
        // use: `Enter` presses the button, and the ring is what says which one.
        // The ring is drawn **outside** the plate, so the button keeps the shape
        // its role gave it.
        if page.focus == crate::settings_page::PageFocus::Buttons(button) {
            focus_ring_outside(c, band, cfg);
        }
        let text = Band::at(band.x + pad, band.y, (band.w - 2.0 * pad).max(0.0), band.h);
        push_button_label(c, m, &text, &button.label(), look.text, FaceId::UI);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The open select, over the rows.
fn paint_page_popup(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
) {
    // --- the open select, over the rows --------------------------------------
    if let Some(popup) = &layout.popup {
        // A layer of its own: its words are drawn over the rows' words.
        c.push_layer();
        let current = page
            .popup
            .as_ref()
            .map(|open| open.list.selected)
            .unwrap_or_default();
        let hovered = page.popup.as_ref().and_then(|open| open.list.hover);
        crate::chrome::paint_dropdown(c, cfg, m, popup, current, hovered);
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "paints one part of the page from the same inputs as the whole"
)]
/// The open colour sheet, over everything.
fn paint_page_colour_sheet(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &crate::settings_page::PageLayout,
    page: &crate::settings_page::SettingsPage,
    state: &ChromeState<'_>,
) {
    let help_m = m.with_px(crate::settings_page::help_px(m));
    let tokens = crate::look::FormTokens::from(cfg);
    // --- the open colour sheet, over everything --------------------------------
    //
    // The settings-input plan's **T4**: hue band, saturation/value square, hex
    // field, foot — OK · Cancel · Reset. It stands in the bands
    // [`colour_sheet_layout`] measured, the same bands the hit map pushed and the
    // press reads, so one picture, one set of targets. The square's gradient is a
    // grid of solid swatches because a solid rect is what the chrome is:
    // `look.rs`'s own argument — a colour that is the mix of two named ones,
    // drawn in steps, not a shader.
    let (Some(open), Some(sheet)) = (layout.colour.as_ref(), page.colour.as_ref()) else {
        return;
    };
    c.push_layer();
    // The plate: the window's one floating panel (no raised bevel), the same
    // panel the hits and a select's list wear.
    crate::chrome::paint_popup_panel(c, cfg, &open.panel);
    let title_m = m.with_px(crate::settings_page::title_px(m));
    push_page_label(
        c,
        &title_m,
        &open.title,
        &crate::settings_page::colour_sheet_title(sheet.key),
        cfg.text_primary,
        FaceId::UI,
    );
    // The one muted description line — the schema's own sentence for the key,
    // ellipsized into the sheet's width.
    let doc = crate::setting_labels::description_for(sheet.key).unwrap_or("");
    let doc_shown = help_m.ellipsize(doc, open.description.w);
    push_page_label(
        c,
        &help_m,
        &open.description,
        &doc_shown,
        cfg.text_muted,
        FaceId::UI,
    );
    // The **hue band**: sixty steps of the full circle, the whole hue range
    // across the one control. The marker is the sheet's own hue, drawn as the
    // window draws a thumb: a narrow plate with the border the chrome keeps.
    const HUE_STEPS: usize = 60;
    for step in 0..HUE_STEPS {
        let hue = step as f32 * (360.0 / HUE_STEPS as f32);
        let [r, g, b] = emuterra_session::colour::hsv_to_rgb([hue, 1.0, 1.0]);
        let colour = [
            emuterra_session::colour::srgb_to_linear(r as f32 / 255.0),
            emuterra_session::colour::srgb_to_linear(g as f32 / 255.0),
            emuterra_session::colour::srgb_to_linear(b as f32 / 255.0),
            1.0,
        ];
        let x = open.hue.x + open.hue.w * step as f32 / HUE_STEPS as f32;
        let w = (open.hue.x + open.hue.w * (step + 1) as f32 / HUE_STEPS as f32) - x;
        c.rects
            .push(Rect::solid(x, open.hue.y, w, open.hue.h, colour));
    }
    let marker_w = (2.0 * cfg.scale).max(1.0);
    let marker_x = (open.hue.x + open.hue.w * (sheet.hsv[0] / 360.0) - marker_w * 0.5).clamp(
        open.hue.x,
        (open.hue.x + open.hue.w - marker_w).max(open.hue.x),
    );
    c.rects.push(
        Rect::solid(marker_x, open.hue.y, marker_w, open.hue.h, cfg.text_primary)
            .bordered(crate::look::FormTokens::from(cfg).hairline, cfg.border),
    );
    if sheet.focus == crate::settings_page::ColourFocus::Hue {
        focus_ring(c, &open.hue, cfg);
    }
    // The **saturation/value square**: a grid of swatches, saturation across and
    // value down — light at the top, the honest gradient of every colour grid.
    const SQUARE_CELLS: usize = 24;
    let cell_w = open.square.w / SQUARE_CELLS as f32;
    let cell_h = open.square.h / SQUARE_CELLS as f32;
    for gy in 0..SQUARE_CELLS {
        let value = 1.0 - (gy as f32 + 0.5) / SQUARE_CELLS as f32;
        for gx in 0..SQUARE_CELLS {
            let sat = (gx as f32 + 0.5) / SQUARE_CELLS as f32;
            let [r, g, b] = emuterra_session::colour::hsv_to_rgb([sheet.hsv[0], sat, value]);
            let colour = [
                emuterra_session::colour::srgb_to_linear(r as f32 / 255.0),
                emuterra_session::colour::srgb_to_linear(g as f32 / 255.0),
                emuterra_session::colour::srgb_to_linear(b as f32 / 255.0),
                1.0,
            ];
            c.rects.push(Rect::solid(
                open.square.x + gx as f32 * cell_w,
                open.square.y + gy as f32 * cell_h,
                cell_w + 0.5,
                cell_h + 0.5,
                colour,
            ));
        }
    }
    let dot_w = (6.0 * cfg.scale).max(3.0);
    let dot_x = (open.square.x + open.square.w * sheet.hsv[1] - dot_w * 0.5).clamp(
        open.square.x,
        (open.square.x + open.square.w - dot_w).max(open.square.x),
    );
    let dot_y = (open.square.y + open.square.h * (1.0 - sheet.hsv[2]) - dot_w * 0.5).clamp(
        open.square.y,
        (open.square.y + open.square.h - dot_w).max(open.square.y),
    );
    c.rects.push(
        Rect::solid(dot_x, dot_y, dot_w, dot_w, cfg.text_primary)
            .rounded(dot_w * 0.5)
            .bordered(crate::look::FormTokens::from(cfg).hairline, cfg.border),
    );
    if sheet.focus == crate::settings_page::ColourFocus::Square {
        focus_ring(c, &open.square, cfg);
    }
    // The **hex field**: the same sunken well the rows wear, the caret the
    // field's own, and the ring only while it has the keyboard.
    let hex_focused = sheet.focus == crate::settings_page::ColourFocus::Hex;
    let hex_edit = hex_focused.then(|| super::form::FieldEdit {
        caret: sheet.hex.display_caret(),
        selection: sheet.hex.display_selection(),
    });
    paint_page_control(
        c,
        m,
        cfg,
        &crate::settings_page::PageControl::Field(open.hex),
        &sheet.hex.display(),
        hex_edit,
        hex_focused,
    );
    if !hex_focused && sheet.focus == crate::settings_page::ColourFocus::Hex {
        focus_ring(c, &open.hex.well, cfg);
    }
    // The help line under the field: **only** while the typed text does not
    // read — the invalid value stays where it is and says so, and a sentence
    // that appears and vanishes with every keystroke would be a second answer
    // to what the field holds.
    if sheet.invalid {
        push_page_label(
            c,
            &help_m,
            &open.help,
            &emuterra_session::tr!("colour-picker.invalid-hex"),
            cfg.danger,
            FaceId::UI,
        );
    }
    // The foot: the window's own button idiom — OK · Cancel · Reset, the **OK** accent primary
    // first, *Reset* labelled with what it writes. The button the Tab order is on carries the ring
    // outside its plate, the page foot's own rule.
    for (slot, button) in open.foot.iter().zip(crate::settings_page::COLOUR_FOOT) {
        let Some(band) = slot else {
            continue;
        };
        let hit = crate::chrome::Hit::PageColourButton(button);
        let look = crate::look::button_look(
            button.role(),
            crate::look::interaction_of(&hit, state, true),
            &tokens,
        );
        plate_with_radius_and_width(c, band, &look, cfg, cfg.corner_radius, tokens.hairline);
        if sheet.focus == crate::settings_page::ColourFocus::Foot(button) {
            focus_ring_outside(c, band, cfg);
        }
        let pad = tokens.button_pad;
        let text = Band::at(band.x + pad, band.y, (band.w - 2.0 * pad).max(0.0), band.h);
        push_button_label(c, m, &text, &button.label(sheet.key), look.text, FaceId::UI);
    }
}
