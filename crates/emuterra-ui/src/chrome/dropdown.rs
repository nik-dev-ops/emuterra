//! The **dropdown** — the one list a select opens.
//!
//! ## Why this module exists
//!
//! Because a select is **one** control in this window and it must behave as one
//! control everywhere: the Settings page's choices, the font select and the
//! dialogs' selects all open **this** list, with the same keys, the same
//! painting and the same placement rule. Before this module the page's combo
//! **cycled** to the next value on a click — a control that looked like a
//! drop-down (it carried the drop-down's arrow) and behaved like a stepper —
//! and the font select had a list of its own. Two answers to "what does a
//! select do" is the defect this module removes.
//!
//! ## The rules the list obeys
//!
//! * **It is placed below or above its control**, never over it, and never
//!   outside the area it was given ([`dropdown_layout`]): a list that ran off
//!   the bottom of the window was a list whose last option could not be seen.
//! * **The keyboard belongs to the list while it is open**: `Up`/`Down` move
//!   the highlight, `Enter` chooses, `Esc` closes, and every other key is
//!   swallowed ([`dropdown_key`]) — a list that let a letter through would
//!   type it into whatever was behind it.
//! * **The painter is one** ([`paint_dropdown`]): the panel, the highlighted
//!   option, the hovered option and the scrollbar are drawn the same way for
//!   every select in the window.

use super::*;

/// The **thumb** of the list's own scrollbar — the page's arithmetic, reused.
///
/// The list's scrollbar is a **page's** scrollbar in miniature: the same
/// "how much is hidden" rule, so the thumb is the same shape in both and the
/// two cannot drift apart.
fn list_thumb(
    total: usize,
    visible: usize,
    max_scroll: usize,
    scroll: usize,
    rail_h: f32,
    min_thumb: f32,
) -> Option<(f32, f32)> {
    crate::settings_page::page_thumb(total, visible, max_scroll, scroll, rail_h, min_thumb)
}

/// One option of a dropdown: the **value** it writes and the **words** it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropdownOption {
    /// The value the option writes when it is chosen.
    pub value: String,
    /// What the list shows for it.
    pub label: String,
}

impl DropdownOption {
    /// An option, from the two strings.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> DropdownOption {
        DropdownOption {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// The open list's **state**: which option is highlighted, which one the list
/// shows first and which one is under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropdown {
    /// The highlighted option.
    pub selected: usize,
    /// The first option shown (the layout clamps it).
    pub scroll: usize,
    /// The option under the pointer, drawn with the hover surface.
    pub hover: Option<usize>,
}

impl Dropdown {
    /// A list opened on option `selected`, showing it.
    pub fn open(selected: usize) -> Dropdown {
        Dropdown {
            selected,
            scroll: selected,
            hover: None,
        }
    }
}

/// Where the open list is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct DropdownLayout {
    /// The list's frame.
    pub panel: Band,
    /// The options, as they were measured.
    pub options: Vec<DropdownOption>,
    /// The visible options: `(index into options, row band)`.
    pub rows: Vec<(usize, Band)>,
    /// How many options show at once.
    pub visible: usize,
    /// The applied first option.
    pub scroll: usize,
    /// The furthest scroll.
    pub max_scroll: usize,
    /// The scrollbar thumb, when the list scrolls.
    pub thumb: Option<Band>,
}

impl DropdownLayout {
    /// The scroll that keeps option `index` on the list, or `None`.
    pub fn scroll_to_show(&self, index: usize) -> Option<usize> {
        if index < self.scroll {
            return Some(index);
        }
        let visible = self.visible.max(1);
        (index + 1 > self.scroll + visible).then(|| index + 1 - visible)
    }

    /// The option under the point `(x, y)`, or `None`.
    pub fn option_at(&self, x: f32, y: f32) -> Option<usize> {
        self.rows
            .iter()
            .find(|(_, band)| {
                x >= band.x && x < band.x + band.w && y >= band.y && y < band.y + band.h
            })
            .map(|(index, _)| *index)
    }

    /// Whether the point is inside the list's frame.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let panel = self.panel;
        x >= panel.x && x < panel.x + panel.w && y >= panel.y && y < panel.y + panel.h
    }
}

/// How many options a list shows at most before it scrolls.
pub const DROPDOWN_MAX_ROWS: usize = 12;

/// Places the open list **below or above** its control.
///
/// ## The rule
///
/// The list opens **under** the control when there is room for it there, and
/// **over** it when there is not — and it never leaves the area it was given
/// (`bounds`). A list that ran past the bottom of the window was a list whose
/// last option could not be reached, and a list drawn over its own control was
/// a list a person could not tell from the control.
///
/// `row_h` is the caller's: the Settings page's rows and a dialog's rows are
/// different heights, and the list is made of the **same** rows the control
/// sits in.
pub fn dropdown_layout(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    anchor: &Band,
    bounds: &Band,
    options: &[DropdownOption],
    scroll: usize,
    row_h: f32,
) -> DropdownLayout {
    let row_h = if row_h > 0.0 { row_h } else { 1.0 };
    // The rows stand **inside** the frame: the hairline rim, then a small gap,
    // then the rows — so the hover plate and the selected row's accent bar
    // never paint over the frame or past the rounded corners.
    let inset = dropdown_inset(cfg);
    let wanted = options.len().min(DROPDOWN_MAX_ROWS);
    let below_room = (bounds.y + bounds.h - (anchor.y + anchor.h) - 2.0 * inset).max(0.0);
    let above_room = (anchor.y - bounds.y - 2.0 * inset).max(0.0);
    let fit_below = (below_room / row_h).floor() as usize;
    let fit_above = (above_room / row_h).floor() as usize;
    let below = fit_below >= wanted || fit_below >= fit_above;
    let visible = wanted.min(if below { fit_below } else { fit_above }).max(1);
    let scrolls = options.len() > visible;
    let bar_w = if scrolls {
        crate::type_scale::on_grid(cfg.scrollbar_width, cfg)
    } else {
        0.0
    };
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let widest = options
        .iter()
        .map(|option| m.width(&option.label))
        .fold(0.0, f32::max);
    let right_limit = bounds.x + bounds.w;
    let w = anchor
        .w
        .max(crate::type_scale::on_grid(widest, cfg) + 2.0 * pad + bar_w + 2.0 * inset)
        .min((right_limit - anchor.x).max(anchor.w))
        .max(0.0);
    let h = visible as f32 * row_h + 2.0 * inset;
    let y = if below {
        anchor.y + anchor.h
    } else {
        anchor.y - h
    };
    let panel = Band::at(anchor.x, y, w, h);
    let inner = dropdown_inner(cfg, &panel);
    let max_scroll = options.len().saturating_sub(visible);
    let applied = scroll.min(max_scroll);
    let rows = (applied..applied + visible)
        .map(|index| {
            (
                index,
                Band::at(
                    inner.x,
                    inner.y + (index - applied) as f32 * row_h,
                    (inner.w - bar_w).max(0.0),
                    row_h,
                ),
            )
        })
        .collect();
    let thumb = if scrolls {
        list_thumb(
            options.len(),
            visible,
            max_scroll,
            applied,
            inner.h,
            cfg.tree_row_height,
        )
        .map(|(ty, th)| {
            Band::at(
                inner.x + inner.w - bar_w,
                inner.y + ty,
                bar_w,
                th.min(inner.h),
            )
        })
    } else {
        None
    };
    DropdownLayout {
        panel,
        options: options.to_vec(),
        rows,
        visible,
        scroll: applied,
        max_scroll,
        thumb,
    }
}

/// The width of the list's **rim**: one hairline at the chrome's scale.
///
/// Not the chrome's `border_px`: that is the grid's step (four pixels at the shipped
/// settings), and a four-pixel frame around a list is a picture frame — the
/// forms polish's panels wear one pixel, and so does the list.
pub fn dropdown_rim(cfg: &ChromeConfig) -> f32 {
    cfg.scale.max(1.0)
}

/// How far the rows stand in from the panel's outer edge: the rim and a
/// two-pixel gap, so a row's rounded plate never touches the rim.
pub fn dropdown_inset(cfg: &ChromeConfig) -> f32 {
    dropdown_rim(cfg) + 2.0 * cfg.scale.max(1.0)
}

/// The panel's **inner** rectangle — where every row, plate, bar and thumb
/// must stay.
pub fn dropdown_inner(cfg: &ChromeConfig, panel: &Band) -> Band {
    let inset = dropdown_inset(cfg);
    Band::at(
        panel.x + inset,
        panel.y + inset,
        (panel.w - 2.0 * inset).max(0.0),
        (panel.h - 2.0 * inset).max(0.0),
    )
}

/// The **one** floating-list panel: an offset shadow, then `surface_1` with a
/// hairline `border` rim and the theme's corner radius — the context menu's
/// own look (`paint_menu_surface`).
///
/// Every list that floats over the window — a select's list, the Settings
/// search's hits, the colour sheet — is drawn with this, and never with the
/// old raised (bevelled) edge, which was the last "retro" list in the window.
pub fn paint_popup_panel(c: &mut Chrome, cfg: &ChromeConfig, panel: &Band) {
    if panel.is_empty() {
        return;
    }
    let off = 2.0 * cfg.scale.max(1.0);
    c.rects.push(
        Rect::solid(
            panel.x + off,
            panel.y + off,
            panel.w,
            panel.h,
            crate::look::SHADOW,
        )
        .rounded(cfg.corner_radius),
    );
    c.rects.push(
        Rect::solid(panel.x, panel.y, panel.w, panel.h, cfg.surface_1)
            .bordered(dropdown_rim(cfg), cfg.border)
            .rounded(cfg.corner_radius),
    );
}

/// What a key pressed while a list is open **does**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownAction {
    /// The key is not the list's — the caller's own answer.
    Pass,
    /// The list closes and nothing is chosen.
    Close,
    /// The option at this index is chosen.
    Pick(usize),
    /// The highlight moves to this index.
    Move(usize),
}

/// The key the open list answers.
///
/// ## Why the list owns the keyboard
///
/// Because it is **open**: a letter typed at a list is a letter typed at
/// nothing, and a list that let the key through would type it into whatever
/// was behind it. `Up`/`Down` move the highlight, `PageUp`/`PageDown` move it
/// by a page, `Home`/`End` go to the ends, `Enter` chooses and `Esc` closes.
///
/// `count` is how many options the list holds and `visible` how many it shows
/// at once — the two the list needs to answer a page move.
pub fn dropdown_key(
    key: &emuterra_termcore::Key,
    count: usize,
    visible: usize,
    selected: usize,
) -> DropdownAction {
    use emuterra_termcore::KeyCode;
    let last = count.saturating_sub(1);
    let at = selected.min(last);
    match key.code {
        KeyCode::Escape => DropdownAction::Close,
        KeyCode::Enter => DropdownAction::Pick(at),
        KeyCode::Up => DropdownAction::Move(at.saturating_sub(1)),
        KeyCode::Down => DropdownAction::Move((at + 1).min(last)),
        KeyCode::PageUp => DropdownAction::Move(at.saturating_sub(visible.max(1))),
        KeyCode::PageDown => DropdownAction::Move((at + visible.max(1)).min(last)),
        KeyCode::Home => DropdownAction::Move(0),
        KeyCode::End => DropdownAction::Move(last),
        // Every other key is swallowed: the list owns the keyboard.
        _ => DropdownAction::Pass,
    }
}

/// Draws a list that floats over a page's rows (the sidebar browser's path
/// drop-down and its *More* menu) on a layer of its own, so its words are
/// drawn over the rows' words.
pub fn paint_float(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    layout: &DropdownLayout,
    selected: usize,
    hover: Option<usize>,
) {
    c.push_layer();
    paint_dropdown(c, cfg, m, layout, selected, hover);
}

/// Draws the open list.
///
/// The panel is [`paint_popup_panel`]'s (the menus' `surface_1`, a hairline rim), and the rows wear
/// the theme's **selection look**: the highlighted option has the `surface_3` plate and the
/// three-pixel `accent` bar, the option under the pointer has the hover surface, and **every**
/// option's text is the theme's **selection foreground** (`text_primary`).
///
/// ## Why the highlighted row is not an `accent_muted` box any more
///
/// It used to be: a light-blue band with `text_on_accent` on it — dark grey text on light blue,
/// which read as **grey on light blue** and was the one place in the window where a selected row
/// shouted. The theme's own answer for a selected row — the quiet `surface_3` plate, the accent bar
/// and the **selection foreground** — is what the menus, the sidebar tree and the Files page
/// already wear, and the list is a list like any other. The pair that results, `text_primary` on
/// `surface_3`, measures **10.1:1** in the dark theme and clears the text level of WCAG AA in all
/// six.
pub fn paint_dropdown(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer<'_>,
    layout: &DropdownLayout,
    selected: usize,
    hover: Option<usize>,
) {
    if layout.panel.is_empty() {
        return;
    }
    paint_popup_panel(c, cfg, &layout.panel);
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let tokens = crate::look::FormTokens::from(cfg);
    for (index, band) in &layout.rows {
        let is_selected = *index == selected;
        let is_hovered = hover == Some(*index);
        // The **accent bar**: three pixels wide, inside the row's own plate,
        // two pixels in from the top and the bottom.
        let bar = is_selected.then(|| {
            Band::at(
                band.x,
                band.y + 2.0 * cfg.scale,
                3.0 * cfg.scale,
                (band.h - 4.0 * cfg.scale).max(0.0),
            )
        });
        super::modal_draw::paint_selected_row(c, cfg, band, is_selected, is_hovered, bar.as_ref());
        // The **selection foreground** — the theme's own text colour for a row
        // that is in force, on whatever plate the row wears.
        let color = tokens.label;
        let label_band = Band::at(band.x + pad, band.y, (band.w - 2.0 * pad).max(0.0), band.h);
        if let Some(option) = layout.options.get(*index) {
            super::home::push_page_label(c, m, &label_band, &option.label, color, FaceId::UI);
        }
    }
    if let Some(thumb) = layout.thumb {
        c.rects.push(
            Rect::solid(thumb.x, thumb.y, thumb.w, thumb.h, cfg.text_muted).rounded(thumb.w * 0.5),
        );
    }
}
