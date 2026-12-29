use super::*;

/// The **Help page**, as the painter reads it.
///
/// Borrowed for the reason [`ChromeState::settings_page`] is: the page is
/// rebuilt every frame from the window's own state, and the painter must not
/// show a page the window does not believe in.
#[derive(Debug, Clone, PartialEq)]
pub struct HelpPageView<'a> {
    /// The page's own content.
    pub page: &'a crate::help_page::HelpPageView,
    /// The page's geometry — measured **once** per frame, so the painter and
    /// the click map cannot disagree about where a row is.
    pub layout: &'a HelpPageLayout,
}

/// The **Help page**'s geometry.
///
/// One function, for the painter **and** the click map: a row drawn at one
/// place and clicked at another is a row that does nothing, and no screenshot
/// shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HelpPageLayout {
    /// The page's whole area — the terminal band.
    pub page: Band,
    /// The **search field** — one line at the top of the page.
    pub search: Band,
    /// The search's **well** — the sunken box the query is drawn in.
    ///
    /// Measured **here**, so the painter and the click handler cannot
    /// disagree about where the box is.
    pub search_well: Band,
    /// The **text** inside the well — where the query's first glyph is.
    ///
    /// The caret's `x` is measured against **this** band, and so is the
    /// click that puts the caret there: a caret measured against the well
    /// would sit a gap to the left of the text.
    pub search_text: Band,
    /// The **search icon** inside the well.
    pub search_icon: Band,
    /// The page's **title row** - the title and the close control.
    pub header: Band,
    /// The page's **close control** — the `✕` at the search line's right end.
    ///
    /// The search line **is** the Help page's header, and the cross belongs at
    /// its right end. The search's **well** stops short of it, so the two never
    /// overlap.
    pub close: Band,
    /// The **rows** — the table, under the search.
    pub rows: Band,
    /// The **About link** — the foot's one line.
    pub about: Band,
    /// The **visible** lines — the heading or the row, and the band it is
    /// drawn in.
    ///
    /// The line and its band **together**, so the painter and the hit map
    /// cannot disagree about which line is which: a heading drawn above a
    /// row and a row's band counted one line too low is a page whose last
    /// row is not where the click says it is.
    pub lines: Vec<(crate::help_page::HelpLine, Band)>,
    /// How many lines the rows' band holds — the page's **visible** count.
    pub visible: usize,
    /// How many lines the table has.
    pub total: usize,
    /// The table's column widths.
    pub cols: HelpColumns,
    /// The **clamped** scroll — the first visible line.
    ///
    /// The model's own scroll is clamped here, because the band is the only
    /// place that knows how many lines fit in it: a scroll past the end would
    /// draw nothing and leave the page blank.
    pub scroll: usize,
}

/// Measures the **Help page**.
///
/// The page is drawn in the **band**, over the terminal, and the terminal
/// behind it keeps running — the same rule the Settings page and the Files
/// page follow.
pub fn help_page_layout(
    terminal: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    view: &crate::help_page::HelpPageView,
) -> HelpPageLayout {
    let line = m.line_height();
    // The surface is the whole band; the content stands inside the page margins.
    let page = terminal;
    let terminal = page_inner(page, cfg);
    // A binding row is a **list row**, not a text line: the 14 px pitch of the
    // text sat next to 28 px rows everywhere else.
    let row_pad = (super::table::ROW_H * cfg.scale - line).max(0.0);
    // The **search** is one line, and the **About link** is one line: the
    // page's foot is the link and nothing else.
    //
    // The search line is the page's **header**, and the header carries the
    // page's **close control** — so the search's well stops short of the
    // cross and the two never overlap. The page's **title row** and the
    // **search field** below it.
    let title_m = m.with_px(20.0 * cfg.scale);
    let title_h = title_m.line_height().max(line);
    let header = Band::at(terminal.x, terminal.y, terminal.w, title_h);
    let close = page_close_band(&header, cfg);
    // The **search** is the field component (28 px tall) on its own row.
    let tokens = crate::look::FormTokens::from(cfg);
    let search = Band::at(header.x, header.y + title_h, terminal.w, tokens.button_h);
    // The **well** and the **text** inside it, measured **here**: the painter
    // draws the query in the well and the caret in the text, and the click
    // handler puts the caret where the pointer is — all three against the same
    // two bands, so they cannot drift apart.
    let inset = cfg.units(1.0);
    let search_well = Band::at(
        search.x + inset,
        search.y,
        (search.w - 2.0 * inset).max(0.0),
        search.h,
    );
    // The **search icon** inside the well, and the text after it.
    let icon_edge = cfg.small_icon_px;
    let search_icon = Band::at(
        search_well.x + inset,
        search_well.y + (search_well.h - icon_edge) * 0.5,
        icon_edge,
        icon_edge,
    );
    let search_text = Band::at(
        search_icon.x + icon_edge + inset,
        search_well.y,
        (search_well.w - 2.0 * inset - icon_edge - inset).max(0.0),
        search_well.h,
    );
    // The foot line is as tall as the button it holds.
    let foot_h = tokens.button_h.max(line);
    let about = Band::at(
        terminal.x,
        terminal.y + terminal.h - foot_h,
        terminal.w,
        foot_h,
    );
    let rows_top = search.y + search.h + tokens.button_gap;
    let rows = Band::at(
        terminal.x,
        rows_top,
        terminal.w,
        (about.y - rows_top).max(0.0),
    );
    // The table's **visible** lines: the page's **scroll** says which line
    // is the first one, and the band's height says how many fit.
    //
    // The lines are measured **here**, so the painter and the hit map cannot
    // disagree about which line is which row. And the scroll is clamped to
    // the band: a scroll past the end would draw nothing and leave the page
    // blank, and a page that can be scrolled into emptiness is a page a
    // person has to scroll back out of.
    let cols = help_columns(m, cfg, view, rows.w);
    let height_of = |entry: &crate::help_page::HelpLine| -> f32 {
        match *entry {
            crate::help_page::HelpLine::Row(i) => {
                line * help_row_lines(m, &cols, view.rows.get(i)) as f32 + row_pad
            }
            crate::help_page::HelpLine::AboutFact(i) => {
                let cells = about_cells(m, cfg, &view.about, rows.w);
                let count = view.about.get(i).map_or(1, |fact| {
                    wrap_row_text(m, &fact.label, cells.label_w)
                        .len()
                        .max(wrap_row_text(m, &fact.value, cells.value_w).len())
                });
                line * count.max(1) as f32
            }
            _ => line,
        }
    };
    let total = view.lines.len();
    // The largest scroll that still fills the band to the end: rows are
    // several lines tall when their words wrap, so it is measured from the
    // end in pixels and not in rows.
    let mut max_scroll = total;
    let mut used = 0.0f32;
    while max_scroll > 0 {
        let h = height_of(&view.lines[max_scroll - 1]);
        if used + h > rows.h + 0.01 {
            break;
        }
        used += h;
        max_scroll -= 1;
    }
    let scroll = view.scroll.min(max_scroll.min(total.saturating_sub(1)));
    let mut lines = Vec::new();
    let mut y = rows.y;
    for entry in view.lines.iter().skip(scroll) {
        let h = height_of(entry);
        if !lines.is_empty() && y + h > rows.y + rows.h + 0.01 {
            break;
        }
        lines.push((*entry, Band::at(rows.x, y, rows.w, h)));
        y += h;
    }
    let visible = lines.len().max(1);
    HelpPageLayout {
        page,
        search,
        search_well,
        search_text,
        search_icon,
        header,
        close,
        rows,
        about,
        lines,
        visible,
        total,
        scroll,
        cols,
    }
}

/// Where the two cells of a build fact stand, from the row's left edge.
struct AboutCells {
    label_x: f32,
    label_w: f32,
    value_x: f32,
    value_w: f32,
}

/// One answer for the layout, which counts the lines, and the painter.
fn about_cells(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    facts: &[crate::help::AboutFact],
    width: f32,
) -> AboutCells {
    let inset = cfg.units(1.0);
    let label_x = 2.0 * inset;
    let label_w = facts
        .iter()
        .map(|f| m.width(&f.label))
        .fold(0.0, f32::max)
        .min(width * 0.3);
    let value_x = label_x + label_w + 2.0 * inset;
    AboutCells {
        label_x,
        label_w,
        value_x,
        value_w: (width - inset - value_x).max(0.0),
    }
}

/// The three column widths of the Help table, one answer for the layout and
/// the painter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HelpColumns {
    pub keys: f32,
    pub action: f32,
    pub description: f32,
    pub gap: f32,
    pub inset: f32,
}

pub(crate) fn help_columns(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    view: &crate::help_page::HelpPageView,
    width: f32,
) -> HelpColumns {
    let inset = cfg.units(1.0);
    let gap = cfg.units(3.0);
    let cap = (width * 0.30).max(0.0);
    let keys = view
        .rows
        .iter()
        .map(|r| m.width(&r.keys))
        .fold(m.width("Ctrl+Shift+Space"), f32::max)
        .min(cap);
    let action = view
        .rows
        .iter()
        .map(|r| m.width(&r.action))
        .fold(0.0, f32::max)
        .min(cap);
    let description = (width - 2.0 * inset - keys - action - 2.0 * gap).max(0.0);
    HelpColumns {
        keys,
        action,
        description,
        gap,
        inset,
    }
}

/// How many lines a row needs when its three cells wrap in their columns.
pub(crate) fn help_row_lines(
    m: &Measurer<'_>,
    cols: &HelpColumns,
    row: Option<&crate::help_page::BindingRow>,
) -> usize {
    let Some(row) = row else { return 1 };
    [
        wrap_row_text(m, &row.keys, cols.keys).len(),
        wrap_row_text(m, &row.action, cols.action).len(),
        wrap_row_text(m, &row.description, cols.description).len(),
    ]
    .into_iter()
    .max()
    .unwrap_or(1)
    .max(1)
}

/// The **Help page**'s own words — the search's placeholder and the About
/// link's sentence.
pub fn help_page_search_placeholder() -> String {
    emuterra_session::tr!("help-page.search-placeholder")
}

/// The header while the page shows the build's facts: it names the section,
/// not the search the facts do not have.
pub fn help_page_about_header() -> String {
    emuterra_session::tr!("help-page.about-header")
}

/// The **About link**'s sentence — the page's own way to the build's facts.
pub fn help_page_about_label() -> String {
    emuterra_session::tr!("help-page.about")
}

/// The foot link's sentence while the page shows the build's facts: the way
/// back to the shortcuts.
pub fn help_page_shortcuts_label() -> String {
    emuterra_session::tr!("help-page.shortcuts")
}

/// The **Help page**'s targets.
///
/// They are built from the **same** layout the painter draws, so the row that
/// is drawn and the row that is clicked are the same row.
pub(crate) fn help_page_hits(
    m: &Measurer,
    cfg: &ChromeConfig,
    view: &HelpPageView<'_>,
) -> Vec<Spot> {
    let layout = view.layout;
    let mut hits: Vec<Spot> = Vec::new();
    hits.push(Spot {
        hit: Hit::HelpSearch,
        band: layout.search,
    });
    // The **About link** is a **button**, and the hit is the **painted**
    // plate — the same band the painter draws.
    let label = if view.page.about_open {
        help_page_shortcuts_label()
    } else {
        help_page_about_label()
    };
    let note_w = help_more_rows_note_w(m, cfg, view);
    hits.push(Spot {
        hit: Hit::HelpAbout,
        band: help_about_band(m, cfg, &layout.about, &label, note_w),
    });
    // The rows: the **index into the table**, and not into the shown list, so
    // a row keeps its identity while a search filters the others away — and
    // the **visible** lines only, so a row that is scrolled out of the band
    // is not a target.
    for (entry, band) in layout.lines.iter() {
        if let crate::help_page::HelpLine::Row(index) = *entry {
            hits.push(Spot {
                hit: Hit::HelpRow(index),
                band: *band,
            });
        }
    }
    hits
}

/// Draws the Settings **page** into the terminal band.
///
/// ## It draws the layout; it measures nothing
///
/// Every band is [`crate::settings_page::PageLayout`]'s, and the page's facts are
/// the model's: the category names from `sections::SECTIONS`, the key counts from
/// [`SettingsPage::category_key_counts`], the labels, descriptions, defaults and
/// values from the [`crate::settings_page::PageGroup`]s. Every word is placed at
/// a band the layout measured; the only measurement the painter makes is
/// [`Measurer::ellipsize`]'s, which cuts a word to the band it was given, and it
/// positions nothing by a measurement of its own.
///
/// ## The classic idiom
///
/// The active tab is raised ([`paint_edge`]) with the accent underline that names
/// it — the window's own tab idiom; a field and a combo are sunken `surface_0`
/// plates; a checkbox is a sunken square; a group box is [`paint_edge`]'s etched
/// frame with its legend standing in the hole; the scrollbar is the tree's own
/// track and thumb. The page is a **self-contained page** in the band it was
/// given, so it draws its own surface and never the window's bands.
///
/// `state` is the window's own: the foot's buttons take their look from
/// [`crate::look::surface_for`] over [`crate::look::interaction_of`], exactly as
/// the panel's buttons do, so a hover on OK is the same answer as
/// a hover on any other button in this window. Draws the **Help page**.
///
/// ## The page is drawn **in the band**
///
/// Over the terminal, which **keeps running** behind it — the page is not a
/// floating sheet (the same rule as the Settings page and the Files page).
///
/// ## The **search** is a field, and the **rows** are a list
///
/// The search is the page's answer to "which key was that?", and it is drawn
/// as a **sunken well** with the query in it — the same idiom as the Settings
/// page's search, so the two searches are one look.
///
/// The rows are the table: a **heading** above the first row of each section,
/// and a row's own line with the **keys**, the **action** and the
/// **description** in three columns. A row with **no key yet** is drawn in the
/// muted colour — it is a fact, and it must not look like a key that works.
pub(crate) fn paint_help_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &HelpPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    let page = view.page;
    if layout.page.is_empty() {
        return;
    }
    let px = m.px;
    // The page's **inset** — the gap the rows' own labels keep from the page's
    //
    // The page's own inset is the **spacing grid's** four steps (16 px), and the
    // search field keeps its own inner padding (the field component). edge. The
    // search's own well and text are the **layout's** bands.
    let inset = cfg.units(4.0);

    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    // --- the search --------------------------------------------------------
    //
    // A **sunken well** with the query in it, and the placeholder when the
    // query is empty — the Settings page's own idiom, so the two searches
    // are one look and not two.
    //
    // The well and the text inside it are the **layout's** own bands, so the
    // painter and the click handler cannot disagree about where the query is
    // drawn. The page's **title**, in the strong face.
    let title_m = m.with_px(20.0 * cfg.scale);
    c.labels.push(Label {
        x: layout.header.x + cfg.units(1.0),
        y: text_y(&layout.header, &title_m),
        text: m.ellipsize(
            &emuterra_session::tr!("help-page.tab-title"),
            (layout.header.w - layout.close.w).max(0.0),
        ),
        color: cfg.text_primary,
        face: FaceId::UI_STRONG,
        px: title_m.px,
    });
    let well = &layout.search_well;
    if page.about_open {
        // The About section's header is a **heading**, not a field: a sunken
        // well with a magnifier suggested a search box that does nothing.
        c.labels.push(Label {
            x: layout.search_icon.x,
            y: text_y(well, m),
            text: m.ellipsize(&help_page_about_header(), well.w),
            color: cfg.text_primary,
            face: FaceId::UI_STRONG,
            px,
        });
    } else {
        // The keyboard is **seen** on the search, as it is on a row.
        crate::chrome::modal_draw::paint_field_plate(
            c,
            cfg,
            well,
            page.focus == crate::help_page::HelpRegion::Search,
        );
        // The **search icon** inside the well.
        let icon = layout.search_icon;
        if let Some(image) = icons(
            crate::icons::IconId("search"),
            icon.w.round().max(1.0) as u32,
        ) {
            c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
                icon.x, icon.y, icon.w, icon.h, image,
            ));
        }
    }
    let text = if page.about_open {
        // The header is drawn above, as a heading.
        String::new()
    } else if page.query.is_empty() {
        help_page_search_placeholder()
    } else {
        page.query.display()
    };
    let colour = if page.query.is_empty() {
        cfg.text_muted
    } else {
        cfg.text_primary
    };
    let shown = m.ellipsize(&text, layout.search_text.w);
    super::form::paint_field_text(
        c,
        m,
        cfg,
        &Band {
            y: well.y,
            h: well.h,
            ..layout.search_text
        },
        super::form::FieldText {
            value: &text,
            selection: page
                .query
                .display_selection()
                .filter(|_| !page.about_open && !page.query.is_empty()),
        },
        colour,
        FaceId::UI,
    );
    // The **caret**, while the field has the keyboard — the Settings page's
    // own rule, in the same unit the text is drawn in: the field's
    // `display_caret()` counts **displayed graphemes**, and the bar is
    // [`field_caret_band`]'s — the one home the modal's input row, the
    // quick-connect field and the search bar draw with.
    //
    // It is drawn with an **empty** query too, so a person who clicked the
    // well can see where the first letter will land.
    if page.focus == crate::help_page::HelpRegion::Search && !page.about_open {
        let before: String = shown
            .graphemes(true)
            .take(page.query.display_caret())
            .collect();
        let caret_x = layout.search_text.x + m.width(&before);
        if caret_x <= layout.search_text.x + layout.search_text.w {
            fill(
                c,
                &field_caret_band(layout.search_text, caret_x, m),
                cfg.text_primary,
            );
        }
    }

    // The page's **close control** — the `✕` at the search line's right
    // end. The search line is the page's header, and the search's well
    // stops short of the cross.
    paint_page_close(c, cfg, &layout.close, icons, state);

    // --- the rows ----------------------------------------------------------
    //
    // The lines are the **layout's** own: the painter draws the line the
    // layout measured, so a row cannot be drawn at one place and clicked at
    // another.
    // The two left columns are as wide as their **widest cell** in the table
    // (capped so the description keeps a third of the page), so no key or
    // action is cut to "Ctrl+Tab / Ctrl..." while the page has room.
    let cols = layout.cols;
    let keys_w = cols.keys;
    let action_w = cols.action;
    let col_gap = cols.gap;
    for (entry, band) in layout.lines.iter() {
        match *entry {
            crate::help_page::HelpLine::Section(section) => {
                c.labels.push(Label {
                    x: band.x + inset,
                    y: text_y(band, m),
                    text: emuterra_session::tr!(section),
                    color: cfg.text_primary,
                    // A section label is a heading: the strong face keeps it
                    // from reading as one more row.
                    face: FaceId::UI_STRONG,
                    px,
                });
            }
            crate::help_page::HelpLine::AboutHeading(index) => {
                let Some(fact) = page.about.get(index) else {
                    continue;
                };
                c.labels.push(Label {
                    x: band.x + inset,
                    y: text_y(band, m),
                    text: fact.section.title(),
                    color: cfg.text_primary,
                    face: FaceId::UI_STRONG,
                    px,
                });
            }
            crate::help_page::HelpLine::AboutFact(index) => {
                let Some(fact) = page.about.get(index) else {
                    continue;
                };
                let cells = about_cells(m, cfg, &page.about, band.w);
                let line_h = m.line_height();
                let top = text_y(&Band::at(band.x, band.y, band.w, line_h), m);
                for (x, w, text, color) in [
                    (cells.label_x, cells.label_w, &fact.label, cfg.text_muted),
                    (cells.value_x, cells.value_w, &fact.value, cfg.text_primary),
                ] {
                    for (n, part) in wrap_row_text(m, text, w).into_iter().enumerate() {
                        c.labels.push(Label {
                            x: band.x + x,
                            y: top + n as f32 * line_h,
                            text: part,
                            color,
                            face: FaceId::UI,
                            px,
                        });
                    }
                }
            }
            crate::help_page::HelpLine::Row(row_index) => {
                let Some(row) = page.rows.get(row_index) else {
                    continue;
                };
                let selected = page.selected == Some(row_index);
                // The **selected** row wears the window's `surface_2` plate —
                // the same fill the Settings page's selected row wears — and
                // the focus ring while the **rows** have the keyboard.
                //
                // The plate is filled **before** the text, so the words stay
                // readable on it, and the ring is the window's own: a page
                // that marks its selection in a colour of its own would be a
                // second answer to "what does the window's focus look like".
                if selected {
                    fill(c, band, cfg.surface_2);
                    if page.focus == crate::help_page::HelpRegion::Rows {
                        focus_ring(c, band, cfg);
                    }
                }
                let colour = if selected {
                    cfg.text_primary
                } else if row.planned {
                    cfg.text_muted
                } else {
                    cfg.text_primary
                };
                let line_h = m.line_height();
                let cells = [
                    (band.x + inset, keys_w, &row.keys, colour),
                    (
                        band.x + inset + keys_w + col_gap,
                        action_w,
                        &row.action,
                        colour,
                    ),
                    (
                        band.x + inset + keys_w + col_gap + action_w + col_gap,
                        cols.description,
                        &row.description,
                        cfg.text_muted,
                    ),
                ];
                for (x, w, text, color) in cells {
                    for (n, part) in wrap_row_text(m, text, w).into_iter().enumerate() {
                        if part.is_empty() {
                            continue;
                        }
                        c.labels.push(Label {
                            x,
                            y: text_y(&Band::at(band.x, band.y, band.w, line_h), m)
                                + n as f32 * line_h
                                + (super::table::ROW_H * cfg.scale - line_h).max(0.0) * 0.5,
                            text: part,
                            color,
                            face: FaceId::UI,
                            px,
                        });
                    }
                }
            }
        }
    }

    // --- no hits -----------------------------------------------------------
    //
    // A search that found nothing says so. An **empty** table and a table
    // that found nothing look the same on the screen, and a person who typed
    // a chord and sees nothing would think the page is broken.
    if page.lines.is_empty() && !page.query.value().trim().is_empty() {
        let text = emuterra_session::tr!("help-page.no-hits", "query" => page.query.value());
        c.labels.push(Label {
            x: layout.rows.x + inset,
            y: text_y(&layout.rows, m),
            text,
            color: cfg.text_muted,
            face: FaceId::UI,
            px,
        });
    }

    // --- the rows below ----------------------------------------------------
    //
    // The table is **longer than the band** — fifty rows in four sections —
    // and a table that stops for no visible reason is a table a person reads
    // as complete. The foot says how much is below, so the page is honest
    // about what it is not showing.
    let below = layout
        .total
        .saturating_sub(layout.scroll + layout.lines.len());
    // The note's width is reserved **before** the link is laid out: at 640 px the two sat on
    // the same pixels. The link is shortened with an ellipsis to what is left.
    let mut note_w = 0.0;
    if below > 0 {
        let text = below.to_string();
        let note = emuterra_session::tr_counted!(
            crate::chrome::primitives::MORE_ROWS_KEYS,
            below,
            "count" => &text
        );
        let width = m.width(&note);
        note_w = width + inset;
        c.labels.push(Label {
            x: layout.about.x + layout.about.w - width - inset,
            y: text_y(&layout.about, m),
            text: note,
            color: cfg.text_muted,
            face: FaceId::UI,
            px: m.px,
        });
    }

    // --- the About link ----------------------------------------------------
    //
    // The build's facts have **one** home — the Settings page's About
    // category — and the link is the way there. The page holds **no** copy of
    // them, and a page that showed a second copy would be two homes for one
    // fact.
    //
    // The link is a **button**: a `Secondary` plate with a `divider` rim,
    // drawn by the same painter the window's other secondary buttons use. Its
    // band is the **same** band the hit map asks for, so the hit is the
    // painted plate.
    let about = if page.about_open {
        help_page_shortcuts_label()
    } else {
        help_page_about_label()
    };
    let about_hit = Hit::HelpAbout;
    let about_band = help_about_band(m, cfg, &layout.about, &about, note_w);
    // The **ghost** button with a **back chevron**.
    //
    // A ghost button has no plate at rest — the words and the chevron are the
    // button — and a plate under the pointer ✓.
    let interaction = crate::look::interaction_of(&about_hit, state, true);
    if interaction == crate::look::Interaction::Hover {
        let look = crate::look::surface_for(crate::look::Interaction::Hover, cfg);
        crate::chrome::primitives::plate(c, &about_band, &look, cfg);
    }
    // The **chevron** — the way back, before the words ✓.
    let tokens = crate::look::FormTokens::from(cfg);
    let chevron = tokens.button_h * 0.6;
    let gap = tokens.button_gap;
    let text_x = about_band.x + chevron + gap;
    crate::chrome::primitives::icon_quad(
        c,
        icons,
        crate::icons::IconId("tab_left"),
        about_band.x,
        about_band.y + (about_band.h - chevron) * 0.5,
        chevron,
    );
    c.labels.push(Label {
        x: text_x,
        y: text_y(&about_band, m),
        text: m.ellipsize(&about, (about_band.x + about_band.w - text_x).max(0.0)),
        color: cfg.text_primary,
        face: FaceId::UI,
        px: m.px,
    });
    // And on the link, when `Tab` has reached it.
    if page.focus == crate::help_page::HelpRegion::About {
        focus_ring_outside(c, &about_band, cfg);
    }
}
