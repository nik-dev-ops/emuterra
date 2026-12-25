use super::*;

/// One of the four tabs in the strip at the window's left edge.
///
/// ## Why an enum and not a label
///
/// A `&'static str` would be shorter, and it would put the two tables the strip needs —
/// the icon (`sessions`, `tools`, `macros`, `sftp`) and the reason the tab is empty — in
/// whatever order the author felt like writing them. An enum has one arm per tab, so a tab
/// added without an icon and a tab added without an empty state are two **compile**
/// errors in the same `match` rather than a tab that draws nothing and says nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideTab {
    /// The session tree — the only one of the four with content in.
    Sessions,
    /// Port forwarding, tunnels.
    Tools,
    /// The macro recorder.
    Macros,
    /// The dual-pane SFTP browser.
    Sftp,
}

/// Every side tab, top to bottom, and the array's length is the strip's own.
pub const SIDE_TABS: [SideTab; 4] = [
    SideTab::Sessions,
    SideTab::Tools,
    SideTab::Macros,
    SideTab::Sftp,
];
impl SideTab {
    /// The tab's place in [`SIDE_TAB_KEYS`].
    ///
    /// The **index** and not the key: the keys live in one table, and the
    /// table is what the gate reads — a key written in a `match` would be a
    /// key the gate cannot see.
    pub(super) fn index(self) -> usize {
        match self {
            SideTab::Sessions => 0,
            SideTab::Tools => 1,
            SideTab::Macros => 2,
            SideTab::Sftp => 3,
        }
    }

    /// The **catalogue's key** of the tab's name — the tab's **identity**.
    pub fn key(self) -> &'static str {
        SIDE_TAB_KEYS[self.index()]
    }

    /// The tab's name, as a person reads it.
    ///
    /// The **catalogue's** word, and not an English one written here: a name a person
    /// reads in Serbian has to come from the catalogue.
    pub fn label(self) -> String {
        emuterra_session::tr!(self.key())
    }

    /// The icon the strip draws for this tab (`assets/icons/MANIFEST.toml`).
    pub fn icon(self) -> crate::icons::IconId {
        crate::icons::icon_for_key(match self {
            SideTab::Sessions => "side-tab.sessions",
            SideTab::Tools => "side-tab.tools",
            SideTab::Macros => "side-tab.macros",
            SideTab::Sftp => "side-tab.sftp",
        })
        .expect("every side tab has an icon in the command table")
    }
}

/// The **catalogue's key** of each side tab's name — the tabs' **identity**.
///
/// The four keys, in [`SIDE_TABS`]'s order. A **table** and not four literals
/// in a `match`: the table is one home for the four names, and the gate reads
/// it — a key written in a `match` arm would be a key nothing checks.
pub const SIDE_TAB_KEYS: [&str; 4] = ["tab-sessions", "tab-tools", "tab-macros", "tab-sftp"];

/// Where one row of the **tunnels panel** is drawn.
///
/// ## One function, for the painter **and** the click map
///
/// The same argument [`crate::chrome::layout`]'s own doc makes, and the same
/// one the tree's rows and the SFTP pane's rows keep: a row drawn at one `y`
/// and clicked at another is a row that cannot be pressed, and no screenshot
/// shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TunnelRowLayout {
    /// The row's text — the tunnel's own line.
    pub text: Band,
    /// The row's sparkline strip. **Empty** when the sidebar is too narrow to
    /// hold one, and a sparkline with no room draws nothing.
    pub sparkline: Band,
    /// The row's action — *Start* or *Stop*.
    pub action: Band,
    /// What the action does.
    pub action_kind: TunnelAction,
}

/// The width the sidebar's **rows** may use, clear of the resize grip.
///
/// ## Why the grip is in this number
///
/// The sidebar's right edge carries the **splitter's hit zone** — a strip
/// `ui.splitter_hit_px` wide, **centred** on the edge, so half of it is
/// inside the sidebar. A row's own control that reached into that half would
/// be a control a person could not press: the pointer that aimed at it would
/// be on the grip, and the grip answers with a drag.
///
/// So the rows end **before** the grip's inner half, and the scrollbar's own
/// width is subtracted too — the scrollbar is drawn at the same edge.
///
/// ## Why the grip's width is **scaled** and the scrollbar's is not
///
/// Because that is how the schema reads them: `ui.splitter_hit_px` is
/// multiplied by `ui.ui_scale` and `ui.scrollbar_width` is not (see
/// [`ChromeConfig::build`]). The number here is therefore read from the
/// **config** and not recomputed — a copy of the conversion would be a
/// second answer to "how wide is the grip".
pub(super) fn sidebar_rows_width(sidebar: Band, cfg: &ChromeConfig) -> f32 {
    let grip = cfg.splitter_hit_px * 0.5;
    (sidebar.w - cfg.scrollbar_width - grip).max(0.0)
}

/// Lays the **tunnels panel** out, row by row, inside the sidebar.
///
/// `rows` are the panel's rows **in the order they are drawn** — the model's
/// own display order — and not the manager's list: the panel's order is the
/// person's.
///
/// ## The row's three parts
///
/// The **text** takes what is left, the **sparkline** takes a strip of its own
/// next to it, and the **action** — *Start* or *Stop* — sits at the right edge
/// where a button belongs. The sparkline is **dropped** when the sidebar is too
/// narrow to hold the text as well: a text that is a character wide is not a
/// text, and the traffic is the row's second story, not its first.
///
/// ## The action is a **button**, and the button is the word
///
/// The *Start*/*Stop* label is a **button**: the row's own way to start or stop
/// the tunnel, with the same action the row menu's *Start*/*Stop* has. The band
/// it is drawn in is the **word's own rect** plus a pad on each side, and the
/// word is drawn **centred** in it — a word drawn at the left of a wider band
/// is a word with an empty plate beside it, and a person aiming at the
/// *right-hand* label of a row aims at the plate's far edge, which is the
/// resize grip.
///
/// Every distance is a whole number of `ui.spacing_unit`, the same rule the
/// tree's own indents keep.
pub fn tunnel_panel_layout(
    sidebar: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    rows: &[&emuterra_tunnels::TunnelView],
) -> Vec<TunnelRowLayout> {
    let row_h = cfg.tree_row_height;
    let pad = cfg.spacing_unit.max(1.0);
    let rows_w = sidebar_rows_width(sidebar, cfg);
    let tokens = crate::look::FormTokens::from(cfg);
    // The **action** is a **button**: the token's own height — and never more
    // than the row it stands in, because a button taller than its row would
    // take the next row's clicks.
    let action_h = tokens.button_h.min(row_h);
    rows.iter()
        .enumerate()
        .map(|(index, view)| {
            let kind = TunnelAction::for_state(view.state);
            let label = kind.label();
            let text_w = m.width(label);
            let narrow = text_w + 2.0 * 8.0 * cfg.scale;
            let wanted = (text_w + 2.0 * tokens.button_pad).max(tokens.button_min_w);
            let action_w = wanted.min(rows_w).max(narrow.min(rows_w));
            let action_x = sidebar.x + rows_w - action_w;
            // The room the text and the sparkline share.
            let room = (action_x - sidebar.x - 2.0 * pad).max(0.0);
            let spark_w = 6.0 * pad;
            let text_min = 4.0 * pad;
            let (spark_w, text_w) = if room - spark_w - pad >= text_min {
                (spark_w, room - spark_w - pad)
            } else {
                (0.0, room)
            };
            let y = sidebar.y + row_h * index as f32;
            TunnelRowLayout {
                text: Band::at(sidebar.x + pad, y, text_w.max(0.0), row_h),
                sparkline: Band::at(
                    sidebar.x + pad + text_w + pad,
                    y + (row_h - action_h) * 0.5,
                    spark_w.max(0.0),
                    action_h,
                ),
                action: Band::at(action_x, y + (row_h - action_h) * 0.5, action_w, action_h),
                action_kind: kind,
            }
        })
        .collect()
}

/// Where the **macros panel** is drawn.
///
/// ## One function, for the painter **and** the click map
///
/// The same argument [`crate::chrome::layout`]'s own doc makes, and the same
/// one the tree's rows, the SFTP pane's rows and the tunnels panel's rows
/// keep: a row drawn at one `y` and clicked at another is a row that cannot be
/// pressed, and no screenshot shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct MacroPanelLayout {
    /// The four **action** buttons, in the order they are drawn.
    pub actions: Vec<(MacroAction, Band)>,
    /// The **rows** — one per macro, in the order they are drawn.
    pub rows: Vec<Band>,
}

/// Lays the **macros panel** out, inside the sidebar.
///
/// ## The two parts
///
/// The **action row** is at the top: *Record*, *Stop*, *Play* and *Delete*,
/// four buttons of a quarter of the sidebar's width each. The **rows** are
/// below it, one per macro, and the selected one is drawn as selected.
///
/// ## Why the actions are **above** the rows and not beside them
///
/// Because the sidebar is narrow and the **name** is what a person looks for:
/// a button beside every name would leave the name a few characters wide, and
/// a name a few characters wide is a name nobody can tell from another.
pub fn macro_panel_layout(
    sidebar: Band,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    view: &MacroPaneView,
) -> MacroPanelLayout {
    let row_h = cfg.tree_row_height;
    let pad = cfg.spacing_unit.max(1.0);
    let rows_w = (sidebar.w - cfg.scrollbar_width).max(0.0);
    let tokens = crate::look::FormTokens::from(cfg);
    // The **action row** is a row of **buttons**: four plates of the token's
    // own height, each as wide as its own label and at least `button_min_w` —
    // and, when the sidebar cannot hold four of those, as wide as the label
    // and eight pixels of air on each side.
    let count = MacroAction::ALL.len() as f32;
    let gap = pad;
    let labels: Vec<f32> = MacroAction::ALL
        .iter()
        .map(|action| m.width(&action.label()))
        .collect();
    // The width each button **wants**: its label plus the token's padding,
    // and never less than the token's minimum.
    let wanted: Vec<f32> = labels
        .iter()
        .map(|w| (w + 2.0 * tokens.button_pad).max(tokens.button_min_w))
        .collect();
    // The width the row **has**: what the four want, and — when that is more
    // than the sidebar has — what the labels need and nothing more.
    let room = rows_w - gap * (count - 1.0);
    let wanted_total: f32 = wanted.iter().sum();
    let (widths, gap) = if wanted_total <= room {
        (wanted, gap)
    } else {
        // Too narrow for the minimums: the labels keep their own width and the
        // gap takes what is left, and the buttons are as narrow as their words.
        let share = (room / count).max(0.0);
        let widths: Vec<f32> = labels
            .iter()
            .map(|w| (w + 2.0 * 8.0 * cfg.scale).min(share))
            .collect();
        let used: f32 = widths.iter().sum();
        let gap = if used < room {
            (room - used) / (count - 1.0)
        } else {
            0.0
        };
        (widths, gap)
    };
    let action_h = tokens.button_h;
    let mut x = sidebar.x;
    let actions = MacroAction::ALL
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let w = widths.get(index).copied().unwrap_or(0.0);
            let band = Band::at(x, sidebar.y + pad, w, action_h);
            x += w + gap;
            (*action, band)
        })
        .collect();
    // The rows start **under** the action row — and the action row is a row of
    // **buttons**, so it is as tall as the token's own button and the rows
    // start below it. A button that overlapped the row below it would take that
    // row's clicks.
    let top = sidebar.y + pad + action_h + pad;
    let rows = view
        .rows
        .iter()
        .enumerate()
        .map(|(index, _)| {
            // The rows above `scroll` are scrolled out: a band above the
            // rows' top is empty and so neither drawn nor a target.
            match index.checked_sub(view.scroll) {
                Some(slot) => Band::at(sidebar.x, top + row_h * slot as f32, rows_w, row_h),
                None => Band::at(sidebar.x, top, 0.0, 0.0),
            }
        })
        .collect();
    MacroPanelLayout { actions, rows }
}

/// The two **regions** of a side panel — the list and the buttons.
///
/// ## Why the arrows move inside a region and `Tab` moves between them
///
/// The same rule the **pages** keep: a list is walked with `Up`/`Down`, a row
/// of buttons with `Left`/`Right`, and `Tab` moves from one region to the
/// next. A panel that gave `Tab` a row of its own would need a `Tab` per row,
/// and a list of forty tunnels would need forty presses to cross.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelRegion {
    /// The panel's **rows** — the tunnels or the macros.
    #[default]
    Rows,
    /// The panel's **buttons** — the panel's own actions.
    Buttons,
}

/// Where the **keyboard** is inside a side panel.
///
/// It is the panel's own answer to "where is the keyboard", and the painter
/// draws it as the **focus ring** — the same ring the tree's row and the tab
/// strip use, from the same function, so `ui.focus_ring` and
/// `ui.focus_ring_px` move both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PanelKeyboard {
    /// The **region** the keyboard is in.
    pub region: PanelRegion,
    /// The **row** the keyboard is on, in the panel's own order.
    pub row: usize,
    /// The **button** the keyboard is on, in the panel's own order.
    pub button: usize,
}
impl PanelKeyboard {
    /// Whether the keyboard is on the row `index`.
    pub fn on_row(&self, index: usize) -> bool {
        self.region == PanelRegion::Rows && self.row == index
    }

    /// Whether the keyboard is on the button `index`.
    pub fn on_button(&self, index: usize) -> bool {
        self.region == PanelRegion::Buttons && self.button == index
    }
}

/// What the **macros panel** shows.
///
/// The **view** and not the model, for the reason [`SftpPaneView`] is one: the
/// painter and the hit map must read the **same** rows, and a painter that
/// walked a model of its own could disagree with the click handler.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroPaneView {
    /// The macros, in the order they are shown — the store's own order, which
    /// is alphabetical.
    pub rows: Vec<String>,
    /// The **selected** macro, as an index into `rows`.
    pub selected: Option<usize>,
    /// Whether a **recording** is running.
    ///
    /// The panel says so, because a person who cannot tell a recording from a
    /// window that is doing nothing types their password into a macro.
    pub recording: bool,
    /// The first macro row shown (the sidebar's wheel).
    pub scroll: usize,
    /// Where the **keyboard** is in the panel, when the panel has it.
    ///
    /// `None` while the panel does not have the keyboard: the ring says where
    /// the keys go, and a ring on a panel nobody can type at is a lie.
    pub keyboard: Option<PanelKeyboard>,
}

/// The strip of side tabs at `x = 0`.
///
/// ## The shape of it
///
/// A `surface_1` strip the full content height, four square slots, one icon each at
/// `ui.side_tab_icon_px`, and the **open** tab marked by a 2 px `accent` bar on its left edge.
///
/// ## Why the open tab's fill is `surface_2` and not `accent`
///
/// Filling the slot with a saturated colour on top of a 2 px bar would be the same colour twice,
/// and `ci/check-saturated-blocks.py` exists because a block of one saturated colour is what
/// makes a window look like a rendering fault.
pub(super) fn paint_side_tabs(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    if l.side_tabs.is_empty() {
        return;
    }
    fill(c, &l.side_tabs, cfg.surface_1);
    let edge = cfg.side_tab_icon_px.min(l.side_tabs.w);
    for spot in &map.side_tabs {
        let Hit::SideTab(t) = spot.hit else {
            continue;
        };
        let open = t == state.side_tab;
        if state
            .focused_side_tab
            .is_some_and(|i| SIDE_TABS.get(i) == Some(&t))
        {
            focus_ring(c, &spot.band, cfg);
        }
        let look =
            crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
        let slot = spot.band;
        // The open tab is **filled** in `surface_2`, which is the same plate a hovered
        // control gets from `surface_for`; the hover plate is that same `look`, so the
        // two states come out of the one table rather than out of two `if`s.
        if open {
            c.rects.push(
                Rect::solid(slot.x, slot.y, slot.w, slot.h, cfg.surface_2)
                    .rounded(cfg.corner_radius),
            );
        }
        plate(c, &slot, &look, cfg);
        let icon_x = slot.x + (slot.w - edge) * 0.5;
        let icon_y = slot.y + (slot.h - edge) * 0.5;
        // The icon is centred in its **square slot**, so it does not move when the strip
        // is wider than `ui.side_tab_icon_px` — a person who widened the strip to 40 px
        // wants a wider target, not a bigger picture.
        debug_assert!(edge <= slot.w && edge <= slot.h);
        if !icon_quad(c, icons, t.icon(), icon_x, icon_y, edge) {
            // No icon: the tab's **name** instead, so the strip is still four labelled
            // things. A strip of four blank squares is chrome nobody can read.
            let text = t.label();
            c.labels.push(Label {
                x: slot.x + 2.0,
                y: text_y(&slot, m),
                text: m.ellipsize(&text, slot.w - 4.0),
                color: if open {
                    cfg.text_primary
                } else {
                    cfg.text_muted
                },
                face: FaceId::UI,
                px: m.px,
            });
        }
        if open {
            let bar = emuterra_session::design::DEFAULT_WIDTH_PX.min(slot.w);
            fill(c, &Band::at(slot.x, slot.y, bar, slot.h), cfg.accent);
        }
    }
    // The strip's own right edge, so the sidebar's column has a visible boundary at the
    // same place `paint_sidebar` draws the tree's.
    //
    // One hairline in the token's `divider` colour, not the grid's four-pixel
    // border.
    if cfg.border_px > 0.0 {
        let tokens = crate::look::FormTokens::from(cfg);
        let w = tokens.hairline.min(l.side_tabs.w);
        fill(
            c,
            &Band::at(
                l.side_tabs.x + l.side_tabs.w - w,
                l.side_tabs.y,
                w,
                l.side_tabs.h,
            ),
            tokens.divider,
        );
    }
}

/// How far inside a **plate** its own word starts.
///
/// `plate` draws `cfg.border_px` **inside** the band it is given, and that is the
/// grid's step — **four pixels** at the shipped settings. A label placed at the
/// band's own `x` therefore begins **under** the rim, and the label would touch the glow:
/// the button's own border cuts
/// through the first strokes of its own caption. The rim, plus half a spacing unit
/// of air, is what a caption needs — and **one function**, so the empty panel's
/// two actions cannot disagree about how their words sit.
pub fn plate_text_inset(cfg: &ChromeConfig) -> f32 {
    cfg.border_px + cfg.units(0.5)
}

/// Whether the sidebar's **filter box** is on the screen.
///
/// The field stays at the top of the **Sessions** tree. Other tabs show their
/// own panels and have nothing for this field to filter.
pub fn sidebar_filter_shown(state: &ChromeState<'_>) -> bool {
    state.side_tab == SideTab::Sessions
}

/// The sidebar's **tree area** — below the search box.
///
/// The layout gives the tree its own band after the header, so neither rows
/// nor an empty state can be drawn beneath the field.
///
/// While a transfer line is shown it takes the sidebar's foot, and the tree
/// ends above it.
pub fn sidebar_tree_area(
    l: &Layout,
    cfg: &ChromeConfig,
    _filter_shown: bool,
    transfer_line: bool,
) -> Band {
    if !transfer_line {
        return l.sidebar;
    }
    let foot = sidebar_transfer_band(l, cfg);
    Band::at(
        l.sidebar.x,
        l.sidebar.y,
        l.sidebar.w,
        (foot.y - l.sidebar.y).max(0.0),
    )
}

/// The sidebar's **transfer line**: the foot of the sidebar, a text row and
/// a thin bar under it, drawn over the tree's last rows while anything is
/// queued.
pub fn sidebar_transfer_band(l: &Layout, cfg: &ChromeConfig) -> Band {
    let h = (cfg.tree_row_height * 1.5).min(l.sidebar.h);
    Band::at(l.sidebar.x, l.sidebar.y + l.sidebar.h - h, l.sidebar.w, h)
}

/// The sidebar's **search box** — in the header band.
///
/// It was the band's first row, above a quick-connect field; the one box now
/// takes the header band and the tree starts right under it.
pub fn sidebar_filter_row(l: &Layout, cfg: &ChromeConfig) -> Band {
    // The search box sits in the header band, inset by the field margin and
    // centred, the height of one tree row (never taller than the band).
    let band = l.quick_connect;
    let pad = super::QUICK_PAD.min(band.w * 0.5);
    let h = cfg.tree_row_height.min(band.h);
    Band::at(
        band.x + pad,
        band.y + (band.h - h) * 0.5,
        (band.w - pad * 2.0).max(0.0),
        h,
    )
}

/// The **text** inside the filter's row — where the filter's first glyph is.
///
/// The margin is the tree's own, so the filter's text lines up with the
/// labels under it.
pub fn sidebar_filter_text(row: &Band, cfg: &ChromeConfig) -> Band {
    let inset = cfg.units(1.0);
    let icon = cfg.small_icon_px.min(row.h);
    let left = inset + icon + cfg.units(0.5);
    Band::at(row.x + left, row.y, (row.w - left - inset).max(0.0), row.h)
}

fn sidebar_filter_icon(row: &Band, cfg: &ChromeConfig) -> Band {
    let edge = cfg.small_icon_px.min((row.h - cfg.units(1.0)).max(0.0));
    Band::at(
        row.x + cfg.units(0.5),
        row.y + (row.h - edge) * 0.5,
        edge,
        edge,
    )
}

/// The filter box's **window**: the run of the person's own text that is on the
/// screen.
///
/// One function for the painter and the click, in the field's own room and air,
/// because a caret drawn in one window and edited in another is the same
/// disagreement the modal's fields had. The box used to draw the text's **head**
/// and take the caret's characters out of *that* string — a count of the value's
/// characters applied to an ellipsized copy of it, which is two units and two
/// answers at once.
pub fn sidebar_filter_window(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    text: &Band,
    value: &str,
    caret: usize,
) -> crate::path_field::Window {
    crate::path_field::Window::of(value, caret, text.w, cfg.units(0.5), m)
}

/// Draws the sidebar's **filter box**.
///
/// ## The row is the **sunken band**
///
/// The filter's row is drawn in `sunken` with the text in `text_primary` and
/// a caret block after it, the same
/// well the modal's input row and the quick-connect field use.
///
/// ## The caret is the **field's** caret
///
/// Drawn from the field's own caret and not after the last shown character,
/// so a person who clicks in the middle of their own filter sees the bar
/// agree with them.
fn paint_sidebar_filter(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    filter: &SidebarFilter<'_>,
    row: &Band,
    icons: crate::icons::IconResolver<'_>,
) {
    c.rects.push(
        Rect::solid(row.x, row.y, row.w, row.h, cfg.sunken)
            .rounded(cfg.corner_radius)
            .bordered(
                cfg.units(0.25),
                if filter.focused {
                    cfg.accent
                } else {
                    cfg.border
                },
            ),
    );
    let icon = sidebar_filter_icon(row, cfg);
    icon_quad(
        c,
        icons,
        crate::icons::IconId("search"),
        icon.x,
        icon.y,
        icon.w,
    );
    let text = sidebar_filter_text(row, cfg);
    let window = sidebar_filter_window(m, cfg, &text, filter.text, filter.caret);
    let empty_hint = filter.text.is_empty() && !filter.focused;
    c.labels.push(Label {
        x: text.x,
        y: text_y(&text, m),
        text: if empty_hint {
            emuterra_session::tr!("sidebar.search-sessions")
        } else {
            window.drawn.clone()
        },
        color: if empty_hint {
            cfg.text_muted
        } else {
            cfg.text_primary
        },
        face: FaceId::UI,
        px: m.px,
    });
    if empty_hint {
        return;
    }
    if !filter.focused {
        return;
    }
    // The bar after the window's own characters that stand before the caret — in
    // the field's unit, the **characters**, and measured from where those
    // characters begin on the screen (after the ellipsis, when the box is cut).
    let before: String = window
        .text
        .chars()
        .take(filter.caret.saturating_sub(window.start))
        .collect();
    let caret_x = window.text_x(text.x, &|t| m.width(t)) + m.width(&before);
    if caret_x <= text.x + text.w {
        fill(c, &field_caret_band(text, caret_x, m), cfg.text_primary);
    }
}

fn paint_sidebar_filter_placeholder(
    m: &Measurer,
    c: &mut Chrome,
    cfg: &ChromeConfig,
    row: &Band,
    icons: crate::icons::IconResolver<'_>,
) {
    c.rects.push(
        Rect::solid(row.x, row.y, row.w, row.h, cfg.sunken)
            .rounded(cfg.corner_radius)
            .bordered(cfg.units(0.25), cfg.border),
    );
    let icon = sidebar_filter_icon(row, cfg);
    icon_quad(
        c,
        icons,
        crate::icons::IconId("search"),
        icon.x,
        icon.y,
        icon.w,
    );
    let text = sidebar_filter_text(row, cfg);
    c.labels.push(Label {
        x: text.x,
        y: text_y(&text, m),
        text: emuterra_session::tr!("sidebar.search-sessions"),
        color: cfg.text_muted,
        face: FaceId::UI,
        px: m.px,
    });
}

pub(super) fn paint_sidebar(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    fill(c, &l.sidebar, cfg.surface_1);

    // The sidebar's right edge, in the `border` role — and in `accent` while the pointer is
    // on it or is dragging it.
    //
    // `border` arrived with the refactor, was given two WCAG pairs, and
    // `every_role_the_config_carries_is_drawn_somewhere` caught it being **never read** —
    // a colour that four assertions were checking and nothing was painting.
    //
    // It is the right place for it: the pair table audits `border` against `surface-1` and
    // `surface-2` at **3:1**, not at the hairline floor, with the reason written on the
    // row — a panel's edge is how you find the panel. And it is drawn on the **right**
    // edge, the one against the terminal, because that is the edge a person tracks with
    // their eye when they are reading the tree and the content is what they are switching
    // between.
    //
    // ## It is the splitter's line, and it is `accent` while it is held
    //
    // `pressed` is what makes a drag accent: the press starts on the splitter and the
    // release clears it, so the whole gesture reads as `Hit::Splitter` in
    // `ChromeState::pressed` with no new state to keep — which is why the app does not have
    // a `dragging` flag on the painter's state.
    if cfg.border_px > 0.0 && !l.sidebar.is_empty() {
        let dragging = state.pressed.as_ref() == Some(&Hit::Splitter);
        let on_it = dragging || state.hovered.as_ref() == Some(&Hit::Splitter);
        // One pixel (the token hairline), not the grid's four: the splitter's
        // HIT zone stays wide, its line does not.
        let tokens = crate::look::FormTokens::from(cfg);
        let w = tokens.hairline.min(l.splitter.w.max(tokens.hairline));
        fill(
            c,
            &Band::at(
                l.sidebar.x + l.sidebar.w - w * 0.5,
                l.splitter.y,
                w,
                l.splitter.h,
            ),
            if on_it { cfg.accent } else { tokens.divider },
        );
    }

    // The collapsed sidebar's **handle**: a tab with a chevron on the left edge
    // of the terminal column (Files redesign, part 8).
    let handle = super::layout::sidebar_handle(l, cfg);
    if !handle.is_empty() {
        let hovered = state.hovered.as_ref() == Some(&Hit::Splitter);
        c.rects.push(
            Rect::solid(
                handle.x,
                handle.y,
                handle.w,
                handle.h,
                if hovered {
                    cfg.surface_3
                } else {
                    cfg.surface_2
                },
            )
            .rounded(cfg.corner_radius)
            .bordered(1.0, cfg.border),
        );
        let chevron = "›";
        c.labels.push(Label {
            x: handle.x + (handle.w - m.width(chevron)) * 0.5,
            y: handle.y + (handle.h - m.line_height()) * 0.5,
            text: chevron.to_string(),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }
    if l.sidebar.is_empty() {
        return;
    }
    let px = m.px;
    let row_h = cfg.tree_row_height;
    // The **filter box**: the band's first row while the filter is open,
    // with the person's own text and the caret in it. It is drawn **before**
    // the tree's rows and the empty state, because both of them live in the
    // **tree area** — the band below it.
    let filter_shown = sidebar_filter_shown(state);
    let tree_area = sidebar_tree_area(l, cfg, filter_shown, state.transfer_line.is_some());
    // Drawn last, see below.
    if filter_shown {
        let row = sidebar_filter_row(l, cfg);
        if let Some(filter) = state.sidebar_filter.as_ref() {
            paint_sidebar_filter(m, c, cfg, filter, &row, icons);
        } else {
            paint_sidebar_filter_placeholder(m, c, cfg, &row, icons);
        }
    }
    // The label column, which is narrower than the row because the scrollbar lives
    // at the right: a label drawn under the scrollbar disappears, and a label that
    // disappears is a session that cannot be found.
    let rows_w = (l.sidebar.w - cfg.scrollbar_width).max(0.0);

    // The **SFTP pane**. The pane is drawn **instead of** the tree and **instead
    // of** the empty state: the tab has content now, and a pane that was drawn under
    // the tree would be two lists in one sidebar.
    if state.side_tab == SideTab::Sftp {
        if let Some(view) = state.sftp {
            paint_sftp_pane(m, c, l, cfg, view, state, map, icons);
            return;
        }
    }

    // The **tunnels panel**. The panel is drawn **instead of** the tree and
    // **instead of** the empty state: the tab has content now, and a panel that
    // was drawn under the tree would be two lists in one sidebar.
    if state.side_tab == SideTab::Tools {
        if let Some(panel) = state.tunnels {
            if !panel.is_empty() {
                paint_tunnel_panel(m, c, cfg, state, map);
                return;
            }
        }
    }

    // The **macros panel**. The panel is drawn **instead of** the tree and
    // **instead of** the empty state: the tab has content now, and a panel that
    // was drawn under the tree would be two lists in one sidebar.
    if state.side_tab == SideTab::Macros {
        if let Some(view) = state.macros {
            if !view.rows.is_empty() || view.recording {
                paint_macro_panel(m, c, cfg, state, map);
                return;
            }
        }
    }

    // A side tab with no content says so, centred, in `text_muted`.
    //
    // **Before** the rows, and it returns: a tree drawn under a sentence saying there is
    // no tree is a window showing two contradictory things.
    //
    // The **Sessions** tab is empty when the tree is, and its sentence names what the
    // panel is for while the action below it is the thing that fills it — the import
    // checklist.
    //
    // The **Tools** tab is empty when the panel has no tunnels, and its action is *Add a
    // tunnel…* — a target of its own, because the sidebar's own action opens the import
    // checklist.
    let tunnel_rows = state.tunnels.map_or(0, TunnelPanel::len);
    // A running recording keeps the panel (with its *Stop*) even with no macro yet.
    let macro_rows = state.macros.map_or(0, |view| {
        if view.recording {
            view.rows.len().max(1)
        } else {
            view.rows.len()
        }
    });
    if let Some(empty) = sidebar_empty_state_for(state, tunnel_rows, macro_rows) {
        // The **Tools** panel's empty state is compact: top-aligned with a
        // full-width *Add a tunnel…* button. The other
        // tabs keep the centred state.
        let el = if state.side_tab == SideTab::Tools {
            compact_empty_state_layout(tree_area, m, &empty)
        } else {
            empty_state_layout(tree_area, m, &empty)
        };
        // The compact (Tools) state is top-aligned and **left-aligned** like
        // every other text of the panel; the others stay centred.
        let compact = state.side_tab == SideTab::Tools;
        let margin = m.line_height() * 0.5;
        let wrap_w = if compact {
            (l.sidebar.w - 2.0 * margin).max(0.0)
        } else {
            l.sidebar.w.max(0.0)
        };
        for (n, text) in wrap_to_width(m, &empty.sentence, wrap_w)
            .into_iter()
            .enumerate()
        {
            let w = m.width(&text).min(l.sidebar.w.max(0.0));
            let band = Band::at(
                if compact {
                    l.sidebar.x + margin
                } else {
                    l.sidebar.x + (l.sidebar.w - w) * 0.5
                },
                el.sentence.y + m.line_height() * n as f32,
                w,
                m.line_height(),
            );
            c.labels.push(Label {
                x: band.x,
                y: text_y(&band, m),
                text: m.ellipsize(&text, l.sidebar.w.max(0.0)),
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
        // The **second line**, on a line of its own, for the reason
        // [`EmptyState::phase`] gives: one long line is ellipsized and the end
        // — the one part that is a checkable claim — goes with it.
        if let (Some(phase), Some(band)) = (&empty.phase, el.phase) {
            c.labels.push(Label {
                x: band.x,
                y: text_y(&band, m),
                text: m.ellipsize(phase, band.w.max(0.0)),
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
        // The **action**, and it is a target: the sentence above says what the panel
        // is for, and this is the thing that fills it. A sentence that names an action
        // nobody can press is advice, not a way in.
        //
        // The **Tools** tab's action is its own target: the sidebar's action opens the
        // import checklist, and *Add a tunnel…* must not answer with the hosts of the
        // SSH config.
        if let (Some(action), Some(band)) = (&empty.action, el.action) {
            let spot = if state.side_tab == SideTab::Tools {
                map.tunnel_add.as_ref()
            } else if state.side_tab == SideTab::Macros {
                map.macro_add.as_ref()
            } else if state.side_tab == SideTab::Sftp {
                // The SFTP tab's action is *New session…* — the same target
                // the sidebar's second action uses.
                map.sidebar_empty_new.as_ref()
            } else {
                map.sidebar_empty.as_ref()
            };
            if let Some(spot) = spot {
                let interaction = crate::look::interaction_of(&spot.hit, state, true);
                // A **Secondary button**: the empty state's action is a
                // button with a fill and a rim, not a quiet plate that reads
                // as a line of text until the pointer finds it.
                let look = crate::look::button_look(
                    crate::modal::ButtonRole::Secondary,
                    interaction,
                    &crate::look::FormTokens::from(cfg),
                );
                plate(c, &band, &look, cfg);
                // The word sits **inside the plate's rim**, not on its edge:
                // `plate` draws `cfg.border_px` — four pixels at the shipped
                // settings — **inside** the band, and this row's label used to
                // start at `band.x`, so the rim ran through the first pixels of
                // *Add a tunnel…*.
                let inset = plate_text_inset(cfg);
                let caption = m.ellipsize(action, (band.w - inset * 2.0).max(0.0));
                c.labels.push(Label {
                    // A button's caption is **centred** in it.
                    x: band.x + ((band.w - m.width(&caption)) * 0.5).max(inset),
                    y: text_y(&band, m),
                    text: caption,
                    color: look.text,
                    face: FaceId::UI,
                    px,
                });
                // The **focus ring**, when the keyboard is on this action: the
                // panel's **buttons** region is the one stop of an empty panel,
                // and the ring says where the keys go. It is drawn **outside**
                // the plate, so no width of `ui.focus_ring_px` reaches the word.
                if view_keyboard(state).is_some_and(|k| k.on_button(0)) {
                    focus_ring_outside(c, &band, cfg);
                }
            }
        }
        // The **second** action: the other way in.
        if let (Some(action), Some(band)) = (&empty.action2, el.action2) {
            if let Some(spot) = map.sidebar_empty_new.as_ref() {
                let interaction = crate::look::interaction_of(&spot.hit, state, true);
                let look = crate::look::button_look(
                    crate::modal::ButtonRole::Secondary,
                    interaction,
                    &crate::look::FormTokens::from(cfg),
                );
                plate(c, &band, &look, cfg);
                c.labels.push(Label {
                    x: band.x + plate_text_inset(cfg),
                    y: text_y(&band, m),
                    text: m.ellipsize(action, (band.w - plate_text_inset(cfg) * 2.0).max(0.0)),
                    color: look.text,
                    face: FaceId::UI,
                    px,
                });
            }
        }
        return;
    }

    // The rows come **from the map**, not from a second walk over the tree: the map
    // already decided which ones are on screen and where, and a painter that decided
    // again is a painter that can disagree with the click handler.
    for spot in &map.tree_rows {
        let Hit::TreeRow(i) = spot.hit else {
            continue;
        };
        let Some(row) = state.tree.get(i) else {
            continue;
        };
        let y = spot.band.y;

        // The row's plate, first, so the icon and the label are drawn **over** it. The
        // row's own band is the target: a session row is as wide as the sidebar and is
        // clicked to the right of its name as often as on it.
        //
        // **Narrowed by the scrollbar's width**, because the scrollbar is drawn after
        // this and a plate under it would show at its left edge.
        let row_w = (l.sidebar.w - cfg.scrollbar_width).max(0.0);
        let (look, bar) = row_look_colours(row_look_for(&spot.hit, state, i), cfg);
        let row_band = Band::at(l.sidebar.x, y, row_w, row_h);
        let bar_band = Band::at(
            l.sidebar.x,
            y + 2.0 * cfg.scale,
            selection_bar_px(cfg),
            (row_h - 4.0 * cfg.scale).max(0.0),
        );
        paint_selected_row(
            c,
            cfg,
            &row_band,
            bar.is_some(),
            matches!(
                row_look_for(&spot.hit, state, i),
                RowLook::Hovered | RowLook::SelectedHovered
            ),
            bar.as_ref().map(|_| &bar_band),
        );
        // The **focus ring** on the selected row while the tree has the keyboard.
        // The selection bar already says *this row is selected*; the ring says *the
        // keyboard's navigation is here*, and it is drawn only in that state — the
        // same ring the tab strip uses, from the same function, so `ui.focus_ring`
        // and `ui.focus_ring_px` move both.
        if state.tree_has_keyboard && state.selected_row == Some(i) {
            focus_ring(c, &Band::at(l.sidebar.x, y, row_w, row_h), cfg);
        }

        // The row's marks — the twisty, the picture and the label's start — from the
        // function the hit map asks too, so the triangle that is drawn is the triangle
        // that is clicked.
        let marks = tree_marks(m, cfg, l, row, y, row_h);
        // The **twisty**, before the folder's picture and only on a folder: *this folder
        // is open* / *closed* is a fact only a folder has. Every other row leaves the band
        // empty, which is what lines the pictures of a column up.
        if let RowKind::Folder { expanded } = row.kind {
            // The disclosure is a small typographic chevron, not a filled triangle:
            // the row band remains the hit target while the mark stays quiet beside
            // the monochrome outline folder icon.
            let glyph = if expanded { "⌄" } else { "›" };
            let mark_m = m.with_px(twisty_side(cfg));
            let glyph_w = mark_m.width(glyph);
            c.labels.push(Label {
                x: marks.twisty.x + (marks.twisty.w - glyph_w) * 0.5,
                y: text_y(&marks.twisty, &mark_m),
                text: glyph.to_owned(),
                color: twisty_colour(&look, cfg),
                face: FaceId::UI,
                px: mark_m.px,
            });
        }
        let id = match row.kind {
            RowKind::Folder { expanded } => crate::icons::icon_for_key(if expanded {
                "row.folder-open"
            } else {
                "row.folder"
            })
            .expect("the folder rows have icons in the command table"),
            // The host's **own** icon when it has one, and the server picture
            // otherwise. The icon belongs to a **session**: a folder and a local
            // shell keep the icons they have always had.
            RowKind::Session => row.icon.unwrap_or_else(|| {
                crate::icons::icon_for_key("row.session")
                    .expect("the session rows have icons in the command table")
            }),
            RowKind::Local => crate::icons::icon_for_key("row.local")
                .expect("the local rows have icons in the command table"),
            // A **serial device** has its own picture: the console window is
            // what an SSH session and a local shell are, and a device is
            // neither.
            RowKind::Serial => crate::icons::icon_for_key("row.serial")
                .expect("the serial rows have icons in the command table"),
        };
        // The picture is drawn on the **row's own fill**, with **no tile** behind it.
        //
        // There was one: a `surface_0` plate under the picture of a selected row, so
        // that the icon would read as a cut-out to the window.
        //
        // The tint is the icon's own, and it reads: the selected row's plate is
        // `surface_3` and the hovered one is `mix(surface_3, text_primary, 0.08)` —
        // both dark in every one of the six themes, and the `icon-grey` role is a
        // light grey on all of them. The old measurement that wanted the plate was
        // about an `accent_muted` fill, which no row wears any more.
        icon_quad(c, icons, id, marks.icon.x, marks.icon.y, marks.icon.w);
        // The connected state, over the icon's bottom-right corner. It is drawn whether
        // or not the icon rasterised: a dot on its own is still "this one is live", and
        // a missing icon is a missing icon rather than a missing state.
        //
        // The **band** comes from [`tree_dot_band`], the same function the hit map
        // asks: a dot drawn in one place and pressed in another is a control that
        // cannot be pressed.
        if let Some(dot) = tree_dot_band(m, l, cfg, row, y, row_h) {
            fill(c, &dot, cfg.success);
        }

        // A folder's label carries its count, drawn here and **never stored** in
        // `TreeRow::label` — `filter_rows` matches on the label, and a stored `(22)` would
        // make the number itself match every filter.
        let row_text: String = match row.kind {
            RowKind::Folder { .. } => {
                folder_label(&row.label, hosts_under(state.uncollapsed, &row.label))
            }
            _ => row.label.clone(),
        };
        let label_x = marks.label_x;
        // Tags sit before the badges; both reserve room from the label so the
        // alias remains readable and chips never overlap it.
        let badge_w = tree_badges_width(m, cfg, row, row_h);
        let tag_w = tree_tags_width(m, cfg, row);
        let available = (rows_w - (label_x - l.sidebar.x) - 6.0 - badge_w - tag_w).max(0.0);
        let label_y = y + (row_h - px).max(0.0) * 0.5;
        // While a search is typed: the first row may be *Connect to …*; every other
        // row marks the part that matched and says which folder the host is in,
        // muted, after its name.
        let search = state.sidebar_search;
        let is_offer = i == 0 && search.is_some_and(|v| v.offer.is_some());
        let shown = if is_offer {
            emuterra_session::tr!("quick-connect.enter-typed", "text" => &row.label)
        } else {
            row_text.clone()
        };
        let shown = m.ellipsize(&shown, available);
        if let (Some(view), false) = (search, is_offer) {
            for (a, b) in view.marks(&shown) {
                let before: String = shown.chars().take(a).collect();
                let part: String = shown.chars().skip(a).take(b - a).collect();
                c.rects.push(
                    Rect::solid(
                        label_x + m.width(&before),
                        label_y,
                        m.width(&part),
                        m.line_height().min(row_h),
                        cfg.accent_muted,
                    )
                    .rounded(cfg.corner_radius.min(2.0)),
                );
            }
        }
        let label_w = m.width(&shown);
        c.labels.push(Label {
            x: label_x,
            y: label_y,
            text: shown,
            color: look.text,
            face: FaceId::UI,
            px: m.px,
        });
        if let (Some(view), false) = (search, is_offer) {
            let (suffix, marks) = view.suffix(&row.label);
            let gap = cfg.units(1.0);
            let room = (available - label_w - gap).max(0.0);
            if !suffix.is_empty() && room > m.width("mm") {
                let drawn = m.ellipsize(&suffix, room);
                let suffix_x = label_x + label_w + gap;
                for (a, b) in marks {
                    let before: String = drawn.chars().take(a).collect();
                    let part: String = drawn.chars().skip(a).take(b.saturating_sub(a)).collect();
                    if part.is_empty() {
                        continue;
                    }
                    c.rects.push(
                        Rect::solid(
                            suffix_x + m.width(&before),
                            label_y,
                            m.width(&part),
                            m.line_height().min(row_h),
                            cfg.accent_muted,
                        )
                        .rounded(cfg.corner_radius.min(2.0)),
                    );
                }
                c.labels.push(Label {
                    x: suffix_x,
                    y: label_y,
                    text: drawn,
                    color: if look.fill.is_some() {
                        look.text
                    } else {
                        cfg.text_muted
                    },
                    face: FaceId::UI,
                    px: m.px,
                });
            }
        }

        // The **badges**: the pictures of the facts about this host, at the right
        // of the row, and the `+N` for the ones that do not fit.
        //
        // The **bands** come from [`tree_badge_bands`], the same function the hit
        // map asks: a badge drawn in one place and pressed in another is a
        // control that cannot be pressed.
        let badges = tree_badges(cfg, row);
        let tags = tree_tags(row);
        let tag_bands = tree_tag_bands(m, l, cfg, row, y, row_h);
        for (i, tag) in tags.drawn.iter().enumerate() {
            let band = tag_bands[i];
            c.rects.push(
                Rect::solid(band.x, band.y, band.w, band.h, cfg.surface_3)
                    .rounded(cfg.corner_radius.min(band.h * 0.5))
                    .bordered(cfg.border_px, cfg.border),
            );
            c.labels.push(Label {
                x: band.x + cfg.units(1.0),
                y: y + (row_h - px).max(0.0) * 0.5,
                text: tag.clone(),
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
        if tags.hidden > 0 {
            let band = tag_bands[tags.drawn.len()];
            let text = super::plus_n(tags.hidden);
            c.rects.push(
                Rect::solid(band.x, band.y, band.w, band.h, cfg.surface_3)
                    .rounded(cfg.corner_radius.min(band.h * 0.5))
                    .bordered(cfg.border_px, cfg.border),
            );
            c.labels.push(Label {
                x: band.x + cfg.units(1.0),
                y: y + (row_h - px).max(0.0) * 0.5,
                text,
                color: cfg.text_muted,
                face: FaceId::UI,
                px,
            });
        }
        let badge_bands = tree_badge_bands(m, l, cfg, row, y, row_h);
        for (i, badge) in badges.drawn.iter().enumerate() {
            let band = badge_bands[i];
            icon_quad(
                c,
                icons,
                crate::icons::IconId(badge.use_name()),
                band.x,
                band.y,
                band.w,
            );
        }
        if badges.hidden > 0 {
            // The `+N`, at the right of the last badge — the badges are read from
            // the left, and the count of what is left is the last thing said.
            //
            // It is drawn in the **row's own text colour**, like the label and the twisty:
            // it is text, and `text_muted` is not readable on every plate a row can wear.
            // On a selected row's `accent_muted` it measures 1.06–1.56:1 and on the
            // selected-hovered `accent` 1.18–1.74:1, while the row's own `text_on_accent`
            // is the audited pair (5.25–7.63:1 on `accent_muted`, 5.14–14.25:1 on
            // `accent`).
            let text = plus_n(badges.hidden);
            let w = m.width(&text);
            c.labels.push(Label {
                x: l.sidebar.x + rows_w - 6.0 - w,
                y: y + (row_h - px).max(0.0) * 0.5,
                text,
                color: look.text,
                face: FaceId::UI,
                px: m.px,
            });
        }
    }

    // The scrollbar, only when there is something to scroll.
    //
    // It lives in the **tree area** — below the filter's row — so the bar never runs
    // over the filter's box.
    //
    // Both bands are the **map's**, so the thumb that is drawn is the one a press grabs.
    if let (Some(track), Some(thumb)) = (&map.tree_scrollbar, &map.tree_thumb) {
        fill(c, &track.band, cfg.surface_2);
        let color = match crate::look::interaction_of(&Hit::TreeScrollbar, state, true) {
            crate::look::Interaction::Pressed => cfg.accent,
            crate::look::Interaction::Rest => cfg.text_muted,
            _ => cfg.text_primary,
        };
        fill(c, thumb, color);
    }
    // The transfer line, at the foot: a text row and a thin bar.
    if let Some((text, share)) = state.transfer_line {
        let band = sidebar_transfer_band(l, cfg);
        fill(c, &band, cfg.surface_2);
        let pad = super::QUICK_PAD.min(band.w * 0.5);
        c.labels.push(Label {
            x: band.x + pad,
            y: band.y + cfg.units(0.5),
            text: m.ellipsize(text, (band.w - 2.0 * pad).max(0.0)),
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
        let h = (3.0 * cfg.scale).max(2.0);
        let bar = Band::at(
            band.x + pad,
            band.y + band.h - h - cfg.units(0.5),
            (band.w - 2.0 * pad).max(0.0),
            h,
        );
        fill(c, &bar, cfg.sunken);
        fill(
            c,
            &Band::at(bar.x, bar.y, bar.w * share.clamp(0.0, 1.0), bar.h),
            cfg.accent,
        );
    }
}

/// The side of the tree's disclosure **chevron**.
///
/// It follows the text-relative size of other disclosures and stays smaller than the
/// folder icon; the full twisty band remains the hit target.
pub fn twisty_side(cfg: &ChromeConfig) -> f32 {
    let unit = cfg.spacing_unit.max(1.0);
    ((cfg.font_px * 0.55 / unit).round() * unit).max(unit)
}

/// Which way a [`paint_triangle`] points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TriangleDir {
    Down,
    Up,
}

/// A triangle **centred** in its band, drawn as rows (or columns) of
/// rectangles: the shape a twisty and a scrollbar's arrow share.
///
/// The band may be wider or taller than the triangle; the mark is the smaller
/// side, centred, so a six-pixel scrollbar's arrow is a six-pixel triangle in a
/// one-line-tall arrow band and a tree's twisty is its own square.
pub(super) fn paint_triangle(c: &mut Chrome, band: &Band, dir: TriangleDir, colour: [f32; 4]) {
    paint_triangle_sized(c, band, dir, colour, band.w.min(band.h));
}

/// A triangle of an explicit `side`, **centred** in its band.
///
/// ## The shape, in rectangles
///
/// The window has no path drawing, so the triangle is a **stack**: `side / 2`
/// rectangles, each `side / steps` thick (2 px at the shipped sizes) and the `i`th one
/// `side - 2i` long, centred on the other axis. Downwards they are rows from the top
/// — 8, 6, 4, 2 px wide at the tree's mark; rightwards they are columns from the left
/// — 8, 6, …, 2 px tall.
///
/// The 2 px step is the **stroke** of a drawn shape, not a laid-out distance: the size
/// around it is a measured size on the grid, and the step is what that size is rasterised with.
pub(super) fn paint_triangle_sized(
    c: &mut Chrome,
    band: &Band,
    dir: TriangleDir,
    colour: [f32; 4],
    side: f32,
) {
    let side = side.min(band.w).min(band.h).max(0.0);
    let steps = (side * 0.5).floor();
    if steps < 1.0 {
        return;
    }
    let step = side / steps;
    let left = band.x + (band.w - side) * 0.5;
    let top = band.y + (band.h - side) * 0.5;
    for i in 0..steps as i32 {
        let long = side - 2.0 * i as f32;
        if long <= 0.0 {
            break;
        }
        let offset = (side - long) * 0.5;
        let (x, y, w, h) = match dir {
            TriangleDir::Down => (left + offset, top + i as f32 * step, long, step),
            TriangleDir::Up => (
                left + offset,
                top + side - (i + 1) as f32 * step,
                long,
                step,
            ),
        };
        c.rects.push(Rect::solid(x, y, w, h, colour));
    }
}

/// The colour of a folder's twisty.
///
/// ## The rule
///
/// The theme's **muted text** role — the same role the tree's count (`(13)`) and the Settings
/// page's description text wear. The twisty is a **quiet mark**, not the row's name: an open
/// folder's triangle in the row's **primary** text was a 16 px white triangle that shouted over
/// the folder's picture beside it and over the name.
///
/// ## The exception, and why it is measured
///
/// A row with a plate — a hover, a press, a selection — has repainted the pixels under the
/// triangle. On the selected row's `accent_muted`, `text_muted` measures **1.06–1.56:1**
/// across the six themes — invisible in all six, even at the **3:1** a component needs
/// (WCAG 1.4.11), which is the level a twisty is judged at rather than text's 4.5:1 — and
/// `text_primary` measures **1.04–3.31:1**, under that 3:1 in **four** of the six (`dark`
/// 2.02, `solarized` 1.86, `dracula` 2.16, `one-dark` 1.04) and under the text level in
/// all six. The selected row's own text is `text_on_accent`, which measures
/// **5.25–7.63:1** on the same plate, so whenever the row has a fill the twisty speaks in
/// the row's colour — which is also what makes a **hover** brighten the mark.
pub(super) fn twisty_colour(look: &crate::look::Look, cfg: &ChromeConfig) -> [f32; 4] {
    if look.fill.is_some() {
        look.text
    } else {
        cfg.text_muted
    }
}
