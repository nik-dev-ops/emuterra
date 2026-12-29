use super::*;

/// The context menu's **state**, as opposed to its contents.
///
/// The contents are [`crate::context_menu::ITEMS`], a constant table; the state is where it
/// was opened, whether it is open, and which row the keyboard is on. Splitting them means
/// the painter takes the same slice on every frame and the state stays three words.
///
/// The **submenu** is the one part that is not `Copy`: it holds the rows it
/// shows, and the rows are the eight **user** definitions' files as well as
/// the six built-ins — a list that is read when the submenu opens and is not
/// the same on every machine.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContextMenuState {
    /// Where the menu was opened, in pixels.
    pub at: (f32, f32),
    /// The row `Up`/`Down` is on. `None` until a key moves it.
    ///
    /// `None` rather than `Some(0)` so that "nothing is highlighted" is expressible — a menu
    /// that opens with the first row highlighted turns `Down` into "skip the first item",
    /// which is the behaviour almost every other application gets wrong.
    pub selected: Option<usize>,
    /// The rows that are **disabled** because they need a selection and there is none.
    ///
    /// The **rows** and not a count of them, and this is a fix: a count of them was
    /// read as "the **first** `n` rows are disabled", and the rows that need a
    /// selection are **not** the first ones — *Copy* is the first row and *Select All*
    /// is the fourth, so a menu with nothing selected refused *Paste*, *Select All*
    /// and *Select to Line Start* as well.
    ///
    /// The list is **sorted**, so the question "is row `i` disabled" is a
    /// binary search and not a walk.
    pub disabled_rows: Vec<usize>,
    /// The rows drawn with a **marker dot** — a toggle that is on.
    ///
    /// The **state** and not a field of the row: the tab menu's *Broadcast to this
    /// tab* is one constant row whose tick depends on which tab was right-clicked,
    /// and a static table cannot hold a per-window answer. Sorted for the same
    /// reason [`Self::disabled_rows`] is.
    pub checked_rows: Vec<usize>,
    /// The open **submenu**, or `None`.
    ///
    /// `None` is the state of every menu that has no submenu open, and the
    /// submenu is opened with `Right` on the row that has one.
    pub submenu: Option<crate::context_menu::Submenu>,
    /// **Which** table the menu shows.
    ///
    /// The terminal's rows or the **host**'s — a host in the sidebar has its
    /// own menu, and the painter and the hit map have to agree about which one
    /// is on the screen.
    pub rows: crate::context_menu::Rows,
}
impl ContextMenuState {
    /// A menu opened at `at` with nothing highlighted.
    pub fn at(at: (f32, f32)) -> Self {
        ContextMenuState {
            at,
            selected: None,
            disabled_rows: Vec::new(),
            checked_rows: Vec::new(),
            submenu: None,
            rows: crate::context_menu::Rows::default(),
        }
    }

    /// A menu opened at `at` that shows `rows`.
    pub fn with_rows(at: (f32, f32), rows: crate::context_menu::Rows) -> Self {
        ContextMenuState {
            rows,
            ..Self::at(at)
        }
    }

    /// Whether row `i` is drawn as disabled.
    pub fn is_disabled(&self, i: usize) -> bool {
        self.disabled_rows.binary_search(&i).is_ok()
    }

    /// Whether row `i` is drawn with a **marker dot**.
    pub fn is_checked(&self, i: usize) -> bool {
        self.checked_rows.binary_search(&i).is_ok()
    }

    /// How many rows are disabled.
    pub fn disabled_count(&self) -> usize {
        self.disabled_rows.len()
    }

    /// The row `Alt`+`letter` reaches, if this menu has one.
    ///
    /// The **painted** rows and not the table's, so a row the window has
    /// disabled — a copy row with nothing selected — answers to no letter,
    /// which is the same fact the painter draws muted.
    pub fn row_for_mnemonic(&self, letter: char) -> Option<usize> {
        crate::context_menu::row_for_mnemonic(&context_menu_rows(self), letter)
    }

    /// The next row `Down` goes to, or the same one at the end.
    ///
    /// **Wraps round**, because a menu that stops at the last row is a menu where `Down`
    /// does nothing at the bottom and a person cannot tell whether the key is broken or the
    /// menu is. `Up` wraps the other way for the same reason.
    pub fn move_down(&mut self, n: usize) -> Option<usize> {
        self.selected = Some(match self.selected {
            None => 0,
            Some(i) if i + 1 >= n => 0,
            Some(i) => i + 1,
        });
        self.selected.filter(|_| n > 0)
    }

    /// The row `Up` goes to.
    pub fn move_up(&mut self, n: usize) -> Option<usize> {
        self.selected = Some(match self.selected {
            None => n.saturating_sub(1),
            Some(0) => n.saturating_sub(1),
            Some(i) => i - 1,
        });
        self.selected.filter(|_| n > 0)
    }
}

/// One row of a menu, as the **shared painter** and the **hit map** see it.
///
/// ## Why this exists, and why it is not the table
///
/// A table row ([`crate::context_menu::ContextItem`], a
/// [`crate::menu_bar::MenuBarRow`], a [`crate::context_menu::SyntaxItem`]) says
/// what a row *is*. What the window **shows** is a fact of the moment: which row
/// the keyboard is on, whether the marker is lit, whether the row can be
/// pressed, and which [`Hit`] it answers to. That is this type, and it is built
/// **once per menu per frame** by [`context_menu_rows`], [`bar_rows`] and
/// [`submenu_rows`] — the same three functions the painter and the hit map both
/// call.
///
/// The separators and the chevron are part of it rather than a painter's `if`:
/// the table says where the groups are (`separator_before`) and which row opens
/// a submenu (`opens_submenu`), and the layout turns them into geometry both
/// sides read.
pub(crate) struct PaintedRow<'a> {
    /// The sentence a person reads. It is **owned** for a context-menu row, whose
    /// text comes out of the catalogue, and **borrowed** for a row that already
    /// carries the text (a menu-bar row, a submenu name).
    pub(super) label: std::borrow::Cow<'a, str>,
    /// The row's **hint column** — a chord, a phase or a gesture.
    ///
    /// It is **owned** for the words that come out of the catalogue (the
    /// gestures) and **borrowed** for the ones the table carries (a chord, a
    /// phase), for the reason the label's own comment gives.
    pub(super) hint: Option<std::borrow::Cow<'a, str>>,
    pub(super) marker: bool,
    pub(super) checked: bool,
    pub(super) swatch: Option<[f32; 4]>,
    pub(super) disabled: bool,
    pub(super) selected: bool,
    pub(super) separator_before: bool,
    pub(super) opens_submenu: bool,
    pub(super) mnemonic: Option<char>,
    /// Where `mnemonic` stands in `label`, as a byte offset — the marked glyph's
    /// position, not `label.find(mnemonic)`.
    pub(super) mnemonic_byte: Option<usize>,
    pub(super) hit: Hit,
}
impl crate::context_menu::MenuRow for PaintedRow<'_> {
    fn label(&self) -> &str {
        self.label.as_ref()
    }

    fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }

    fn has_marker(&self) -> bool {
        self.marker
    }

    fn checked(&self) -> bool {
        self.checked
    }

    fn swatch(&self) -> Option<[f32; 4]> {
        self.swatch
    }

    fn disabled(&self) -> bool {
        self.disabled
    }

    fn selected(&self) -> bool {
        self.selected
    }

    fn separator_before(&self) -> bool {
        self.separator_before
    }

    fn opens_submenu(&self) -> bool {
        self.opens_submenu
    }

    fn mnemonic(&self) -> Option<char> {
        self.mnemonic
    }

    fn mnemonic_byte(&self) -> Option<usize> {
        self.mnemonic_byte
    }

    fn hit(&self) -> Hit {
        self.hit
    }
}

/// The open **context menu**'s rows, with this window's own state resolved.
///
/// `pub(crate)` so the context menu's own tests can read the **painted** rows
/// — the ones the window draws — and not only the table the painter reads.
pub(crate) fn context_menu_rows(menu: &ContextMenuState) -> Vec<PaintedRow<'_>> {
    use crate::context_menu::MenuRow;
    menu.rows
        .items()
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let marked =
                emuterra_session::i18n::split_marker(&emuterra_session::tr!(item.label_key));
            // The catalogue's marker wins; the table's letter is the English
            // fallback for a value that does not mark one. The marker also says
            // **where** the letter stands, which is the glyph the painter lines.
            let mnemonic = marked.letter.or_else(|| item.mnemonic());
            let mnemonic_byte = marked
                .letter_byte
                .or_else(|| mnemonic.and_then(|letter| marked.text.find(letter)));
            // Two different facts wear the same look: a row the table names a
            // phase for is not built, and a row that needs a selection has none.
            // Both are rows that do nothing, so both are drawn disabled.
            let disabled = item.disabled() || menu.is_disabled(i);
            PaintedRow {
                label: std::borrow::Cow::Owned(marked.text),
                // The **hint column**: the words the catalogue holds (the two
                // gestures) come first, and the table's own chord or phase
                // comes after. One column, one thing in it.
                //
                // A **disabled** row that says **why** says it here: a row a
                // person cannot press must say what is missing, and the
                // column beside it is where a menu says things.
                hint: match item.disabled_hint_key {
                    Some(key) if disabled => {
                        Some(std::borrow::Cow::Owned(emuterra_session::tr!(key)))
                    }
                    _ => match item.hint_key {
                        Some(key) => Some(std::borrow::Cow::Owned(emuterra_session::tr!(key))),
                        None => item.hint().map(std::borrow::Cow::Borrowed),
                    },
                },
                marker: item.has_marker(),
                checked: menu.is_checked(i),
                swatch: match item.action {
                    crate::context_menu::ContextAction::TabSetColor(Some(name)) => {
                        crate::chrome::tab_color_swatch(name, [0.0; 4])
                    }
                    _ => None,
                },
                disabled,
                selected: menu.selected == Some(i),
                separator_before: item.separator_before(),
                opens_submenu: item.opens_submenu(),
                mnemonic,
                mnemonic_byte,
                hit: Hit::ContextItem(i),
            }
        })
        .collect()
}

/// The open **submenu**'s rows, with the name in force marked.
pub(super) fn submenu_rows(sub: &crate::context_menu::Submenu) -> Vec<PaintedRow<'_>> {
    sub.items
        .iter()
        .enumerate()
        .map(|(i, item)| PaintedRow {
            label: std::borrow::Cow::Borrowed(&item.label),
            // A submenu row is a name: no chord and no phase column.
            hint: None,
            // The dot column is always reserved, because the name in force is
            // always marked.
            marker: true,
            checked: sub.active == i,
            swatch: item.swatch,
            disabled: false,
            selected: sub.selected == Some(i),
            separator_before: false,
            opens_submenu: false,
            mnemonic: None,
            mnemonic_byte: None,
            hit: Hit::ContextSubItem(i),
        })
        .collect()
}

/// The open **menu-bar drop-down**'s rows, with its hint resolved.
pub(super) fn bar_rows(open: &crate::menu_bar::OpenMenu) -> Vec<PaintedRow<'_>> {
    use crate::context_menu::MenuRow;
    open.rows
        .iter()
        .enumerate()
        .map(|(i, row)| PaintedRow {
            label: std::borrow::Cow::Borrowed(row.label.as_str()),
            hint: row.hint().map(std::borrow::Cow::Borrowed),
            marker: row.has_marker(),
            checked: row.checked,
            swatch: None,
            disabled: row.disabled(),
            selected: open.selected == Some(i),
            separator_before: row.separator_before(),
            opens_submenu: row.opens_submenu(),
            mnemonic: row.mnemonic(),
            mnemonic_byte: row.mnemonic_byte(),
            hit: Hit::MenuRow(i),
        })
        .collect()
}

/// Draws one menu surface — the context menu, a menu bar's drop-down and the submenu are all
/// **this** panel.
///
/// ## Why one function, and not two that look alike
///
/// A separate painter for the menu bar's drop-down over the same
/// `menu_layout` would be a second painting of one thing, and that is how they drift apart.
/// A row's plate, its colour, its marker, its hint and its chord are decisions
/// about *a menu row*, not about *which menu* — so they live here once, and the
/// callers differ only in the rows they hand over.
///
/// ## The panel
///
/// `surface_1` — the theme's elevated panel — drawn as a `plate`, so it has the
/// theme's `border` and `ui.corner_radius` (a bare `fill` had neither and
/// the panel read as a hole in the window). The **shadow** is the existing offset
/// rectangle in `sunken`, rounded like the panel, because it is what makes a
/// floating panel read as floating.
///
/// ## Why `surface_1`, and not a role invented for it
///
/// The selected row is `accent`, the disabled rows are `text_muted` on `surface_1`, and all
/// three pairs are in `themes.rs`'s audit already.
///
/// ## The hint column
///
/// The **hint column is right-aligned** to the panel's edge: every terminal that
/// prints a shortcut puts it in one column at the right, and a column that moves
/// with the label is a column nobody can scan. The row that opens a submenu has a
/// chevron there instead, and a checked row has the marker dot in the column
/// `menu_width` reserved for it.
pub fn paint_menu_surface<R: crate::context_menu::MenuRow>(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    layout: &crate::context_menu::MenuLayout,
    rows: &[R],
    state: &ChromeState<'_>,
) {
    let metrics = layout.metrics;
    if layout.panel.is_empty() {
        return;
    }
    // A **shadow**: one rectangle, offset, in a colour darker than the panel. It is what
    // makes a floating panel read as floating, and it costs one rectangle.
    plate(
        c,
        &Band::at(
            layout.panel.x + metrics.pad / 2.0,
            layout.panel.y + metrics.pad / 2.0,
            layout.panel.w,
            layout.panel.h,
        ),
        &crate::look::Look {
            fill: Some(crate::look::SHADOW),
            border: None,
            text: cfg.text_primary,
            edge: crate::look::Edge::None,
        },
        cfg,
    );
    plate(
        c,
        &layout.panel,
        &crate::look::Look {
            fill: Some(cfg.surface_1),
            border: Some(cfg.border),
            text: cfg.text_primary,
            edge: crate::look::Edge::None,
        },
        cfg,
    );
    // The **group separators**, where the layout put them. They are not targets:
    // a click on one lands on the panel and closes the menu, like a click on a gap.
    for rule in &layout.rules {
        fill(c, rule, crate::look::FormTokens::from(cfg).divider);
    }

    // The **marker column**: one column for the whole panel when any row is a
    // toggle, so a ticked row and an unticked one start at the same x. The
    // capacity is the rows' (`has_marker`), the state is each row's (`checked`),
    // and both are what `menu_width` reserved the room for.
    let marker_w = if rows.iter().any(crate::context_menu::MenuRow::has_marker) {
        crate::context_menu::DOT_PX + metrics.key_gap
    } else {
        0.0
    };
    let swatch_w = if rows.iter().any(|row| row.swatch().is_some()) {
        12.0 + metrics.key_gap
    } else {
        0.0
    };
    // The chevron of a row that opens a submenu. The same two characters the
    // select rows use, and a face without them draws `<` and `>` — a box where an
    // arrow should be is a picture that says nothing.
    let chevron = select_arrows(m).1.to_string();
    let chevron_w = m.width(&chevron);

    for (i, band) in layout.rows.iter().enumerate() {
        let Some(row) = rows.get(layout.first_item + i) else {
            continue;
        };
        let hit = row.hit();
        let selected = row.selected();
        let disabled = row.disabled();
        // The mouse's row and the keyboard's row are the same row and the same
        // treatment, and the **hover** goes through the same table as every other
        // control. A row that cannot be pressed is `Disabled` for the mouse too,
        // so a pointer cannot light up a row that does nothing.
        let interaction = crate::look::interaction_of(&hit, state, !disabled);
        // The row's plate is **inside** the panel's border.
        //
        // The border is the panel's edge, and a row's fill drawn over it cuts
        // the border in two: the menu looks broken exactly where the selection
        // is, and the person reads the selection as a plate that belongs to
        // something else. So the plate's band is the panel's **client area** —
        // the row's own band less the border on each side.
        //
        // And it is **square**: a menu row is a line in a list, and its
        // highlight is a rectangle (see [`plate_with_radius`]).
        let inner = Band {
            x: band.x + cfg.border_px,
            w: (band.w - cfg.border_px * 2.0).max(0.0),
            ..*band
        };
        // The **selected** row wears the selection look: the `surface_3` plate and
        // the **three pixel** `accent` bar on the row's left edge — not
        // a full bright accent box, which would be the window's loudest
        // colour used for "this row is the one you are on".
        let hovered = interaction == crate::look::Interaction::Hover;
        let tokens = crate::look::FormTokens::from(cfg);
        let row_look = crate::look::selected_row_look(selected, hovered, &tokens);
        if disabled {
            // A row that cannot be pressed keeps the **band's** own answer: it
            // is flat and it is muted, and it never lights up.
            let look = crate::look::surface_for(crate::look::Interaction::Disabled, cfg);
            plate_with_radius(c, &inner, &look, cfg, 0.0);
        } else {
            plate_with_radius(c, &inner, &row_look, cfg, 0.0);
            if selected {
                // The **accent bar**: three pixels wide, inside the plate, two
                // pixels in from the top and the bottom.
                fill(
                    c,
                    &Band::at(
                        inner.x,
                        inner.y + 2.0 * cfg.scale,
                        3.0 * cfg.scale,
                        (inner.h - 4.0 * cfg.scale).max(0.0),
                    ),
                    cfg.accent,
                );
            }
        }
        let color = if disabled {
            cfg.text_muted
        } else {
            row_look.text
        };
        let ty = text_y(band, m);
        if row.checked() {
            let dot = Band::at(
                band.x + metrics.pad,
                band.y + (band.h - crate::context_menu::DOT_PX) / 2.0,
                crate::context_menu::DOT_PX,
                crate::context_menu::DOT_PX,
            );
            // The **dot** is the marker of the item in force, and it is the
            // `accent` colour on **every** row — the selected one included.
            //
            // It is not `text_on_accent` on the selected row, because the
            // selected row is not a **bright accent box** with the dot as a hole
            // in it. The selection look is a quiet `surface_3` plate with an
            // `accent` bar, and a `text_on_accent` dot on a `surface_3` plate
            // is a dot nobody can see.
            fill(c, &dot, cfg.accent);
        }
        if let Some(swatch) = row.swatch() {
            let side = 12.0f32.min((band.h - 4.0 * cfg.scale).max(0.0));
            let swatch_band = Band::at(
                band.x + metrics.pad + marker_w,
                band.y + (band.h - side) / 2.0,
                side,
                side,
            );
            fill(c, &swatch_band, swatch);
        }
        // The **hint column** and the **chevron** share the right-hand edge: a
        // row has one or the other, never both (a submenu row prints no chord).
        let right = band.x + band.w - metrics.pad;
        let mut reserved = 0.0;
        if row.opens_submenu() {
            c.labels.push(Label {
                x: right - chevron_w,
                y: ty,
                text: chevron.clone(),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
            reserved = chevron_w + metrics.key_gap;
        }
        if let Some(hint) = row.hint() {
            let w = m.width(hint);
            c.labels.push(Label {
                x: right - w,
                y: ty,
                text: hint.to_string(),
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
            reserved = w + metrics.key_gap;
        }
        // The label is **ellipsized to the panel**: a user's own definition may
        // have a name longer than the window is wide, and a label that runs off
        // the edge is a label that is half read.
        let label_x = band.x + metrics.pad + marker_w + swatch_w;
        let text = m.ellipsize(row.label(), (right - reserved - label_x).max(0.0));
        // The mnemonic's underline, drawn by the same function the bar's own
        // letters use. A menu's rows underline their letters **while the menu is
        // open** — the classic Win32 behaviour, and the only one under which a
        // person who opened it with the mouse can see them. (The **bar's** seven
        // are the other rule: `paint_menu_bar` draws those only while `Alt` is
        // held, because the bar is always on the screen.) A **disabled** row draws
        // none — it answers to no letter, and a mark under a letter that does
        // nothing is a promise.
        if !disabled {
            if let (Some(mnemonic), Some(byte)) = (row.mnemonic(), row.mnemonic_byte()) {
                underline_mnemonic(c, m, label_x, ty, &text, (mnemonic, byte), color);
            }
        }
        c.labels.push(Label {
            x: label_x,
            y: ty,
            text,
            color,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// Draws the context menu over everything, when it is open.
///
/// The submenu is drawn **after** the main panel, so it is over it — a submenu
/// that opened to the left of a main menu near the right-hand edge would
/// otherwise be under it. Both are one call to [`paint_menu_surface`].
pub(super) fn paint_context_menu(
    c: &mut Chrome,
    state: &ChromeState<'_>,
    cfg: &ChromeConfig,
    window: Band,
    m: &Measurer,
) {
    let Some(menu) = state.context else {
        return;
    };
    let rows = context_menu_rows(menu);
    let metrics = crate::context_menu::MenuMetrics::for_chrome(cfg, m);
    let layout =
        crate::context_menu::menu_layout(menu.at, &rows, metrics, m, window, menu.selected);
    paint_menu_surface(c, cfg, m, &layout, &rows, state);

    let Some(sub) = menu.submenu.as_ref() else {
        return;
    };
    let sub_rows = submenu_rows(sub);
    let sub_layout =
        crate::context_menu::submenu_layout(&layout, metrics, m, window, &sub_rows, sub.selected);
    paint_menu_surface(c, cfg, m, &sub_layout, &sub_rows, state);
}

/// Draws the menu bar's open **drop-down**.
///
/// The same panel as the context menu.
///
/// The **disabled look, and the reason beside it**: a row that is not built is
/// drawn in `text_muted` and **does not light up under the pointer**, because a
/// control that highlights and then reports "this does nothing" has already told
/// the person it works. Its **reason** is printed in the right-hand column, where
/// the chord goes for a row that has one.
pub(super) fn paint_menu_dropdown(
    c: &mut Chrome,
    state: &ChromeState<'_>,
    cfg: &ChromeConfig,
    window: Band,
    m: &Measurer,
) {
    let Some(open) = state.menu_bar else {
        return;
    };
    let rows = bar_rows(open);
    let metrics = crate::context_menu::MenuMetrics::for_chrome(cfg, m);
    let layout =
        crate::context_menu::menu_layout(open.at, &rows, metrics, m, window, open.selected);
    paint_menu_surface(c, cfg, m, &layout, &rows, state);
}

/// Draws the **tooltip** — the hint beside the pointer.
///
/// ## Where it is, and why
///
/// **Beside the pointer and below it**, and never **on** it: a tooltip drawn over the
/// thing it describes hides the thing it describes, and the pointer is what the
/// person is looking at.
///
/// The panel is `surface_1` over a `sunken` shadow. Where the tooltip's plate goes:
/// its top-left corner, in pixels.
///
/// With a **control** (`anchor`) the plate is placed **below** it, starting at
/// the pointer's column, and **above** it when there is no room below; it is
/// then clamped into the window **horizontally only**, so it never slides
/// back over the control or its neighbours in the same row. Without a
/// control it sits beside the pointer, clamped into the window.
pub fn tooltip_origin(
    at: (f32, f32),
    anchor: Option<(f32, f32, f32, f32)>,
    size: (f32, f32),
    window: (f32, f32),
    gap: f32,
) -> (f32, f32) {
    let (w, h) = size;
    let clamp_x = |x: f32| x.min((window.0 - w).max(0.0)).max(0.0);
    let clamp_y = |y: f32| y.min((window.1 - h).max(0.0)).max(0.0);
    match anchor {
        Some((ax, ay, _aw, ah)) => {
            let below = ay + ah + gap.max(2.0);
            let y = if below + h <= window.1 {
                below
            } else {
                clamp_y(ay - h - gap.max(2.0))
            };
            (clamp_x(at.0.max(ax)), y)
        }
        None => (clamp_x(at.0 + 12.0), clamp_y(at.1 + 18.0)),
    }
}

pub(super) fn paint_tooltip(c: &mut Chrome, cfg: &ChromeConfig, tip: &Tooltip, m: &Measurer) {
    let pad = cfg.density.pad_px(1.0);
    // A **table** tooltip (a host's facts): one `label\tvalue` per line,
    // the labels in one column and the values in the next, a long value
    // wrapped at a path or word boundary instead of being cut.
    if tip.text.contains('\t') {
        paint_tooltip_table(c, cfg, tip, m, pad);
        return;
    }
    // A long sentence is wrapped into a readable column, never wider than the
    // window; a word wider than the column is cut with an ellipsis.
    let room = (c.size.0 - pad * 2.0).max(0.0);
    let column = (m.width("0") * TOOLTIP_COLUMN_DIGITS).min(room);
    let lines: Vec<String> = crate::chrome::wrap_row_text(m, &tip.text, column)
        .iter()
        .map(|line| m.ellipsize(line, room))
        .collect();
    let line_h = m.px * 1.4;
    let w = lines.iter().map(|line| m.width(line)).fold(0.0, f32::max) + pad * 2.0;
    let h = line_h * lines.len().max(1) as f32 + pad * 2.0;
    // **Below and to the right** of the pointer, and clamped into the window so a
    // tooltip at the bottom-right corner is not drawn off the screen — the same
    // problem `context_menu::menu_origin` solves for a menu.
    let window = Band::at(0.0, 0.0, c.size.0, c.size.1);
    let (x, y) = tooltip_origin(tip.at, tip.anchor, (w, h), (window.w, window.h), pad);
    let panel = Band::at(x, y, w, h);
    fill(
        c,
        &Band::at(x + pad / 2.0, y + pad / 2.0, w, h),
        crate::look::SHADOW,
    );
    fill(c, &panel, cfg.surface_1);
    for (n, text) in lines.into_iter().enumerate() {
        c.labels.push(Label {
            x: panel.x + pad,
            y: panel.y + pad + line_h * n as f32,
            text,
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// The widest line of a tooltip's sentence, in digits of the interface font.
const TOOLTIP_COLUMN_DIGITS: f32 = 64.0;

/// The `label\tvalue` lines of a table tooltip, with each value wrapped to
/// `max_w` by `width`: `(label, value line)` pairs, the label only on the
/// first line of its value.
pub fn tooltip_table_rows(
    text: &str,
    max_w: f32,
    width: impl Fn(&str) -> f32,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let (label, value) = line.split_once('\t').unwrap_or((line, ""));
        for (k, piece) in wrap_value(value, max_w, &width).into_iter().enumerate() {
            out.push((
                if k == 0 {
                    label.to_string()
                } else {
                    String::new()
                },
                piece,
            ));
        }
    }
    out
}

/// Wraps `value` into lines no wider than `max_w`, breaking after a space, a
/// `/`, a `\\`, a `-` or a `.`; a run with no such place is broken where it
/// has to be. Never an empty list.
pub fn wrap_value(value: &str, max_w: f32, width: &dyn Fn(&str) -> f32) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in value.chars() {
        cur.push(ch);
        if matches!(ch, ' ' | '/' | '\\' | '-' | '.') {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for tok in tokens {
        let joined = format!("{line}{tok}");
        if width(joined.trim_end()) <= max_w || line.is_empty() {
            line = joined;
        } else {
            lines.push(line.trim_end().to_string());
            line = tok;
        }
        // A token longer than the line on its own is cut by characters.
        while width(line.trim_end()) > max_w && line.chars().count() > 1 {
            let mut head = String::new();
            for ch in line.chars() {
                if width(&format!("{head}{ch}")) > max_w && !head.is_empty() {
                    break;
                }
                head.push(ch);
            }
            let rest = line[head.len()..].to_string();
            lines.push(head);
            line = rest;
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line.trim_end().to_string());
    }
    lines
}

fn paint_tooltip_table(c: &mut Chrome, cfg: &ChromeConfig, tip: &Tooltip, m: &Measurer, pad: f32) {
    let max_value = (m.px * 26.0).min((c.size.0 * 0.5).max(m.px * 8.0));
    let rows = tooltip_table_rows(&tip.text, max_value, |t| m.width(t));
    let gap = m.px;
    let label_w = rows.iter().map(|(l, _)| m.width(l)).fold(0.0, f32::max);
    let value_w = rows.iter().map(|(_, v)| m.width(v)).fold(0.0, f32::max);
    let line_h = m.line_height();
    let w = pad * 2.0 + label_w + gap + value_w;
    let h = pad * 2.0 + line_h * rows.len() as f32;
    let window = Band::at(0.0, 0.0, c.size.0, c.size.1);
    let (x, y) = tooltip_origin(tip.at, tip.anchor, (w, h), (window.w, window.h), pad);
    let panel = Band::at(x, y, w, h);
    fill(
        c,
        &Band::at(x + pad / 2.0, y + pad / 2.0, w, h),
        crate::look::SHADOW,
    );
    fill(c, &panel, cfg.surface_1);
    for (i, (label, value)) in rows.into_iter().enumerate() {
        let ly = panel.y + pad + line_h * i as f32 + (line_h - m.px) * 0.5;
        if !label.is_empty() {
            c.labels.push(Label {
                x: panel.x + pad,
                y: ly,
                text: label,
                color: cfg.text_muted,
                face: FaceId::UI,
                px: m.px,
            });
        }
        c.labels.push(Label {
            x: panel.x + pad + label_w + gap,
            y: ly,
            text: value,
            color: cfg.text_primary,
            face: FaceId::UI,
            px: m.px,
        });
    }
}

/// Draws the instrumentation overlay over the terminal area.
///
/// ## Why it is drawn **here** and not by the caller
///
/// The overlay is chrome: it needs the theme's roles, the font, and the monospace line
/// height, and a caller that had those would have to take three arguments and re-derive
/// the layout. And it is drawn over the **terminal** area and not in a band, because a band
/// would move the terminal — and a window that reports its own frame time must not change
/// what it is reporting by being measured.
///
/// ## `accent_muted`, and why not `surface_0`
///
/// A translucent-looking panel is not available: `Chrome` carries opaque colours only, so the
/// overlay paints **filled** bars in `accent_muted` behind each line and `text_on_accent`
/// on top. `accent_muted` is the same role the status strip's date chip uses, so it is
/// already a WCAG-checked surface for that text — reusing it means the overlay's own
/// contrast is the contrast the audit already proves.
pub(super) fn paint_overlay(
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    px: f32,
    lines: &[String],
    m: &Measurer,
) {
    if lines.is_empty() {
        return;
    }
    let pad = cfg.density.pad_px(1.0);
    let lh = px * 1.25;
    let width = lines
        .iter()
        .map(|line| m.width(line))
        .fold(0.0f32, f32::max)
        + pad * 2.0;
    let height = lh * lines.len() as f32 + pad * 2.0;
    // **Inside** the terminal, not over the window: the bands are the reference the
    // numbers are about, and an overlay that covered the status strip would be covering
    // the thing it is helping to read.
    let x = l.terminal.x + (l.terminal.w - width - pad * 2.0).max(0.0);
    let y = l.terminal.y + pad;
    fill(c, &Band::at(x, y, width, height), cfg.accent_muted);
    for (i, line) in lines.iter().enumerate() {
        c.labels.push(Label {
            x: x + pad,
            y: y + pad + lh * i as f32,
            text: line.clone(),
            color: cfg.text_on_accent,

            face: FaceId::UI,
            px: m.px,
        });
    }
}
