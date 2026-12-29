use super::*;

/// One **line** of a table page.
///
/// A table page is not only rows: it carries the sentences that sit above the
/// table (a note about the ssh config, the empty state's own sentence), the
/// doors those sentences offer, the **group headings** the table is grouped
/// by, and the rows themselves. One enum holds all of them, so the painter
/// and the hit map read the **same** list — a line that is drawn is a line
/// that can be clicked, and a line that is clicked is a line that is drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum TableLine {
    /// A **sentence** about the table — a note, a warning, the empty state's
    /// own sentence. It is read and not pressed.
    Note(String),
    /// A **door**: the button a note offers (the *Diagnostics* door of a
    /// broken ssh config, the empty state's way out).
    Button {
        /// The button's words.
        label: String,
        /// The button's own target.
        hit: Hit,
    },
    /// A **group heading** — the folder's name and how many hosts it holds.
    Heading(String),
    /// A **row** of the table.
    Row {
        /// The row's cells, in the order the table's columns are drawn.
        cells: Vec<String>,
        /// The row's own target.
        hit: Hit,
    },
}

/// A **button** of a table page's foot.
///
/// The button is the window's own [`crate::modal::ModalButton`] — the one
/// button description the program has, with its **key**, its **words**, its
/// **role** and its place in the foot's left group — so a page's foot and a
/// panel's foot cannot answer differently about what a button is.
#[derive(Debug, Clone, PartialEq)]
pub struct TableFootButton {
    /// The button itself.
    pub button: crate::modal::ModalButton,
    /// The button's own **target** — the page's hit, and not the panel's.
    pub hit: Hit,
}

/// The **filter field** of a table page, as the painter reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct TableField {
    /// What the person has typed.
    pub value: String,
    /// What the field says when it is empty.
    pub placeholder: String,
    /// The caret, in displayed graphemes.
    pub caret: usize,
    /// The selection, in displayed graphemes.
    pub selection: Option<(usize, usize)>,
    /// Whether the field **has the keyboard**.
    pub focused: bool,
}

/// The **table page**'s geometry — measured **once** per frame.
///
/// The painter and the hit map read these bands, so a row that is drawn and a
/// row that is clicked are the same row (the defect this repository keeps
/// finding).
#[derive(Debug, Clone, PartialEq)]
pub struct TablePageLayout {
    /// The page's whole area — the terminal band.
    pub page: Band,
    /// The **title** line — the page's own name, 20 px at the top-left.
    pub title: Band,
    /// The page's own close control — the `✕` at the title's right end.
    pub close: Band,
    /// The **filter field**'s row, when the page has one.
    pub field: Band,
    /// The field's **well** — the sunken box the text is typed into.
    pub field_well: Band,
    /// The **search icon** inside the well.
    pub field_icon: Band,
    /// The **text** inside the well, after the icon.
    pub field_text: Band,
    /// The table's **column header** row, when the table has columns.
    pub header: Band,
    /// The table's **rows**.
    pub rows: Band,
    /// The **line** bands, in the order the lines are drawn.
    pub lines: Vec<Band>,
    /// The **foot** — the page's own answers.
    pub foot: Band,
    /// The foot's **buttons**, in the order they are drawn.
    pub foot_buttons: Vec<(usize, Band)>,
    /// How many lines the band holds.
    pub visible: usize,
    /// How many lines there are.
    pub total: usize,
    /// The first visible line.
    pub scroll: usize,
}

/// What a table page is made of — the **spec** the measurement reads.
#[derive(Debug, Clone, Default)]
pub struct TablePageSpec {
    /// Whether the page has a **filter field** at its top.
    pub has_field: bool,
    /// Whether the table has a **column header** row.
    pub has_header: bool,
    /// The foot's buttons, in the caller's own order.
    pub foot: Vec<crate::modal::ModalButton>,
    /// How many lines the table holds.
    pub total: usize,
    /// The first visible line.
    pub scroll: usize,
}

/// The height of a table page's **row**, in logical pixels.
///
/// The design system gives a list row **28 px** and a page's rows are list
/// rows.
pub const ROW_H: f32 = 28.0;

/// The gap between two columns of a table, in logical pixels.
const COLUMN_GAP: f32 = 12.0;

/// Measures a table page.
///
/// The bands are measured **here** and read by both the painter and the hit
/// map: a row drawn at one place and clicked at another is a row that does
/// nothing.
pub fn table_page_layout(
    terminal: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    spec: &TablePageSpec,
) -> TablePageLayout {
    let tokens = crate::look::FormTokens::from(cfg);
    let inset = cfg.units(1.0);
    let row_h = ROW_H * cfg.scale;
    // The page's surface is the whole band; its content stands inside the
    // page margins.
    let page = terminal;
    let terminal = page_inner(page, cfg);

    // The **title** line: the page's own name at the top-left, 20 px.
    let title_m = m.with_px((20.0 * cfg.scale).max(1.0));
    let title_h = title_m.line_height().max(m.line_height());
    let title = Band::at(terminal.x, terminal.y, terminal.w, title_h);
    let close = page_close_band(&title, cfg);

    // The **field** row: the filter component (a sunken well with a search
    // icon inside), 28 px tall — the field component's own height.
    let field = Band::at(
        terminal.x,
        title.y + title_h,
        terminal.w,
        if spec.has_field { tokens.button_h } else { 0.0 },
    );
    let field_well = Band::at(
        field.x + inset,
        field.y,
        (field.w - 2.0 * inset).max(0.0),
        field.h,
    );
    let icon_edge = cfg.small_icon_px;
    let field_icon = Band::at(
        field_well.x + inset,
        field_well.y + (field_well.h - icon_edge) * 0.5,
        icon_edge,
        icon_edge,
    );
    let field_text = Band::at(
        field_icon.x + icon_edge + inset,
        field_well.y,
        (field_well.w - 2.0 * inset - icon_edge - inset).max(0.0),
        field_well.h,
    );

    // The **header** row: the columns' names, 28 px, and the rule under them.
    let header = Band::at(
        terminal.x,
        field.y
            + field.h
            + if spec.has_field {
                tokens.button_gap
            } else {
                0.0
            },
        terminal.w,
        if spec.has_header { row_h } else { 0.0 },
    );

    // The **foot**: the page's own answers, 28 px tall, on the page's width.
    let foot_h = if spec.foot.is_empty() {
        0.0
    } else {
        tokens.button_h
    };
    let foot = Band::at(
        terminal.x,
        (terminal.y + terminal.h - foot_h).max(terminal.y),
        terminal.w,
        foot_h,
    );

    // The **rows**: what is left between the header and the foot.
    let rows_top = header.y + header.h;
    let rows_bottom = if spec.foot.is_empty() {
        foot.y
    } else {
        foot.y - page_foot_gap(cfg)
    };
    let rows = Band::at(
        terminal.x,
        rows_top,
        terminal.w,
        (rows_bottom - rows_top).max(0.0),
    );
    let visible = (rows.h / row_h).floor() as usize;
    let scroll = spec.scroll.min(spec.total.saturating_sub(visible));
    let mut lines = Vec::new();
    let mut y = rows.y;
    for _ in 0..visible.min(spec.total.saturating_sub(scroll)) {
        lines.push(Band::at(rows.x, y, rows.w, row_h));
        y += row_h;
    }

    // The foot's buttons: the **same** layout the window's own panels use, so
    // the Windows footer rule (the whole-window commands at the left edge, the
    // page's own answers at the right, the primary first of that group) is the window's rule
    // and not a second one.
    let foot_buttons = modal_button_spots_in(m, cfg, &foot, &spec.foot, true);

    TablePageLayout {
        page,
        title,
        close,
        field,
        field_well,
        field_icon,
        field_text,
        header,
        rows,
        lines,
        foot,
        foot_buttons,
        visible,
        total: spec.total,
        scroll,
    }
}

/// The **table page**, as the painter reads it.
///
/// A **projection** of the window's own model and not a second copy: the lines
/// are the model's, and the selection is the model's.
#[derive(Debug, Clone, PartialEq)]
pub struct TablePageView<'a> {
    /// The page's **title**.
    pub title: &'a str,
    /// The **filter field**, when the page has one.
    pub field: Option<TableField>,
    /// The table's **column header** cells, in the order the columns are drawn.
    pub header: &'a [String],
    /// The table's **lines**.
    pub lines: &'a [TableLine],
    /// The line that is **chosen**, by its index in `lines`.
    pub selected: Option<usize>,
    /// Whether the **rows** have the keyboard — the chosen row wears the
    /// focus ring while they do, and the field wears the caret.
    pub rows_have_the_keyboard: bool,
    /// The page's **foot** buttons.
    pub foot: &'a [TableFootButton],
    /// The page's geometry.
    pub layout: &'a TablePageLayout,
    /// The page's **empty** state — the sentence that says how to fill it.
    pub empty: Option<&'a crate::chrome::EmptyState>,
}

/// Draws a table page.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule the other pages follow.
pub fn paint_table_page(
    m: &Measurer<'_>,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &TablePageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    if layout.page.is_empty() {
        return;
    }
    let tokens = crate::look::FormTokens::from(cfg);
    let inset = cfg.units(1.0);

    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    // The **title**: the page's own name, 20 px, at the top-left.
    let title_m = m.with_px((20.0 * cfg.scale).max(1.0));
    let room = (layout.title.w - inset - layout.close.w).max(0.0);
    c.labels.push(Label {
        x: layout.title.x + inset,
        y: text_y(&layout.title, &title_m),
        text: title_m.ellipsize(view.title, room),
        color: cfg.text_primary,
        face: FaceId::UI_STRONG,
        px: title_m.px,
    });

    // The page's own close control — the `✕` at the title's right end.
    paint_page_close(c, cfg, &layout.close, icons, state);

    // The **filter field**: the field component — a sunken well with a search
    // icon inside and the text after it.
    if let Some(field) = view.field.as_ref() {
        if layout.field.h > 0.0 {
            crate::chrome::modal_draw::paint_field_plate(c, cfg, &layout.field_well, field.focused);
            if let Some(image) = icons(
                crate::icons::IconId("search"),
                layout.field_icon.w.round().max(1.0) as u32,
            ) {
                c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
                    layout.field_icon.x,
                    layout.field_icon.y,
                    layout.field_icon.w,
                    layout.field_icon.h,
                    image,
                ));
            }
            let empty = field.value.is_empty();
            let text = if empty {
                field.placeholder.as_str()
            } else {
                field.value.as_str()
            };
            let colour = if empty {
                cfg.text_muted
            } else {
                cfg.text_primary
            };
            let shown = m.ellipsize(text, layout.field_text.w);
            super::form::paint_field_text(
                c,
                m,
                cfg,
                &Band {
                    y: layout.field_well.y,
                    h: layout.field_well.h,
                    ..layout.field_text
                },
                super::form::FieldText {
                    value: text,
                    selection: field.selection.filter(|_| !empty),
                },
                colour,
                FaceId::UI,
            );
            // The **caret**, while the field has the keyboard: the field owns
            // the caret, and a field that shows none does not look like the
            // one the keyboard is in.
            if field.focused {
                let before: String = shown.graphemes(true).take(field.caret).collect();
                let caret_x = layout.field_text.x + m.width(&before);
                if caret_x <= layout.field_text.x + layout.field_text.w {
                    fill(
                        c,
                        &field_caret_band(layout.field_text, caret_x, m),
                        cfg.text_primary,
                    );
                }
            }
        }
    }

    // The **column header**: the columns' names, 12 px semibold muted, and a
    // rule under them.
    let widths = table_column_widths(view, m, layout.rows.w);
    if layout.header.h > 0.0 && !view.header.is_empty() {
        let head_m = m.with_px((12.0 * cfg.scale).max(1.0));
        let mut x = layout.header.x + inset;
        for (index, cell) in view.header.iter().enumerate() {
            let w = widths.get(index).copied().unwrap_or(0.0);
            if !cell.is_empty() {
                c.labels.push(Label {
                    x,
                    y: text_y(&layout.header, &head_m),
                    text: head_m.ellipsize(cell, w),
                    color: cfg.text_muted,
                    face: FaceId::UI_STRONG,
                    px: head_m.px,
                });
            }
            x += w + COLUMN_GAP * cfg.scale;
        }
        fill(
            c,
            &Band::at(
                layout.header.x,
                layout.header.y + layout.header.h - tokens.hairline,
                layout.header.w,
                tokens.hairline,
            ),
            tokens.divider,
        );
    }

    // The **lines**: the notes, the doors, the group headings and the rows.
    for (index, line) in view.lines.iter().enumerate() {
        let Some(band) = layout.lines.get(index) else {
            break;
        };
        let selected = view.selected == Some(index);
        match line {
            TableLine::Note(text) => {
                c.labels.push(Label {
                    x: band.x + inset,
                    y: text_y(band, m),
                    text: m.ellipsize(text, band.w - 2.0 * inset),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
            TableLine::Button { label, hit } => {
                let interaction = crate::look::interaction_of(hit, state, true);
                let look = crate::look::button_look(
                    crate::modal::ButtonRole::Secondary,
                    interaction,
                    &tokens,
                );
                plate_with_radius_and_width(
                    c,
                    band,
                    &look,
                    cfg,
                    cfg.corner_radius,
                    tokens.hairline,
                );
                push_button_label(
                    c,
                    m,
                    &Band::at(
                        band.x + tokens.button_pad,
                        band.y,
                        (band.w - 2.0 * tokens.button_pad).max(0.0),
                        band.h,
                    ),
                    label,
                    look.text,
                    FaceId::UI,
                );
            }
            TableLine::Heading(text) => {
                c.labels.push(Label {
                    x: band.x + inset,
                    y: text_y(band, m),
                    text: m.ellipsize(text, band.w - 2.0 * inset),
                    color: cfg.text_primary,
                    face: FaceId::UI_STRONG,
                    px: m.px,
                });
            }
            TableLine::Row { cells, .. } => {
                if selected {
                    fill(c, band, cfg.surface_2);
                    // The **ring** is on the row while the **rows** have the
                    // keyboard: the focus is one thing, and it is drawn where
                    // it is.
                    if view.rows_have_the_keyboard {
                        focus_ring(c, band, cfg);
                    }
                }
                let mut x = band.x + inset;
                for (column, cell) in cells.iter().enumerate() {
                    let w = widths.get(column).copied().unwrap_or(0.0);
                    if !cell.is_empty() {
                        let shown = if column + 1 == cells.len() {
                            // The **last** column keeps its own room and is cut
                            // from the **middle**: a path shortened at its end
                            // says nothing about the file it came from.
                            m.ellipsize_middle(cell, w)
                        } else {
                            m.ellipsize(cell, w)
                        };
                        c.labels.push(Label {
                            x,
                            y: text_y(band, m),
                            text: shown,
                            color: cfg.text_primary,
                            face: FaceId::UI,
                            px: m.px,
                        });
                    }
                    x += w + COLUMN_GAP * cfg.scale;
                }
            }
        }
    }

    // The **empty state**: the sentence that says how to fill the table. It
    // stands where the rows would be, so an empty table says why it is empty
    // instead of showing nothing.
    let has_rows = view
        .lines
        .iter()
        .any(|line| matches!(line, TableLine::Row { .. }));
    if !has_rows {
        if let Some(empty) = view.empty {
            c.labels.push(Label {
                x: layout.rows.x + inset,
                y: text_y(&layout.rows, m),
                text: m.ellipsize(&empty.sentence, layout.rows.w - 2.0 * inset),
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
            if let Some(action) = empty.action.as_ref() {
                c.labels.push(Label {
                    x: layout.rows.x + inset,
                    y: text_y(&layout.rows, m) + m.line_height(),
                    text: m.ellipsize(action, layout.rows.w - 2.0 * inset),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }
    }

    // The **foot**: the rule above it, then the page's own answers.
    if !view.foot.is_empty() {
        paint_page_foot_rule(c, cfg, &layout.page, &layout.foot);
    }
    for (index, band) in layout.foot_buttons.iter() {
        let Some(button) = view.foot.get(*index) else {
            continue;
        };
        let interaction = crate::look::interaction_of(&button.hit, state, button.button.enabled);
        let look = crate::look::button_look(button.button.role, interaction, &tokens);
        plate_with_radius_and_width(c, band, &look, cfg, cfg.corner_radius, tokens.hairline);
        push_button_label(
            c,
            m,
            &Band::at(
                band.x + tokens.button_pad,
                band.y,
                (band.w - 2.0 * tokens.button_pad).max(0.0),
                band.h,
            ),
            &button.button.label,
            look.text,
            FaceId::UI,
        );
    }
}

/// How much wider the **semibold** header face runs than the regular face the
/// measurer holds. The measurer measures one face (the regular one), and the
/// header is painted in `FaceId::UI_STRONG`; without the allowance a header
/// as long as its column's widest cell ("Imported" over "imported") was cut
/// to an ellipsis while the table had room to spare.
const HEADER_FACE_ALLOWANCE: f32 = 1.1;

/// The room a **header** cell needs: its width in the regular face, with the
/// semibold face's allowance.
fn header_width(m: &Measurer<'_>, cell: &str) -> f32 {
    m.width(cell) * HEADER_FACE_ALLOWANCE
}

/// The table's **column widths** — the room every column gets.
///
/// The columns are sized **from their content** and the **last** column keeps
/// its own width: the file a host came from is the fact a person cannot
/// guess, and a path squeezed to nothing says nothing.
pub fn table_column_widths(view: &TablePageView<'_>, m: &Measurer<'_>, room: f32) -> Vec<f32> {
    let mut widths: Vec<f32> = Vec::new();
    for line in view.lines.iter() {
        let TableLine::Row { cells, .. } = line else {
            continue;
        };
        for (index, cell) in cells.iter().enumerate() {
            if widths.len() <= index {
                widths.push(0.0);
            }
            widths[index] = widths[index].max(m.width(cell));
        }
    }
    for (index, cell) in view.header.iter().enumerate() {
        if widths.len() <= index {
            widths.push(0.0);
        }
        widths[index] = widths[index].max(header_width(m, cell));
    }
    if widths.is_empty() {
        return widths;
    }
    let gap = COLUMN_GAP;
    let lead = widths.len() - 1;
    let gaps = gap * lead as f32;
    let mut last = widths[lead].min(((room - gaps) * 0.6).max(0.0));
    let mut budget = (room - gaps - last).max(0.0);
    let lead_sum: f32 = widths[..lead].iter().sum();
    if lead_sum > budget {
        let floor = ((room - gaps) * 0.25).max(0.0);
        if lead_sum + gaps + floor <= room {
            last = (room - gaps - lead_sum).max(floor);
            budget = (room - gaps - last).max(0.0);
        }
    }
    let scale = if lead_sum > budget && lead_sum > 0.0 {
        budget / lead_sum
    } else {
        1.0
    };
    for width in widths.iter_mut().take(lead) {
        *width *= scale;
    }
    widths[lead] = last.max((room - gaps - widths[..lead].iter().sum::<f32>()).max(0.0));
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_gets_the_room_of_its_heavier_face() {
        // A header painted in the semibold face needs more room than the same
        // word measured in the regular face; the column takes the larger.
        let bytes = include_bytes!("../../../../../assets/fonts/mono-test.ttf");
        let font = fontdue::Font::from_bytes(bytes.as_slice(), fontdue::FontSettings::default())
            .expect("the font loads");
        let m = Measurer::new(&font, 13.0);
        let regular = m.width("Imported");
        assert!(header_width(&m, "Imported") >= regular * 1.1 - f32::EPSILON);
        assert!(header_width(&m, "Imported") > m.width("imported"));
    }
}
