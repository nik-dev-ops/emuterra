use super::*;

/// A page that is a **list**: a head line, the rows, and a foot of buttons.
///
/// The shape the **Diagnostics** and **Commands** pages share, and the shape
/// the Help page's own layout grew out of: a page is drawn **in the band**,
/// over the terminal, and the terminal behind it keeps running.
///
/// One measurement, for the painter **and** the click map: a row drawn at one
/// place and clicked at another is a row that does nothing, and no screenshot
/// shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ListPageLayout {
    /// The page's whole area — the terminal band.
    pub page: Band,
    /// The page's **title** line (20 px), empty for a page that has none.
    pub title: Band,
    /// The **head** — one line: the title or the summary.
    pub head: Band,
    /// The page's **close control** — the `✕` at the head's right end.
    ///
    /// The head **is** the list page's header, and the cross belongs at its
    /// right end — the way the tab's own cross belongs at the tab's right end.
    pub close: Band,
    /// The **rows** — the list, under the head.
    pub rows: Band,
    /// The **foot** — the page's own buttons.
    pub foot: Band,
    /// The foot's **buttons** — their bands, in the order they are drawn.
    ///
    /// They are in the **layout** and not computed twice: a button drawn at
    /// one place and clicked at another is a button that does nothing, and no
    /// screenshot shows it.
    pub foot_buttons: Vec<Band>,
    /// The **visible** rows' bands.
    pub lines: Vec<Band>,
    /// How many rows the band holds.
    pub visible: usize,
    /// How many rows there are.
    pub total: usize,
    /// The **clamped** scroll — the first visible row.
    pub scroll: usize,
}

/// Measures a list page.
///
/// `head` and `foot` say whether the page has those lines, and the rows get
/// what is left. The scroll is clamped to the band: a scroll past the end
/// would draw nothing and leave the page blank, and a page that can be
/// scrolled into emptiness is a page a person has to scroll back out of.
pub fn list_page_layout(
    terminal: Band,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    head: bool,
    foot_labels: &[String],
    total: usize,
    scroll: usize,
) -> ListPageLayout {
    list_page_layout_titled(terminal, m, cfg, false, head, foot_labels, total, scroll)
}

/// [`list_page_layout`] for a page that carries a **title** (a 20 px heading,
/// like the Hosts and Keybindings pages): the head and the rows stand under it.
#[allow(
    clippy::too_many_arguments,
    reason = "the list page's own facts, plus whether it has a title"
)]
pub fn list_page_layout_titled(
    terminal: Band,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    titled: bool,
    head: bool,
    foot_labels: &[String],
    total: usize,
    scroll: usize,
) -> ListPageLayout {
    let line = m.line_height();
    // The surface is the whole band; the content stands inside the page margins.
    let page = terminal;
    let terminal = page_inner(page, cfg);
    let title_h = if titled {
        m.with_px((20.0 * cfg.scale).max(1.0))
            .line_height()
            .max(line)
    } else {
        0.0
    };
    let title_band = Band::at(terminal.x, terminal.y, terminal.w, title_h);
    let head_band = Band::at(terminal.x, terminal.y + title_h, terminal.w, line);
    // The **foot** is as tall as the **buttons** it carries: a button is a
    // button, and a button in a band shorter than itself is a button with its
    // top cut off.
    let tokens = crate::look::FormTokens::from(cfg);
    let foot_h = if foot_labels.is_empty() {
        line
    } else {
        tokens.button_h
    };
    let foot_band = Band::at(
        terminal.x,
        terminal.y + terminal.h - foot_h,
        terminal.w,
        foot_h,
    );
    let foot = !foot_labels.is_empty();
    let top = if head {
        head_band.y + line
    } else {
        terminal.y + title_h
    };
    let bottom = if foot {
        foot_band.y - page_foot_gap(cfg)
    } else {
        terminal.y + terminal.h
    };
    let rows = Band::at(terminal.x, top, terminal.w, (bottom - top).max(0.0));
    let visible = ((rows.h / line).floor() as usize).max(1);
    let scroll = scroll.min(total.saturating_sub(visible));
    let mut lines = Vec::new();
    let mut y = rows.y;
    for _ in 0..visible.min(total.saturating_sub(scroll)) {
        lines.push(Band::at(rows.x, y, rows.w, line));
        y += line;
    }
    ListPageLayout {
        page,
        title: title_band,
        head: head_band,
        close: page_close_band(if titled { &title_band } else { &head_band }, cfg),
        rows,
        foot: foot_band,
        foot_buttons: list_foot_bands(m, cfg, &foot_band, foot_labels),
        lines,
        visible,
        total,
        scroll,
    }
}

/// The bands of a list page's **foot** buttons.
///
/// **One** function for the painter and the hit map: a button drawn at one
/// place and clicked at another is a button that does nothing.
///
/// The buttons are **buttons**: the token's own height, and at least the
/// token's minimum width — or, when the row is too narrow for that, the
/// label's own width and eight pixels of air on each side.
pub fn list_foot_bands(
    m: &Measurer,
    cfg: &ChromeConfig,
    foot: &Band,
    labels: &[String],
) -> Vec<Band> {
    let tokens = crate::look::FormTokens::from(cfg);
    let inset = cfg.units(1.0);
    let gap = cfg.units(1.0);
    let height = tokens.button_h.min(foot.h);
    let mut x = foot.x + inset;
    let mut bands = Vec::with_capacity(labels.len());
    for label in labels {
        let text_w = m.width(label);
        let narrow = text_w + 2.0 * 8.0 * cfg.scale;
        let wanted = (text_w + 2.0 * tokens.button_pad).max(tokens.button_min_w);
        let width = wanted.min(foot.w).max(narrow.min(foot.w));
        bands.push(Band::at(x, foot.y + (foot.h - height) * 0.5, width, height));
        x += width + gap;
    }
    bands
}

/// One row of a list page: its **columns**.
///
/// A projection and not a copy: the row is built from the model's own row,
/// and the page holds no second version of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ListRow {
    /// The columns, in the order they are drawn.
    pub columns: Vec<String>,
}
impl ListRow {
    /// A row of the given columns.
    pub fn new(columns: Vec<String>) -> Self {
        Self { columns }
    }
}

/// The page's **selection**: which row is chosen, and whether the keyboard is
/// on the rows.
///
/// One value and not two arguments: the pair belongs together — the ring is
/// the choice's ring, and a painter that took them apart could draw a choice
/// with no ring or a ring with no choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ListSelection {
    /// The **chosen** row.
    pub selected: Option<usize>,
    /// Whether the **keyboard** is on the rows — and so whether the choice
    /// wears the focus ring.
    pub focused: bool,
}
impl ListSelection {
    /// The choice, and whether the keyboard is on it.
    pub fn new(selected: Option<usize>, focused: bool) -> Self {
        Self { selected, focused }
    }
}

/// Draws a list page's **rows**: the columns, the selection's plate and the
/// focus ring.
///
/// `widths` holds the width of every column **but the last**, and the last
/// column takes what is left of the band. The widths are the **caller's**,
/// because the two columns mean different things in the two pages: a
/// location and a sentence in one, a command and its status in the other.
///
/// The selection wears the window's own `surface_2` plate and the focus
/// ring — the Settings page's idiom, so a page that marked its selection in
/// a colour of its own would not be a second answer to "what does the
/// window's focus look like".
#[allow(
    clippy::too_many_arguments,
    reason = "the painter reads the list's own facts and the row's leading icons; a                struct would rename arguments the caller already holds as locals"
)]
pub fn paint_list_rows(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &ListPageLayout,
    rows: &[ListRow],
    selection: ListSelection,
    widths: &[f32],
    leading: &[Option<crate::icons::IconId>],
    icons: crate::icons::IconResolver<'_>,
) {
    let inset = cfg.units(1.0);
    // Two units between columns, so a long first cell never touches
    // the second.
    let gap = cfg.units(2.0);
    // The lines on screen show the rows from the scroll on; `index` is the
    // row's own number everywhere: the selection, the icons and the targets.
    for ((index, row), band) in rows
        .iter()
        .enumerate()
        .skip(layout.scroll)
        .zip(layout.lines.iter())
    {
        if selection.selected == Some(index) {
            fill(c, band, cfg.surface_2);
            if selection.focused {
                focus_ring(c, band, cfg);
            }
        }
        let mut x = band.x + inset;
        // The row's **status icon**, when the row has one.
        let icon_edge = cfg.small_icon_px;
        if let Some(Some(icon)) = leading.get(index) {
            if let Some(image) = icons(*icon, icon_edge.round().max(1.0) as u32) {
                c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
                    x,
                    band.y + (band.h - icon_edge) * 0.5,
                    icon_edge,
                    icon_edge,
                    image,
                ));
            }
            x += icon_edge + gap;
        }
        for (column, width) in row.columns.iter().zip(widths.iter()) {
            if !column.is_empty() {
                c.labels.push(Label {
                    x,
                    y: text_y(band, m),
                    text: m.ellipsize(column, *width),
                    color: cfg.text_primary,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
            x += width + gap;
        }
        // The **last** column takes what is left of the band.
        if let Some(last) = row.columns.last() {
            if widths.len() < row.columns.len() {
                let rest = (band.x + band.w - inset - x).max(0.0);
                if !last.is_empty() {
                    c.labels.push(Label {
                        x,
                        y: text_y(band, m),
                        text: m.ellipsize(last, rest),
                        color: cfg.text_primary,
                        face: FaceId::UI,
                        px: m.px,
                    });
                }
            }
        }
    }
}

/// Draws a list page's **foot**: the page's own buttons.
///
/// The buttons take their look from the window's own
/// [`crate::look::interaction_of`], exactly as the panel's buttons did, so a hover on *Open* is the same answer as a hover on any other
/// button in this window.
pub fn paint_list_foot(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &ListPageLayout,
    labels: &[String],
    hits: &[Hit],
    state: &ChromeState<'_>,
) {
    paint_list_foot_with(m, c, cfg, layout, labels, hits, state, false);
}

/// [`paint_list_foot`], with the buttons **disabled** (drawn muted; the click still
/// answers with the reason) when `disabled` is true.
///
/// The buttons are **buttons**: a `Secondary` plate with a `divider` rim, drawn by
/// the same painter the window's other secondary buttons use.
#[allow(
    clippy::too_many_arguments,
    reason = "the foot is one picture drawn from the same arguments as paint_list_foot plus one flag"
)]
pub fn paint_list_foot_with(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    layout: &ListPageLayout,
    labels: &[String],
    hits: &[Hit],
    state: &ChromeState<'_>,
    disabled: bool,
) {
    let bands = &layout.foot_buttons;
    let tokens = crate::look::FormTokens::from(cfg);
    if !labels.is_empty() {
        paint_page_foot_rule(c, cfg, &layout.page, &layout.foot);
    }
    for ((label, hit), band) in labels.iter().zip(hits.iter()).zip(bands.iter()) {
        if disabled {
            // The **disabled** look: the disabled fill, a
            // **one** pixel `divider` rim and the disabled text — and never a
            // hover look.
            let look = crate::look::button_look(
                crate::modal::ButtonRole::Secondary,
                crate::look::Interaction::Disabled,
                &tokens,
            );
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
                label,
                look.text,
                FaceId::UI,
            );
            continue;
        }
        paint_secondary_button(c, cfg, m, band, label, hit, state);
    }
}

/// The **Commands page**, as the painter reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandsPageView<'a> {
    /// The rows — the commands, projected.
    pub rows: &'a [ListRow],
    /// The summary line — how many commands, and in which order.
    pub summary: &'a str,
    /// The **chosen** row.
    pub selected: Option<usize>,
    /// The page's geometry.
    pub layout: &'a ListPageLayout,
    /// The region the keyboard is in.
    pub region: crate::commands_page::CommandsRegion,
    /// The page's **empty** state — the sentence that says how to fill it.
    pub empty: Option<&'a crate::chrome::EmptyState>,
}

/// Draws the **Commands page**.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule as the other pages.
///
/// The **head** is the summary (how many commands, and in which order) and the
/// **rows** are the commands — the text and the detail beside it. The page has
/// **no foot**: its only answer is `Enter` on a row.
pub(crate) fn paint_commands_page(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &CommandsPageView<'_>,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    let layout = view.layout;
    if layout.page.is_empty() {
        return;
    }
    let inset = cfg.units(1.0);

    // The page's own surface, over the terminal band's background.
    fill(c, &layout.page, cfg.surface_1);

    // The **summary** — the head line.
    //
    // The text stops **short of the close control**, so a long summary does
    // not run under the cross.
    if !view.summary.is_empty() {
        let room = (layout.head.w - inset - layout.close.w).max(0.0);
        c.labels.push(Label {
            x: layout.head.x + inset,
            y: text_y(&layout.head, m),
            text: m.ellipsize(view.summary, room),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }

    // The page's **close control** — the `✕` at the head's right end. The
    // head is the page's header, and the cross is the same one the window's
    // tab carries.
    paint_page_close(c, cfg, &layout.close, icons, state);

    // The **rows** — the commands.
    //
    // The first column is the command's **text** and it is as wide as the
    // widest one, so the details all start in the same place; the second
    // column takes what is left.
    let text_w = command_column_width(m, layout, view.rows);
    paint_list_rows(
        m,
        c,
        cfg,
        layout,
        view.rows,
        // The page has **one** region, so the rows have the focus whenever the
        // page is showing.
        ListSelection::new(view.selected, true),
        &[text_w],
        &[],
        icons,
    );

    // The **empty state** — the sentence that says how to fill the list.
    if view.rows.is_empty() {
        if let Some(empty) = view.empty {
            c.labels.push(Label {
                x: layout.rows.x + inset,
                y: text_y(&layout.rows, m),
                text: empty.sentence.clone(),
                color: cfg.text_primary,
                face: FaceId::UI,
                px: m.px,
            });
            if let Some(action) = empty.action.as_ref() {
                c.labels.push(Label {
                    x: layout.rows.x + inset,
                    y: text_y(&layout.rows, m) + m.line_height(),
                    text: action.clone(),
                    color: cfg.text_muted,
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }
    }
}

/// How wide the column of the commands' text is.
fn command_column_width(m: &Measurer, layout: &ListPageLayout, rows: &[ListRow]) -> f32 {
    rows.iter()
        .map(|row| m.width(row.columns.first().map(String::as_str).unwrap_or("")))
        .fold(0.0f32, f32::max)
        .min(layout.rows.w * 0.6)
}

/// The `(x, width)` of a command row's two cells, as [`paint_list_rows`] places
/// them.
pub(crate) fn command_cells(
    m: &Measurer,
    cfg: &ChromeConfig,
    layout: &ListPageLayout,
    rows: &[ListRow],
) -> [(f32, f32); 2] {
    let inset = cfg.units(1.0);
    let first = command_column_width(m, layout, rows);
    let x = layout.rows.x + inset;
    let second = x + first + cfg.units(2.0);
    let rest = (layout.rows.x + layout.rows.w - inset - second).max(0.0);
    [(x, first), (second, rest)]
}

/// The **Commands page**'s targets.
///
/// They are built from the **same** layout the painter draws, so the row that
/// is drawn and the row that is clicked are the same row.
pub(crate) fn commands_page_hits(view: &CommandsPageView<'_>) -> Vec<Spot> {
    let layout = view.layout;
    let mut hits: Vec<Spot> = Vec::new();
    for (index, band) in layout.lines.iter().enumerate() {
        hits.push(Spot {
            hit: Hit::CommandsRow(layout.scroll + index),
            band: *band,
        });
    }
    hits
}
