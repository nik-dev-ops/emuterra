use super::*;

/// The **Hosts page**, as the painter reads it.
///
/// A **projection** of the window's own model and not a second copy: the
/// lines are the model's, and the selection is the model's.
#[derive(Debug, Clone, PartialEq)]
pub struct HostsPageView {
    /// The page's **title**.
    pub title: String,
    /// The **filter field**.
    pub field: TableField,
    /// The table's **column header**.
    pub header: Vec<String>,
    /// The table's **lines**.
    pub lines: Vec<TableLine>,
    /// The line that is **chosen**.
    pub selected: Option<usize>,
    /// The **row** that is chosen — its number among the visible rows.
    pub selected_row: Option<usize>,
    /// Whether the **rows** have the keyboard.
    pub rows_have_the_keyboard: bool,
    /// The region the **keyboard** is in.
    pub region: crate::hosts_page::HostsRegion,
    /// The page's **foot** buttons.
    pub foot: Vec<TableFootButton>,
    /// The page's geometry.
    pub layout: TablePageLayout,
    /// The page's **empty** state — the sentence that says how to fill it.
    pub empty: Option<crate::chrome::EmptyState>,
}

/// The **Keybindings page**, as the painter reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct KeybindingsPageView {
    /// The page's **title**.
    pub title: String,
    /// The **search field**.
    pub field: TableField,
    /// The table's **column header** (Action, Shortcut, Scope).
    pub header: Vec<String>,
    /// The table's **lines**.
    pub lines: Vec<TableLine>,
    /// The line that is **chosen**.
    pub selected: Option<usize>,
    /// The **row** that is chosen — its number among the visible rows.
    pub selected_row: Option<usize>,
    /// Whether the **rows** have the keyboard.
    pub rows_have_the_keyboard: bool,
    /// The region the **keyboard** is in.
    pub region: crate::keybindings_page::KeybindingsRegion,
    /// The page's **foot** buttons.
    pub foot: Vec<TableFootButton>,
    /// The page's geometry.
    pub layout: TablePageLayout,
}

/// Draws the **Hosts page**.
///
/// The page is drawn **in the band**, over the terminal, and the terminal
/// behind it keeps running — the same rule the other pages follow.
pub(crate) fn paint_hosts_page(
    m: &Measurer<'_>,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &HostsPageView,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    paint_table_page(
        m,
        c,
        cfg,
        &TablePageView {
            title: &view.title,
            field: Some(view.field.clone()),
            header: &view.header,
            lines: &view.lines,
            selected: view.selected,
            rows_have_the_keyboard: view.rows_have_the_keyboard,
            foot: &view.foot,
            layout: &view.layout,
            empty: view.empty.as_ref(),
        },
        state,
        icons,
    );
}

/// Draws the **Keybindings page**.
pub(crate) fn paint_keybindings_page(
    m: &Measurer<'_>,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    view: &KeybindingsPageView,
    state: &ChromeState<'_>,
    icons: crate::icons::IconResolver<'_>,
) {
    paint_table_page(
        m,
        c,
        cfg,
        &TablePageView {
            title: &view.title,
            field: Some(view.field.clone()),
            header: &view.header,
            lines: &view.lines,
            selected: view.selected,
            rows_have_the_keyboard: view.rows_have_the_keyboard,
            foot: &view.foot,
            layout: &view.layout,
            empty: None,
        },
        state,
        icons,
    );
}

/// The **Hosts page**'s targets, built from the same layout the painter
/// draws.
///
/// A row that is drawn and a row that is clicked are the same row.
pub(crate) fn hosts_page_hits(view: &HostsPageView) -> Vec<Spot> {
    let mut hits = vec![Spot {
        hit: Hit::HostsFilter,
        band: view.layout.field_well,
    }];
    // The rows and the doors take the bands of the lines they are drawn in.
    for (index, line) in view.lines.iter().enumerate() {
        let Some(band) = view.layout.lines.get(index) else {
            break;
        };
        let hit = match line {
            TableLine::Button { hit, .. } => *hit,
            TableLine::Row { hit, .. } => *hit,
            _ => continue,
        };
        hits.push(Spot { hit, band: *band });
    }
    // The foot's buttons.
    for (index, band) in view.layout.foot_buttons.iter() {
        hits.push(Spot {
            hit: Hit::HostsFootButton(*index),
            band: *band,
        });
    }
    hits
}

/// The **Keybindings page**'s targets.
pub(crate) fn keybindings_page_hits(view: &KeybindingsPageView) -> Vec<Spot> {
    let mut hits = Vec::new();
    hits.push(Spot {
        hit: Hit::KeybindingsSearch,
        band: view.layout.field_well,
    });
    for (index, line) in view.lines.iter().enumerate() {
        let TableLine::Row { hit, .. } = line else {
            continue;
        };
        let Some(band) = view.layout.lines.get(index) else {
            break;
        };
        hits.push(Spot {
            hit: *hit,
            band: *band,
        });
    }
    for (index, band) in view.layout.foot_buttons.iter() {
        hits.push(Spot {
            hit: Hit::KeybindingsFootButton(*index),
            band: *band,
        });
    }
    hits
}
