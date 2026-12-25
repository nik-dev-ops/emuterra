use super::*;

// ── The form page ───────────────────────────────────────

/// A page that carries a **form**.
///
/// The **ten** purposes that are not questions stop being modals and become
/// pages, and all ten carry the same thing: a **form** — rows of inputs,
/// selects and lists, and a row of buttons.
///
/// ## Why one shape for the ten
///
/// Because a migration is a change of **container**, never of **behaviour**: the panel's own model — its rows, its text, its
/// selection — is the page's content, and the content does not change. One
/// layout and one painter for the ten is what keeps that true: a form drawn by
/// the page and a form drawn by the sheet are the same picture.
///
/// ## What the page is not
///
/// It is not a **list page** (the Diagnostics and the Commands pages' shape):
/// a list page is a head, a table and a foot, and a form is a head and rows —
/// the rows are the panel's own, with their own kinds.
#[derive(Debug, Clone, PartialEq)]
pub struct FormPageLayout {
    /// The page's whole area — the terminal band.
    pub page: Band,
    /// The **head** — the page's own title line.
    pub head: Band,
    /// The **rule** under the head: a **one** pixel hairline in the token's
    /// `divider` colour, so the title stands on a rule and the body below it
    /// does not float.
    pub head_rule: Band,
    /// The page's **close control** — the `✕` at the head's right end.
    pub close: Band,
    /// The **content** — the form's own rows, in a column at most 760 px wide
    /// and left-aligned in the page with a 24 px margin.
    pub content: Band,
    /// The **rows** — the form's own rows, under the head, inside the content.
    pub rows: Band,
    /// The **columns** the rows share: the one label column, the one field
    /// width, and whether the fields stack under their labels.
    ///
    /// The **same** facts the painter draws with and the hit map measures
    /// against, so a field drawn at one x cannot be clicked at another.
    pub columns: crate::form_page::FormColumns,
    /// The **foot** — the band the page's buttons stand in.
    ///
    /// The foot is **not** a row of the form: it is a band at the **bottom** of
    /// the page, with a **one** pixel rule on top, **twelve** pixels of padding
    /// and the buttons **right-aligned** in the order **Secondary… Primary**.
    ///
    /// It is empty when the form has **no** row of buttons.
    pub foot: Band,
    /// The **rule** on the foot's top edge — the `divider` hairline the foot
    /// stands on.
    pub foot_rule: Band,
    /// The rows of the form, **without** the foot's row — the rows the page
    /// scrolls over.
    ///
    /// The foot's own row is **not** in the flow: it is the foot, and the foot
    /// is at the bottom of the page.
    pub row_lines: Vec<usize>,
    /// The first row that is drawn — the window's scroll offset, clamped.
    pub scroll: usize,
    /// How many rows are drawn.
    pub visible: usize,
    /// The **largest** scroll that still shows the last row — the clamp the
    /// window's scroll is held to.
    ///
    /// A page whose rows are taller than the band has to scroll, and the scroll
    /// stops where the last row is still on the screen: a page scrolled past
    /// its own end shows nothing, and a person reads that as a broken window.
    pub max_scroll: usize,
    /// The **scrollbar's** column — the right edge of the body, the width the
    /// Settings page's own bar is.
    ///
    /// It is empty when the page fits and there is nothing to scroll.
    pub scrollbar: Band,
    /// The **thumb** — where the page is, in the column.
    ///
    /// `None` when the page fits.
    pub scroll_thumb: Option<Band>,
    /// How many of the page's rows are **body** — the rows the page scrolls
    /// over.
    ///
    /// The **foot** is not one of them: it stands at the bottom of the page
    /// and never moves, so the scroll, the thumb's size and the clamp all
    /// count the rows **before** it.
    pub body_rows: usize,
    /// How many **lines** fit in the page's content area.
    ///
    /// The area is a whole number of lines, and the padding below it is
    /// **outside** it: the last row's bottom stands **on** the area's
    /// bottom.
    pub fit_lines: usize,
    /// The **content area's** height in pixels — `fit_lines` lines.
    ///
    /// The rows are drawn in it and clipped by it, and the band's own bottom is
    /// one padding below it.
    pub content_h: f32,
    /// How far the content is **pushed down** because it is shorter than the
    /// content area.
    ///
    /// The last page of a page whose rows do not fill the area is
    /// **bottom-aligned**: the last row's bottom stands on the area's bottom
    /// and there is no empty band below it.
    pub bottom_align: f32,
}

/// Whether the form's **last** row is its **foot** — a row of buttons.
///
/// The foot is the page's own: it stands at the **bottom** of the page, on
/// a rule, and not in the flow of the rows.
pub fn form_page_has_foot(rows: &[crate::modal::ModalRow]) -> bool {
    matches!(rows.last(), Some(crate::modal::ModalRow::Buttons { .. }))
}

/// Measures the **form page**.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule the Settings, Files, Help,
/// Diagnostics and Commands pages follow. The **open list** of a select row
/// in a **form page** — where it is drawn and what it holds.
///
/// The list is the window's **one** list ([`crate::chrome::Dropdown`]): the
/// same one the Settings page's choices open, and the same one a **sheet**'s
/// select opens. It is placed **below or above** the control it belongs to
/// and inside the page's own content.
///
/// `None` when the row is not on the screen, or when it is not a select.
pub fn form_select_popup(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    layout: &FormPageLayout,
    rows: &[crate::modal::ModalRow],
    popup: &crate::modal::SelectPopup,
) -> Option<crate::chrome::DropdownLayout> {
    let Some(crate::modal::ModalRow::Select { options, .. }) = rows.get(popup.row) else {
        return None;
    };
    if options.is_empty() {
        return None;
    }
    let band = form_page_row_band(layout, cfg, m, popup.row)?;
    let select = select_layout_in_form(m, cfg, &band, &layout.columns);
    let options: Vec<crate::chrome::DropdownOption> = options
        .iter()
        .map(|option| {
            crate::chrome::DropdownOption::new(option.value.clone(), option.label.clone())
        })
        .collect();
    Some(crate::chrome::dropdown_layout(
        m,
        cfg,
        &select.field,
        &layout.content,
        &options,
        popup.list.scroll,
        row_height(m, cfg),
    ))
}

pub fn form_page_layout(
    terminal: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    rows: &[crate::modal::ModalRow],
    scroll: usize,
) -> FormPageLayout {
    let row_h = row_height(m, cfg);
    let pad = modal_pad(cfg);
    let tokens = crate::look::FormTokens::from(cfg);
    // The **head** is one line: the page's own title, with the close control
    // at its right end.
    let head = Band::at(terminal.x, terminal.y, terminal.w, row_h);
    let close = page_close_band(&head, cfg);
    // The **rule** under the head: a **one** pixel hairline in the token's
    // `divider` colour — the window's `border_px` is the grid's step (four
    // pixels) and a four-pixel rule under a title is a shelf.
    let head_rule = Band::at(terminal.x, terminal.y + row_h, terminal.w, tokens.hairline);
    // The **foot**: a band at the **bottom** of the page, with a **one** pixel
    // rule on top and **twelve** pixels of padding. The buttons stand
    // **right-aligned** in it, the primary action last.
    //
    // The foot's height is the buttons' own height plus the padding on
    // **both** sides — the same arithmetic the panel's own foot uses
    // ([`foot_extra_h`]), so a form page's foot and a panel's foot are the
    // same height. And when the buttons do not fit one line they **wrap** onto
    // a second one, and the foot grows with them: a foot that dropped *Export*
    // and *Save* was a form that could not be saved.
    let has_foot = form_page_has_foot(rows);
    // The foot's own width: the **page's** width — the foot stands on the
    // page, not in the content's column.
    let foot_inner_w = (terminal.w - 2.0 * tokens.foot_pad).max(0.0);
    let foot_button_lines: usize = match rows.last() {
        Some(crate::modal::ModalRow::Buttons { buttons, .. }) => {
            button_lines(m, cfg, buttons, foot_inner_w)
        }
        _ => 0,
    };
    let foot_buttons_h = buttons_height(cfg, foot_button_lines);
    let foot_h = if has_foot {
        foot_buttons_h + 2.0 * tokens.foot_pad
    } else {
        0.0
    };
    let foot = Band::at(
        terminal.x,
        (terminal.y + terminal.h - foot_h).max(terminal.y),
        terminal.w,
        foot_h,
    );
    let foot_rule = Band::at(foot.x, foot.y, foot.w, tokens.hairline);
    // The **content**: at most 760 px wide, **left-aligned** in the page with
    // a 24 px margin — so a form page in a wide window is a column of fields
    // on the left and empty space on the right, and not a narrow field beside
    // a wide empty right side.
    let content = crate::form_page::content_band(&terminal, cfg);
    // The **one** label column and the **one** field width, measured over
    // the form's own rows.
    let columns = crate::form_page::form_columns(
        content.w,
        crate::form_page::form_label_column(rows, m, cfg),
        cfg,
    );
    // The rows are the rest of the band, and the **padding** is paid at the
    // bottom — the same padding the panel's own rows are inset by, so a row
    // in the page and a row in the sheet are inset the same way.
    //
    // The **foot** is not one of them: it is at the bottom of the page.
    let rows_band = Band::at(
        terminal.x,
        terminal.y + row_h + tokens.hairline,
        terminal.w,
        (foot.y - terminal.y - row_h - tokens.hairline - pad).max(0.0),
    );
    // The rows' **own** heights are the panel's own arithmetic, so a row is as
    // tall in the page as it was in the sheet.
    //
    // The **body's** rows are measured against the **content's** width and the
    // **foot's** against the **page's** — the foot is not in the content's
    // column, and a foot measured against the content's width would wrap a
    // line earlier than it does.
    let wrap_width = (content.w).max(0.0);
    // A **help line** wraps to the **control's** width: the sentence that
    // describes the field is drawn under the field and not under the label,
    // so it is measured against the same width it is painted with.
    let help_width = columns.control_room();
    let row_lines: Vec<usize> =
        modal_row_lines_with_foot_in(rows, m, cfg, wrap_width, foot_inner_w, help_width)
            .into_iter()
            .enumerate()
            .map(|(index, lines)| {
                // A **stacked** row is **two** lines tall: the label on the first
                // and the field under it. A row that is one line tall and holds
                // two is a row whose label and field are drawn **over each other**
                // — and the label is unreadable.
                if !columns.stacked {
                    return lines;
                }
                match rows.get(index) {
                    Some(crate::modal::ModalRow::Input { .. })
                    | Some(crate::modal::ModalRow::Secret { .. })
                    | Some(crate::modal::ModalRow::Select { .. }) => lines.max(2),
                    // A **labelled** row puts its **value under its label**, so
                    // the label's own line is added to the value's lines.
                    Some(crate::modal::ModalRow::Labelled { .. }) => lines + 1,
                    _ => lines,
                }
            })
            .collect();
    // The rows that fit: the area's own height, in the row height the panel
    // uses. A row that does not fit whole is **not** drawn — half a list is a
    // list whose items are cut in half.
    //
    // The **content area** is the band's height less the padding: the rows are
    // drawn in it and the padding is the air below them.
    let content_h = (rows_band.h - pad).max(0.0);
    let fit_lines = (content_h / row_h).floor() as usize;
    // The **largest** scroll that still shows the last row: a page whose rows
    // are taller than the band scrolls, and the scroll stops where the last
    // row is still on the screen.
    //
    // The **body's** rows are the ones that scroll: the foot is at the bottom
    // of the page and never moves.
    let body_rows = if has_foot {
        rows.len().saturating_sub(1)
    } else {
        rows.len()
    };
    let total_lines: usize = row_lines.iter().take(body_rows).sum();
    let max_scroll = if total_lines <= fit_lines || body_rows == 0 {
        0
    } else {
        // The **smallest** scroll at which the last row is drawn: every
        // smaller one shows a page that ends before the page's end.
        //
        // The **smallest** and not the largest: the last page is the one that
        // shows the **tail**, and a scroll that stopped earlier would leave
        // the tail's rows off the screen for no reason.
        (0..body_rows)
            .find(|start| {
                let used: usize = row_lines[*start..body_rows].iter().sum();
                used <= fit_lines
            })
            .unwrap_or(body_rows.saturating_sub(1))
    };
    let from = scroll.min(max_scroll);
    let mut used = 0usize;
    let mut visible = 0usize;
    for lines in row_lines.iter().skip(from) {
        if used + lines > fit_lines {
            break;
        }
        used += lines;
        visible += 1;
    }
    // The content is **bottom-aligned** when it is shorter than the content
    // area: the last row's bottom then stands **on** the content area's bottom —
    // which is the band's bottom less the padding — and there is no empty band
    // below it.
    //
    // It is bottom-aligned **only** when it is shorter: a page whose content
    // is taller than the area is scrolled, and a scrolled page's content
    // starts at the top.
    //
    // ## Why a page that **fits** is **top**-aligned
    //
    // Because the bottom-alignment is the answer to a page that **scrolls**: the
    // last page of a scrolled page must not stop with an empty band below it.
    // A page that fits entirely has no such problem, and bottom-aligning it
    // pushed the whole form to the bottom of the window — so a short form
    // (the *Install key*'s three groups) sat under an empty band with a
    // quarter of the screen above it, and the form looked like it had been
    // pushed off the page.
    //
    // So the alignment is the **scroll's** answer and not the form's: a page
    // that scrolls is bottom-aligned at its end, and a page that fits starts
    // at the top, where a form starts.
    let tail_lines: usize = row_lines[from..body_rows].iter().sum();
    let bottom_align = if max_scroll > 0 {
        (content_h - tail_lines as f32 * row_h).max(0.0)
    } else {
        0.0
    };
    // The **scrollbar**: a hairline column on the body's right edge, and the
    // thumb's place in it.
    //
    // The column's width is the **Settings page's own** (`ui.scrollbar_width`)
    // — the same bar, in the same place, in the same style — and the **track**
    // is drawn **one pixel** wide at rest, so a page that scrolls says so
    // without taking a stripe of the form away from it.
    let scrolls = max_scroll > 0 || from > 0;
    let bar_w = cfg.scrollbar_width.max(1.0);
    let (scrollbar, scroll_thumb) = if scrolls {
        let column = Band::at(
            rows_band.x + rows_band.w - bar_w,
            rows_band.y,
            bar_w,
            rows_band.h,
        );
        let thumb = crate::settings_page::page_thumb(
            total_lines.max(1),
            fit_lines.max(1),
            max_scroll,
            from,
            column.h,
            cfg.tree_row_height,
        )
        .map(|(y, h)| Band::at(column.x, column.y + y, column.w, h.min(column.h)));
        (column, thumb)
    } else {
        (
            Band::at(rows_band.x + rows_band.w, rows_band.y, 0.0, 0.0),
            None,
        )
    };
    FormPageLayout {
        page: terminal,
        head,
        head_rule,
        close,
        content,
        rows: rows_band,
        columns,
        foot,
        foot_rule,
        row_lines,
        scroll: from,
        visible,
        max_scroll,
        scrollbar,
        scroll_thumb,
        body_rows,
        fit_lines,
        content_h,
        bottom_align,
    }
}

/// The band of **one row** of the form page.
///
/// The page's own arithmetic, and the panel's own rules: a row that is
/// scrolled off is not drawn and is not a target, and a row that does not fit
/// whole is not drawn at all.
pub fn form_page_row_band(
    layout: &FormPageLayout,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    row: usize,
) -> Option<Band> {
    if row < layout.scroll {
        return None;
    }
    let lines = *layout.row_lines.get(row)?;
    // The lines the rows **between** the page's first row and this one take.
    let used: usize = layout.row_lines[layout.scroll..row].iter().sum();
    let row_h = row_height(m, cfg);
    let h = row_h * lines as f32;
    // The content is **bottom-aligned** when it is shorter than the content
    // area: the last row's bottom stands **on** the area's bottom, and there
    // is no empty band below it.
    let y = layout.rows.y + layout.bottom_align + row_h * used as f32;
    // The row is clipped by the **content area** and not by the band: the
    // band's own bottom is one padding below the area, and the padding is air.
    if y + h > layout.rows.y + layout.content_h + 0.01 {
        return None;
    }
    // The row stands **inside the content**: the content is at most 760 px
    // wide and left-aligned with a 24 px margin, so a row — and every
    // control in it — is drawn in that column and not across the whole
    // window.
    Some(Band::at(layout.content.x, y, layout.content.w, h))
}

/// The **form page**, as the painter reads it.
///
/// A **projection** of the window's own model and not a second copy: the rows
/// are the panel's own rows, and the focus is the panel's own focus.
#[derive(Debug, Clone, PartialEq)]
pub struct FormPageView<'a> {
    /// The page's **title** — the head's own line.
    pub title: &'a str,
    /// The form's rows — the panel's own rows.
    pub rows: &'a [crate::modal::ModalRow],
    /// The focused row's index, or `None` when no row has the keyboard.
    pub focus: Option<usize>,
    /// Where every band of the page is.
    pub layout: &'a FormPageLayout,
    /// The **open list** of a `Select` row, when one is open.
    ///
    /// The list is the window's **one** list ([`crate::chrome::Dropdown`]) and
    /// the panel's own state of it.
    pub select_popup: Option<&'a crate::modal::SelectPopup>,
}

/// Draws the **form page**.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule as the other pages. Public because
/// a test has to read the **painted** page and compare it with the **hit**
/// page: a painter and a hit map that agree with each other and not with the
/// screen are the defect this repository keeps finding.
pub fn paint_form_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FormPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    if layout.page.is_empty() {
        return;
    }
    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    let tokens = crate::look::FormTokens::from(cfg);

    // --- the head ------------------------------------------------------------
    //
    // The page's **own title**, in the title's own face — the same level the
    // panel's title bar uses, so the page says what it is in the same words
    // the sheet did.
    //
    // The title is **1.15 × the chrome's font** (the token's `title_scale`) and
    // a **one** pixel rule stands under it (the token's `hairline` in the
    // `divider` colour) — the same two facts the panel's title bar carries, so
    // a form page and a panel say what they are in the same way.
    let inset = cfg.units(1.0);
    let room = (layout.head.w - inset - layout.close.w).max(0.0);
    let title_m = m.with_px((m.px * tokens.title_scale).max(1.0));
    c.labels.push(Label {
        x: layout.head.x + inset,
        y: text_y(&layout.head, &title_m),
        text: title_m.ellipsize(view.title, room),
        color: tokens.label,
        face: FaceId::UI_STRONG,
        px: title_m.px,
    });

    // The page's **close control** — the `✕` at the head's right end. The
    // head is the page's header, and the cross is the same one the window's
    // tab carries.
    paint_page_close(c, cfg, &layout.close, icons, state);

    // The **rule under the title**: a **one** pixel hairline in the token's
    // `divider` colour, so the title stands on a rule and the body below it
    // does not float.
    fill(c, &layout.head_rule, tokens.divider);

    // --- the rows ------------------------------------------------------------
    //
    // The panel's own rows, drawn by the panel's own row painter: a form in a
    // page and a form in a sheet are the same picture.
    //
    // A **stacked** page (one too narrow for the column **and** the field's
    // minimum width) puts the field **under** its label, so the control is
    // still drawn and still reachable.
    let wrap_width = layout.content.w;
    let cell_columns = choice_column_widths(view.rows, m);
    let label_column = layout.columns.label_col;
    // The **foot** is not one of the rows: it is at the **bottom** of the page,
    // and the rows the page scrolls over are the ones before it.
    let has_foot = form_page_has_foot(view.rows);
    let body_rows = if has_foot {
        view.rows.len().saturating_sub(1)
    } else {
        view.rows.len()
    };
    let mut ordinal = 0usize;
    for (i, row) in view
        .rows
        .iter()
        .take(body_rows)
        .skip(layout.scroll)
        .take(layout.visible)
        .enumerate()
    {
        let Some(band) = form_page_row_band(layout, cfg, m, layout.scroll + i) else {
            break;
        };
        let focused = view.focus == Some(layout.scroll + i);
        // A **group's legend** is drawn with its box, below.
        if !matches!(row, crate::modal::ModalRow::Group(_)) {
            paint_panel_row(
                c,
                cfg,
                m,
                &band,
                row,
                focused,
                state,
                ordinal,
                wrap_width,
                &cell_columns,
                label_column,
                // The foot is drawn in its **own** band, below.
                false,
                // The form page's **own** columns: the one label column, the
                // one field width, and the stacking.
                Some(&layout.columns),
                // The form page's own one field width is in its **columns**.
                None,
                false,
                false,
            );
        }
        if let crate::modal::ModalRow::Buttons { buttons, .. } = row {
            ordinal += buttons.len();
        }
    }
    paint_form_page_groups(m, c, cfg, view);

    // --- the scrollbar --------------------------------------------------------
    //
    // The bar is the **Settings page's own**: the same column on the same edge,
    // the same muted thumb. The **track** is a **one pixel** hairline at rest,
    // so a page that scrolls says so without taking a stripe of the form away
    // from it; the **thumb** is the stadium the Settings page draws, and it is
    // **draggable**.
    if !layout.scrollbar.is_empty() {
        let column = layout.scrollbar;
        // The **track**: one pixel wide, at the column's centre.
        let track = Band::at(
            column.x + (column.w - tokens.hairline) * 0.5,
            column.y,
            tokens.hairline,
            column.h,
        );
        fill(c, &track, tokens.divider);
        if let Some(thumb) = layout.scroll_thumb {
            // The **thumb** — the Settings page's own stadium, in the same
            // muted colour.
            c.rects.push(
                Rect::solid(thumb.x, thumb.y, thumb.w, thumb.h, cfg.text_muted)
                    .rounded(thumb.w * 0.5),
            );
        }
    }

    // --- the foot -------------------------------------------------------------
    //
    // A **one** pixel `divider` rule on top, **twelve** pixels of padding and
    // the buttons **right-aligned** in the order **Secondary… Primary** — the
    // same foot the panel carries and the same one the Settings page carries.
    if has_foot {
        let Some(crate::modal::ModalRow::Buttons { buttons, selected }) = view.rows.last() else {
            return;
        };
        // The rule is the foot's **own top edge**, so the rule and a button's
        // rim are two lines with the foot's padding between them.
        fill(c, &layout.foot_rule, tokens.divider);
        // The foot's **inner** band: the page's width less the foot's padding,
        // and as tall as the buttons need — **two lines** of them when they do
        // not fit one.
        let foot_inner = Band::at(
            layout.foot.x + tokens.foot_pad,
            layout.foot.y + tokens.foot_pad,
            (layout.foot.w - 2.0 * tokens.foot_pad).max(0.0),
            (layout.foot.h - 2.0 * tokens.foot_pad).max(0.0),
        );
        // The buttons are **right-aligned**: the foot's own band carries them from its right edge
        // leftwards, in the **role order** — the **Primary** one first, then the ordinary buttons,
        // then the plain **Danger** ones. A foot that does not fit one line **wraps** onto a second
        // one, and the second line is right-aligned too, so the primary is the first button of the
        // right-aligned group on the first line.
        //
        // The bands carry each button's **own** index, so the label, the role
        // and the hit's number are the caller's button and not the button that
        // happens to stand at that place.
        let bands = modal_button_spots_in(m, cfg, &foot_inner, buttons, true);
        for (index, band) in bands {
            let button = &buttons[index];
            let hit = crate::chrome::Hit::FormButton(ordinal + index);
            // A **disabled** button is drawn in the disabled look and **never**
            // in a hover one.
            let look = crate::look::button_look(
                button.role,
                crate::look::interaction_of(&hit, state, button.enabled),
                &tokens,
            );
            plate_with_radius_and_width(c, &band, &look, cfg, cfg.corner_radius, tokens.hairline);
            if view.focus == Some(body_rows) && index == *selected {
                focus_ring_outside(c, &band, cfg);
            }
            let text = Band::at(
                band.x + tokens.button_pad,
                band.y,
                (band.w - 2.0 * tokens.button_pad).max(0.0),
                band.h,
            );
            push_button_label(c, m, &text, &button.label, look.text, FaceId::UI);
        }
    }
    // The **open list** of a select row — the window's **one** list, the same
    // one the Settings page's choices open. It is drawn **last**, over the page,
    // because it is a thing that is **over** the page.
    //
    // A **layer of its own**, as the Settings page's list is: the renderer draws
    // a layer's rectangles and then its labels, so a list left in the page's
    // layer would have the page's own field values painted over it.
    if let Some(popup) = view.select_popup {
        c.push_layer();
        if let Some(layout) = form_select_popup(m, cfg, layout, view.rows, popup) {
            crate::chrome::paint_dropdown(
                c,
                cfg,
                m,
                &layout,
                popup.list.selected,
                popup.list.hover,
            );
        }
    }
}

/// The **group look** — a group's **title**, a **one pixel** `divider` rule
/// six pixels under it, and the rows.
///
///
/// ## The measurements
///
/// | what | how much |
/// |---|---|
/// | the title's size | `font_px × 1.05` |
/// | the rule under the title | **six** pixels |
/// | the rule's own height | **one** pixel, in the token's `divider` |
/// | the air under the rule | **twelve** pixels |
/// | the air above a group | **eighteen** pixels |
///
/// ## Why the title is **not** bold
///
/// A group title in the strong face is a title pretending to be a heading.
pub struct GroupLook {
    /// The title's own line.
    pub title: Band,
    /// The **one** pixel rule under it.
    pub rule: Band,
}

/// Measures the **group look** inside `band`.
///
/// The band is the **group's own row** — the room the group has before its
/// rows — and the title and the rule are placed from its **bottom** up: the
/// rule, then the twelve pixels of air under it, then the six pixels between
/// the rule and the title.
pub fn group_look(cfg: &ChromeConfig, m: &Measurer, band: &Band) -> GroupLook {
    let tokens = crate::look::FormTokens::from(cfg);
    let title_m = m.with_px(crate::design::tokens(cfg).type_size.section);
    let title_h = title_m.line_height();
    let rule_gap = 6.0 * cfg.scale;
    let air = 12.0 * cfg.scale;
    let rule_y = band.y + band.h - air - tokens.hairline;
    GroupLook {
        title: Band::at(band.x, rule_y - rule_gap - title_h, band.w, title_h),
        rule: Band::at(band.x, rule_y, band.w, tokens.hairline),
    }
}

/// The height of a section header's own band: the title, six pixels, the
/// one pixel rule and twelve pixels of air. The 24 px above it is the
/// gap the previous row leaves (`section_gap`).
pub fn section_header_h(cfg: &ChromeConfig, m: &Measurer) -> f32 {
    let title_m = m.with_px(crate::design::tokens(cfg).type_size.section);
    title_m.line_height()
        + 6.0 * cfg.scale
        + crate::look::FormTokens::from(cfg).hairline
        + 12.0 * cfg.scale
}

/// Draws the **group look**: the title and the rule under it.
///
/// One painter for the **form page**'s groups and the **sheet**'s one group
/// box, so the two cannot answer differently — and the Settings page's own
/// group painter is the model they both follow.
pub fn paint_group_look(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    look: &GroupLook,
    legend: &str,
) {
    let tokens = crate::look::FormTokens::from(cfg);
    let title_m = m.with_px(crate::design::tokens(cfg).type_size.section);
    c.labels.push(Label {
        x: look.title.x,
        y: text_y(&look.title, &title_m),
        text: title_m.ellipsize(legend, look.title.w),
        color: tokens.label,
        face: FaceId::UI_STRONG,
        px: title_m.px,
    });
    fill(c, &look.rule, tokens.divider);
}

/// The **groups** of a form page: one **group look** per
/// [`crate::modal::ModalRow::Group`] — the title and the **one** pixel rule
/// under it.
///
/// ## What is **not** drawn
///
/// The **etched frame**.
pub(crate) fn paint_form_page_groups(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &FormPageView<'_>,
) {
    use crate::modal::ModalRow;
    let layout = view.layout;
    let rows = view.rows;
    let last_drawn = layout.scroll + layout.visible;
    for (g, row) in rows.iter().enumerate() {
        let ModalRow::Group(legend) = row else {
            continue;
        };
        if g < layout.scroll || g >= last_drawn {
            continue;
        }
        let Some(band) = form_page_row_band(layout, cfg, m, g) else {
            continue;
        };
        let look = group_look(cfg, m, &band);
        paint_group_look(c, cfg, m, &look, legend);
    }
}

/// The **form page**'s targets.
///
/// The bands come from the **same** functions the painter draws with, so a
/// button that is drawn in one place and pressed in another cannot happen.
pub(crate) fn form_page_hits(
    view: &FormPageView<'_>,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
) -> Vec<Spot> {
    let layout = view.layout;
    let mut out = Vec::new();
    // The **same** columns the painter lays the form out with: the one label
    // column, the one field width and the stacking. The bands come from the
    // **same** functions the painter draws with, so a control that is drawn
    // in one place and pressed in another cannot happen.
    let columns = &layout.columns;
    let from = layout.scroll;
    // The **foot** is not one of the rows: it is at the **bottom** of the
    // page, and its buttons are measured against the foot's **own** band — the
    // same band the painter draws them in.
    let has_foot = form_page_has_foot(view.rows);
    let body_rows = if has_foot {
        view.rows.len().saturating_sub(1)
    } else {
        view.rows.len()
    };
    // The **buttons** first: a button is **inside** its row's band, and the
    // hit test takes the first band that contains the point.
    let mut ordinal = 0usize;
    for (i, row) in view.rows.iter().enumerate().take(body_rows) {
        let crate::modal::ModalRow::Buttons { buttons, .. } = row else {
            continue;
        };
        if i >= from {
            if let Some(band) = form_page_row_band(layout, cfg, m, i) {
                let base = ordinal;
                for (index, button) in modal_button_spots_in(m, cfg, &band, buttons, false) {
                    if !button.is_empty() {
                        out.push(Spot {
                            hit: Hit::FormButton(base + index),
                            band: button,
                        });
                    }
                }
            }
        }
        ordinal += buttons.len();
    }
    // The **foot's** buttons — right-aligned in the foot's own band, in the
    // **same** order the painter draws them in.
    if has_foot {
        let Some(crate::modal::ModalRow::Buttons { buttons, .. }) = view.rows.last() else {
            return out;
        };
        let tokens = crate::look::FormTokens::from(cfg);
        // The foot's **inner** band — the same band the painter draws the
        // buttons in, so a button that is hit is a button that is painted.
        let foot_inner = Band::at(
            layout.foot.x + tokens.foot_pad,
            layout.foot.y + tokens.foot_pad,
            (layout.foot.w - 2.0 * tokens.foot_pad).max(0.0),
            (layout.foot.h - 2.0 * tokens.foot_pad).max(0.0),
        );
        let base = ordinal;
        for (index, button) in modal_button_spots_in(m, cfg, &foot_inner, buttons, true) {
            if !button.is_empty() {
                out.push(Spot {
                    hit: Hit::FormButton(base + index),
                    band: button,
                });
            }
        }
    }
    // The **select's arrows** — the same layout the painter draws them with.
    for (i, row) in view.rows.iter().enumerate().skip(from) {
        let crate::modal::ModalRow::Select { options, .. } = row else {
            continue;
        };
        if options.is_empty() {
            continue;
        }
        let Some(band) = form_page_row_band(layout, cfg, m, i) else {
            continue;
        };
        // The select's **own** geometry: the one field width of the form, so
        // the select's control is where it is drawn.
        let select = select_layout_in_form(m, cfg, &band, columns);
        // The **whole control** is the target: a click on it opens the shared
        // list, and the list is the only way a value is chosen.
        if select.field.is_empty() {
            continue;
        }
        out.push(Spot {
            hit: Hit::FormSelect { row: i },
            band: select.field,
        });
    }
    // The **list's items** — only the ones that are drawn.
    for (i, row) in view.rows.iter().enumerate().skip(from) {
        let crate::modal::ModalRow::List {
            items,
            scroll,
            visible,
            ..
        } = row
        else {
            continue;
        };
        let Some(band) = form_page_row_band(layout, cfg, m, i) else {
            continue;
        };
        for (index, item_band) in
            modal_list_item_bands(m, &band, items.len(), *scroll, *visible, 0.0)
        {
            out.push(Spot {
                hit: Hit::FormListItem { row: i, index },
                band: item_band,
            });
        }
    }
    // The **scrollbar's thumb**: a target of its own, because the thumb is
    // **draggable**. Its band is the **column** the thumb sits in and not
    // the thumb's own rectangle: the track is a **one pixel** hairline at
    // rest, and a one-pixel target is not a target.
    if let Some(thumb) = layout.scroll_thumb {
        out.push(Spot {
            hit: Hit::FormScrollThumb,
            band: Band::at(layout.scrollbar.x, thumb.y, layout.scrollbar.w, thumb.h),
        });
    }
    // The **focusable rows** — after the row's own controls, for the reason
    // the panel's are: a row band pushed first would swallow every control
    // inside it.
    //
    // The **foot** is not one of them: the foot is at the bottom of the page
    // and its buttons are targets of their own.
    for i in from..body_rows {
        if !view.rows[i].focusable() {
            continue;
        }
        let Some(band) = form_page_row_band(layout, cfg, m, i) else {
            continue;
        };
        out.push(Spot {
            hit: Hit::FormRow(i),
            band,
        });
    }
    out
}

/// Draws one row's control at the bands the layout measured.
///
/// `caret` is the row's **edit's** caret in **displayed graphemes** — the unit
/// [`crate::field::Field::display_caret`] answers in and the same unit the value
/// is drawn in. `None` is a row at rest: no field is being typed into, so no
/// caret is drawn.
#[derive(Clone, Copy)]
pub(crate) struct FieldEdit {
    pub caret: usize,
    pub selection: Option<(usize, usize)>,
}

pub(crate) struct FieldText<'a> {
    pub value: &'a str,
    pub selection: Option<(usize, usize)>,
}

pub(crate) fn paint_page_control(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    control: &crate::settings_page::PageControl,
    value: &str,
    edit: Option<FieldEdit>,
    focused: bool,
) {
    use crate::settings_page::PageControl;
    let tokens = crate::look::FormTokens::from(cfg);
    match control {
        PageControl::CheckBox(checkbox) => {
            // The **one** check-box painter: a 16 px square with a 3 px radius, a
            // `field_fill` well and a `field_border_hover` rim at rest, and the
            // accent fill with a `text_on_accent` tick when it is on.
            paint_check_box(c, cfg, &checkbox.box_band(), checkbox.widget.checked);
            // The word beside the box is the row's own label, drawn by the row.
            // The **focused** box wears the window's ring: only the control the
            // keyboard is on is ringed, and it is the **control** that is ringed.
            if focused {
                focus_ring_outside(c, &checkbox.box_band(), cfg);
            }
        }
        PageControl::Combo(combo) => {
            // The **one** field painter: a sunken well with one 1 px rim and
            // **no bevel**.
            paint_field_plate(c, cfg, &combo.well, focused);
            // The **regular** face: the design system's own field — a select
            // is a field, and its value is a value and not a heading.
            push_page_label(c, m, &combo.label, value, tokens.label, FaceId::UI);
            // The **chevron**: two 1.5 px strokes in the
            // muted `help` colour, centred in the well's right-hand gutter.
            paint_chevron(
                c,
                cfg,
                combo.arrow.x + combo.arrow.w * 0.5,
                combo.arrow.y + combo.arrow.h * 0.5,
                tokens.help,
            );
        }
        PageControl::Field(field) => {
            // The **one** field painter: a sunken well with one 1 px rim and
            // **no bevel**.
            paint_field_plate(c, cfg, &field.well, focused);
            // A list editor (one entry per line) is taller than a line.
            if field.text.h >= 2.0 * m.line_height() {
                paint_list_editor(c, m, cfg, &field.text, value, edit, tokens.label);
                return;
            }
            paint_field_text(
                c,
                m,
                cfg,
                &field.text,
                FieldText {
                    value,
                    selection: edit.and_then(|edit| edit.selection),
                },
                tokens.label,
                // The **regular** face, for the same reason the select's value
                // is.
                FaceId::UI,
            );
            // The caret, while the row is being typed into — and **only** then. Its
            // `x` is measured in the **same unit** the value is drawn in: the edited
            // field's `display_caret()` counts **displayed graphemes**, while the
            // field's `caret()` counts characters, and a painter that mixed the two
            // would put the bar in the middle of a character the moment the value
            // holds a combining mark. The band itself is
            // [`field_caret_band`]'s — the one home the modal's input row, the
            // quick-connect field and the search bar draw with.
            if let Some(caret) = edit.map(|edit| edit.caret) {
                let before: String = value.graphemes(true).take(caret).collect();
                let caret_x = field.text.x + m.width(&before);
                if caret_x <= field.text.x + field.text.w {
                    fill(
                        c,
                        &field_caret_band(field.text, caret_x, m),
                        cfg.text_primary,
                    );
                }
            }
        }
    }
}

/// A list editor's lines: one entry per line, long entries wrapped (never cut),
/// the view scrolled to keep the caret's line while it is typed into, and the
/// caret and the selection drawn on their lines.
fn paint_list_editor(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    value: &str,
    edit: Option<FieldEdit>,
    colour: [f32; 4],
) {
    let line_h = m.line_height();
    let rows = ((band.h + 0.01) / line_h).floor().max(1.0) as usize;
    let mut field = crate::field::Field::with_text(value).multiline(rows);
    if let Some(edit) = edit {
        field.set_caret(edit.caret);
    }
    let width_of = |t: &str| m.width(t);
    let lines = field.wrapped_lines(&width_of, band.w);
    // At rest a list longer than its rows gives its last row to a note that
    // says how many entries lie below.
    let hidden = edit.is_none() && lines.len() > rows;
    let rows = if hidden { rows - 1 } else { rows };
    let first = if edit.is_some() {
        field.first_visible_line(&width_of, band.w)
    } else {
        0
    };
    let chars: Vec<char> = value.chars().collect();
    for (row, &(a, b)) in lines.iter().enumerate().skip(first).take(rows) {
        let line = Band::at(
            band.x,
            band.y + line_h * (row - first) as f32,
            band.w,
            line_h,
        );
        let text: String = chars[a..b].iter().collect();
        if let Some((s, e)) = edit.and_then(|edit| edit.selection) {
            let (s, e) = (s.max(a).min(b), e.max(a).min(b));
            if e > s {
                let before: String = chars[a..s].iter().collect();
                let inside: String = chars[s..e].iter().collect();
                fill(
                    c,
                    &Band::at(line.x + m.width(&before), line.y, m.width(&inside), line_h),
                    cfg.accent,
                );
            }
        }
        push_page_label(c, m, &line, &text, colour, FaceId::UI);
        if edit.is_some() {
            let caret = field.caret();
            let last = lines.iter().rposition(|&(x, y)| x <= caret && caret <= y) == Some(row);
            if last {
                let before: String = chars[a..caret].iter().collect();
                fill(
                    c,
                    &field_caret_band(line, line.x + m.width(&before), m),
                    cfg.text_primary,
                );
            }
        }
    }
    // More lines than rows: the rest is behind the scroll, and the person is
    // told how many there are instead of seeing a silent cut.
    if hidden {
        let note = emuterra_session::tr!("settings-page.list-more", "count" => &(lines.len() - rows).to_string());
        let line = Band::at(band.x, band.y + line_h * rows as f32, band.w, line_h);
        push_page_label(c, m, &line, &note, cfg.text_muted, FaceId::UI);
    }
}

/// Draws a field value with its selected graphemes painted as a visible range.
pub(super) fn paint_field_text(
    c: &mut Chrome,
    m: &Measurer,
    cfg: &ChromeConfig,
    band: &Band,
    field: FieldText<'_>,
    colour: [f32; 4],
    face: FaceId,
) {
    let shown = m.ellipsize(field.value, band.w);
    let Some((start, end)) = field.selection.filter(|_| shown == field.value) else {
        push_page_label(c, m, band, &shown, colour, face);
        return;
    };
    let parts: Vec<&str> = field.value.graphemes(true).collect();
    let start = start.min(parts.len());
    let end = end.min(parts.len()).max(start);
    let before: String = parts[..start].concat();
    let selected: String = parts[start..end].concat();
    let after: String = parts[end..].concat();
    let x = band.x + m.width(&before);
    let width = m.width(&selected);
    let y = text_y(band, m);
    if width > 0.0 {
        c.rects.push(Rect::solid(
            x,
            y,
            width,
            m.line_height().min(band.h),
            crate::look::FormTokens::from(cfg).btn1_fill,
        ));
    }
    let selected_colour = crate::look::FormTokens::from(cfg).btn1_text;
    for (text, at, color) in [
        (before, band.x, colour),
        (selected, x, selected_colour),
        (after, x + width, colour),
    ] {
        if !text.is_empty() {
            c.labels.push(Label {
                x: at,
                y,
                text,
                color,
                face,
                px: m.px,
            });
        }
    }
}
