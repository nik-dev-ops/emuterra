use super::*;

/// The colour sheet's preferred square edge, in pixels (settings-input **T4**).
///
/// **Two hundred twenty-four**: eight steps of the chip's own twenty-pixel
/// sample, so the square reads as a grid of swatches at the scale every colour
/// in this window already shows — and it is a **preference**, not a bound:
/// [`colour_sheet_layout`] gives the square ground until the sheet fits the
/// band it was given, and a wider window may have all of it.
pub const SETTINGS_COLOUR_SQUARE_PX: f32 = crate::design::fixed::SETTINGS_COLOUR_SQUARE;

/// Measures the colour sheet inside `bounds` — the property page — centred on
/// it and **fitted to** it.
///
/// The vertical order is the design's — title, one muted description line, the
/// hue band, the square, the hex field, its help line, the foot — and every
/// distance is the density's, the token's or the grid's, the rule the page's
/// own measurement follows; the only constant is the square's preferred edge
/// ([`SETTINGS_COLOUR_SQUARE_PX`]), and the square is what gives when the band
/// is short. The **reset** label is the longest word the foot can carry (the
/// inherit sentence, and in Serbian longer than in English — the
/// "width fits content" is exactly this measurement), so the sheet is as wide
/// as its own foot needs.
pub(super) fn colour_sheet_layout(
    sheet: &RowColour,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    bounds: &Band,
) -> PageColourLayout {
    let tokens = crate::look::FormTokens::from(cfg);
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let gap = cfg.density.gap_px(cfg.spacing_unit);
    let row_h = widgets::row_height(m, cfg);
    let help_m = m.with_px(help_px(m));
    let title_m = m.with_px(title_px(m));
    let title_h = on_grid(title_m.line_height(), cfg);
    let line_h = on_grid(help_m.line_height(), cfg);
    // The hue band is the chip's own edge tall — one swatch-row of colour.
    let hue_h = on_grid(SETTINGS_SWATCH_SIZE * cfg.scale, cfg);
    let labels: [String; 3] = COLOUR_FOOT.map(|button| button.label(sheet.key));
    // The square wants its preferred edge; the sheet is at least as wide as its
    // foot, and never wider than the band it stands in.
    let preferred = on_grid(SETTINGS_COLOUR_SQUARE_PX * cfg.scale, cfg);
    let foot_w = foot_labels_width(&labels, m, cfg) + 2.0 * pad;
    let panel_w = preferred.max(foot_w).min(bounds.w.max(0.0));
    let inner_w = (panel_w - 2.0 * pad).max(0.0);
    let square_wanted = preferred.min(inner_w);
    // What is left of the band once everything but the square has taken its
    // line: title, description, hue, field, help, foot and the gaps and padding.
    let fixed = 2.0 * pad
        + title_h
        + gap
        + line_h
        + gap
        + hue_h
        + gap
        + row_h
        + gap
        + line_h
        + gap
        + tokens.button_h;
    let square_room = (bounds.h - fixed).max(0.0);
    let square = square_wanted.min(square_room);
    let square = square.max(0.0);
    let panel_h = (fixed + square).min(bounds.h.max(0.0));
    let panel = Band::at(
        bounds.x + centred((bounds.w - panel_w) * 0.5, cfg),
        bounds.y + centred((bounds.h - panel_h) * 0.5, cfg),
        panel_w,
        panel_h,
    );
    let inner_x = panel.x + pad;
    let mut y = panel.y + pad;
    let title = Band::at(inner_x, y, inner_w, title_h);
    y += title_h + gap;
    let description = Band::at(inner_x, y, inner_w, line_h);
    y += line_h + gap;
    let hue = Band::at(inner_x, y, inner_w, hue_h);
    y += hue_h + gap;
    // The square keeps its own edge and stands centred in the inner width.
    let edge = square_wanted.min(square).min(inner_w);
    let square_band = Band::at(
        inner_x + centred((inner_w - edge) * 0.5, cfg),
        y,
        edge,
        edge,
    );
    y += edge + gap;
    let mut hex = widgets::field(m, cfg, inner_w);
    shift_field(&mut hex, inner_x, y);
    y += row_h + gap;
    let help = Band::at(inner_x, y, inner_w, line_h);
    y += line_h + gap;
    let foot_inner = Band::at(
        inner_x,
        y.min(panel.y + panel.h - tokens.button_h),
        inner_w,
        tokens.button_h,
    );
    let foot = foot_button_bands(&foot_inner, tokens.button_h, m, cfg, &labels);
    PageColourLayout {
        panel,
        title,
        description,
        hue,
        square: square_band,
        hex,
        help,
        foot,
    }
}

/// The part of `band` that is inside `window`, on both axes.
pub(super) fn clip_band(band: &Band, window: &Band) -> Band {
    let x = band.x.max(window.x);
    let y = band.y.max(window.y);
    let right = (band.x + band.w).min(window.x + window.w);
    let bottom = (band.y + band.h).min(window.y + window.h);
    Band::at(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

/// The **one** label column of the visible section.
///
/// The widest label of the section's rows plus sixteen pixels, clamped to
/// [140, 300]. **One** column for the whole section — every group of it
/// puts its controls at the same x — because a section whose groups each
/// had their own column was the picture's defect.
pub fn section_label_column(groups: &[PageGroup], m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    let tokens = crate::look::FormTokens::from(cfg);
    let widest = groups
        .iter()
        .flat_map(|group| &group.rows)
        .filter(|row| row.widget != PageWidget::CheckBox)
        .map(|row| on_grid(m.width(&row.label), cfg))
        .fold(0.0, f32::max);
    (widest + tokens.label_col_gap).clamp(tokens.label_col_min, tokens.label_col_max)
}

/// The widest `Default: …` line the section's rows can print.
///
/// The line follows the Reset button, so the field's width is measured out of
/// what is left after it — and the line is **the section's widest**, so every
/// row's field stands at the same x whatever value that row restores.
pub fn section_default_line_width(
    groups: &[PageGroup],
    help_m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> f32 {
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| on_grid(help_m.width(&row.default_line()), cfg))
        .fold(0.0, f32::max)
}

/// The width the section's control area has, **less the Reset column and the
/// `Default:` line** that follow the controls.
///
/// Every row reserves the Reset's column whether it draws a Reset or not, so
/// the Reset and the `Default:` line after it always have somewhere to stand:
/// the field's width is measured out of what is left after them. `pad` and `gap`
/// are the page's own, which are the window's and not the denser rows'.
pub fn section_available_width(
    property_w: f32,
    row_h: f32,
    default_w: f32,
    pad: f32,
    gap: f32,
    cfg: &ChromeConfig,
) -> f32 {
    let reset_side = row_h.min(on_grid(cfg.small_icon_px, cfg) + 2.0 * pad);
    let lead = crate::look::FormTokens::from(cfg).button_gap;
    (property_w - (lead + reset_side) - gap - default_w).max(0.0)
}

/// The **one** field width of the visible section.
///
/// `clamp(available − label column, 280, 520)` — every text, number and
/// select field in the section is this wide, so the controls stand on one
/// straight edge.
pub fn section_field_width(available: f32, label_col: f32, cfg: &ChromeConfig) -> f32 {
    let tokens = crate::look::FormTokens::from(cfg);
    (available - label_col)
        .clamp(tokens.field_min_w, tokens.field_max_w)
        .max(0.0)
}

/// The columns one group's rows share: the label column, the control column
/// and the select width. Computed once per group so every row of the group lines
/// up on the same two edges.
#[derive(Debug, Clone, Copy)]
pub(super) struct GroupColumns {
    /// The inner left edge (the frame's padding in).
    pub(super) inner_x: f32,
    /// The inner width.
    pub(super) inner_w: f32,
    /// Where the label column ends and the controls start.
    pub(super) control_x: f32,
    /// The **one** field width of the section.
    pub(super) field_w: f32,
    /// The select's maximum room before the Reset column and its token gap.
    pub(super) combo_w: f32,
    /// Whether the control stands **under** its label instead of beside it.
    ///
    /// A narrow window has no room for the label column **and** the field's
    /// minimum width side by side, and a control that does not fit is a
    /// control that is **not drawn** — the row shows its label and nothing
    /// else, and the setting it names cannot be changed. So the field goes
    /// **under** the label, at the label's own x and as wide as the row
    /// allows.
    pub(super) stacked: bool,
    /// Whether the section's `Default: …` line does not fit **beside** the
    /// reset at the narrowest page width. A modified row then prints it on its
    /// own line under the control (the help line's place) instead of cutting
    /// it: facts are never cut.
    pub(super) default_under: bool,
}

impl GroupColumns {
    /// The label column's width.
    pub(super) fn label_w(&self) -> f32 {
        if self.stacked {
            self.inner_w
        } else {
            (self.control_x - self.inner_x).max(0.0)
        }
    }

    pub(super) fn right(&self) -> f32 {
        self.inner_x + self.inner_w
    }

    /// The room the control has, from its own left edge to the row's right.
    pub(super) fn control_room(&self) -> f32 {
        if self.stacked {
            self.inner_w
        } else {
            (self.right() - self.control_x).max(0.0)
        }
    }

    /// The room a select may use before the Reset column.
    pub(super) fn combo_room(&self) -> f32 {
        self.combo_w
    }

    /// Where the control stands.
    pub(super) fn control_x(&self) -> f32 {
        if self.stacked {
            self.inner_x
        } else {
            self.control_x
        }
    }
}

/// The widest of a combo's choices **as they are shown** (the catalogue's words
/// for the values, not the values).
pub(super) fn longest_label(row: &PageRow, m: &Measurer<'_>) -> String {
    row.choices
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|choice| crate::setting_labels::value_label(row.key, choice))
        .max_by(|a, b| m.width(a).total_cmp(&m.width(b)))
        .unwrap_or_else(|| row.shown_value())
}

/// The wider of a font select's two fixed words: its shown value and *Default*.
pub(super) fn font_longest(row: &PageRow, m: &Measurer<'_>) -> String {
    let shown = row.shown_value();
    let default = font_value_label(row.key, "", None);
    if m.width(&default) > m.width(&shown) {
        default
    } else {
        shown
    }
}

/// The height a list editor adds to its row: the lines past the first, each as
/// tall as the field's text. `0.0` for every other row.
pub(super) fn editor_extra(row: &PageRow, m: &Measurer<'_>, cfg: &ChromeConfig) -> f32 {
    match list_editor_height(row) {
        Some(lines) => (lines - 1) as f32 * widgets::field(m, cfg, 0.0).text.h,
        None => 0.0,
    }
}

/// The height of one row: its content lines and its **wrapped** description.
///
/// The description is wrapped, not cut, so a row's height depends on how many
/// lines its own words take — and the row below it moves down by that much.
#[allow(
    clippy::too_many_arguments,
    reason = "the row's height is the group's measured facts; a struct would only rename them for one call site"
)]
pub(super) fn row_height_for(
    row: &PageRow,
    cols: &GroupColumns,
    row_h: f32,
    line_h: f32,
    air: f32,
    m: &Measurer<'_>,
    help_m: &Measurer<'_>,
    cfg: &ChromeConfig,
    help_expanded: bool,
) -> f32 {
    let lines = if cols.stacked { 2.0 } else { 1.0 };
    // The description starts under the control: under the control's column for
    // a typed row, and under the label **word** for a check box — the same x
    // `row_layout` places it at, so the height reserved is the height drawn.
    let desc_x = match row.widget {
        PageWidget::CheckBox => {
            cols.inner_x + widgets::checkbox(m, cfg, false).box_band.w + cfg.units(1.0)
        }
        _ => cols.control_x(),
    };
    let doc_width = (cols.right() - desc_x).max(0.0);
    let doc_lines = doc_line_count(row, help_m, doc_width, help_expanded);
    lines * row_h
        + editor_extra(row, m, cfg)
        + label_extra(row, cols, m, cfg)
        + default_under_h(row, cols, line_h)
        + doc_lines as f32 * line_h
        + air
}

/// How many lines a row's label takes in the label column.
///
/// A label is a fact and is **wrapped**, never cut: a long one takes a second
/// line beside its control. A check box's word, a stacked row's label (it has
/// the whole row) and a short label take one.
pub(super) fn label_lines(
    row: &PageRow,
    cols: &GroupColumns,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> usize {
    if cols.stacked || row.widget == PageWidget::CheckBox {
        return 1;
    }
    let gap = cfg.density.gap_px(cfg.spacing_unit);
    let width = (cols.label_w() - 2.0 * gap).max(0.0);
    crate::chrome::wrap_row_text(m, &row.label, width)
        .len()
        .max(1)
}

/// The height the label's lines past the first add to the row.
pub(super) fn label_extra(
    row: &PageRow,
    cols: &GroupColumns,
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> f32 {
    (label_lines(row, cols, m, cfg) - 1) as f32 * on_grid(m.line_height(), cfg)
}

/// The height of the `Default: …` line a modified row prints **under** its
/// control when the line does not fit beside the reset; nothing otherwise.
pub(super) fn default_under_h(row: &PageRow, cols: &GroupColumns, line_h: f32) -> f32 {
    if cols.default_under && row.is_modified() {
        line_h
    } else {
        0.0
    }
}

/// How many lines a row's help takes.
///
/// **None** while the help is collapsed: the row is its label and its control,
/// and the sentence is the row's tooltip. A row whose words are a decision about
/// safety ([`help_always_shown`]) keeps them, and a row with a message keeps the
/// line the message stands on. Expanded, every row shows its whole sentence.
pub(super) fn doc_line_count(
    row: &PageRow,
    help_m: &Measurer<'_>,
    doc_width: f32,
    help_expanded: bool,
) -> usize {
    match row.doc {
        Some(doc) if help_expanded || help_always_shown(row.key) => {
            crate::chrome::wrap_row_text(help_m, doc, doc_width)
                .len()
                .max(1)
        }
        _ => usize::from(row.message.is_some()),
    }
}

/// Whether the row's help is shown with the help collapsed too.
///
/// What an outside program may do is not a thing to find in a tooltip.
pub fn help_always_shown(key: &str) -> bool {
    matches!(key, "ai.permission" | "ai.mcp.host_permission") || key.starts_with("ai.mcp.rules.")
}

/// One row inside its group's frame: the label, the control and its unit on the
/// upper line. The reset, the description, the message and the default are placed
/// by [`finish_second_line`] once the group's columns are known.
#[allow(
    clippy::too_many_arguments,
    reason = "the row's composition is the group's measured facts; a struct would only rename them for one call site"
)]
pub(super) fn row_layout(
    row: &PageRow,
    cols: &GroupColumns,
    y: f32,
    row_h: f32,
    line_h: f32,
    gap: f32,
    m: &Measurer<'_>,
    help_m: &Measurer<'_>,
    cfg: &ChromeConfig,
    help_expanded: bool,
) -> PageRowLayout {
    // A **stacked** row is **two** lines tall: the label on the first and the
    // control under it. A row whose control does not fit beside its label
    // would otherwise show the label and nothing else — a setting nobody can
    // change.
    let lines = if cols.stacked { 2.0 } else { 1.0 };
    let extra = editor_extra(row, m, cfg);
    let upper = Band::at(cols.inner_x, y, cols.inner_w, row_h * lines + extra);
    // The control's own band: the row's first line beside the label, or the
    // row's **second** line under it.
    let control_band = if cols.stacked {
        Band::at(cols.inner_x, y + row_h, cols.inner_w, row_h + extra)
    } else {
        upper
    };
    let (control, label, swatch, unit) =
        control_layout(row, cols, &upper, &control_band, row_h, gap, m, help_m, cfg);
    // The description is **wrapped**, not cut: it starts under the control and
    // takes as many lines as it needs.
    let desc_x = match control {
        PageControl::CheckBox(checkbox) => checkbox.word.x,
        _ => cols.control_x(),
    };
    let doc_width = (cols.right() - desc_x).max(0.0);
    let doc_lines = doc_line_count(row, help_m, doc_width, help_expanded);
    let under_h = default_under_h(row, cols, line_h);
    let lower = Band::at(
        desc_x,
        y + upper.h + label_extra(row, cols, m, cfg) + under_h,
        doc_width,
        line_h * doc_lines as f32,
    );
    let none = Band::at(upper.x + upper.w, upper.y, 0.0, 0.0);
    PageRowLayout {
        key: row.key,
        upper,
        lower,
        label,
        control,
        swatch,
        unit,
        doc: none,
        doc_lines,
        message: none,
        default: none,
        default_text: none,
        reset: none,
    }
}

/// Places the second line (the description and the message) and the default text
/// that follows the reset. `layout.reset` is already final.
pub(super) fn finish_second_line(
    layout: &mut PageRowLayout,
    row: &PageRow,
    cols: &GroupColumns,
    gap: f32,
    help_m: &Measurer<'_>,
    cfg: &ChromeConfig,
) {
    // The description sits **under the control row**, in the control's own
    // column; a checkbox's description starts under its label. A **stacked**
    // row's control stands under its label, so the description is under both.
    let desc_x = match layout.control {
        PageControl::CheckBox(checkbox) => checkbox.word.x,
        _ => cols.control_x(),
    };
    let right = cols.right();
    // The description is **wrapped**: the band's height is the lines the words
    // need, and the painter draws them one under the other.
    let lower = Band::at(
        desc_x,
        layout.lower.y,
        (right - desc_x).max(0.0),
        layout.lower.h,
    );
    layout.lower = lower;
    let doc_w = if row.message.is_some() {
        on_grid(((lower.w - gap).max(0.0)) * 0.5, cfg)
    } else {
        lower.w
    };
    layout.doc = Band::at(lower.x, lower.y, doc_w, lower.h);
    let message_x = (layout.doc.x + layout.doc.w + gap).min(right);
    layout.message = Band::at(message_x, lower.y, (right - message_x).max(0.0), lower.h);
    // `Default: …` follows the reset button on the **upper** line, and only a
    // modified row draws it: the reset and the value it restores are one thing.
    let after_reset = (layout.reset.x + layout.reset.w + gap).min(right);
    let room = (right - after_reset).max(0.0);
    let line_w = on_grid(help_m.width(&row.default_line()), cfg).min(room);
    if cols.default_under && row.is_modified() {
        // Under the control, where the help line stands: the whole width of
        // the description's column, so the line is never cut.
        let x = layout.lower.x;
        let h = on_grid(help_m.line_height(), cfg);
        let y = layout.lower.y - h;
        let w = (right - x).max(0.0);
        let line_w = on_grid(help_m.width(&row.default_line()), cfg).min(w);
        layout.default = Band::at(x, y, w, h);
        layout.default_text = Band::at(x, y, line_w, h);
        return;
    }
    layout.default = Band::at(after_reset, layout.upper.y, room, layout.upper.h);
    layout.default_text = Band::at(after_reset, layout.upper.y, line_w, layout.upper.h);
}

/// The control, the label and (for a number) its unit — plus a colour's swatch.
#[allow(
    clippy::too_many_arguments,
    reason = "the control's composition is the row's own measured facts (the row, the columns, the two bands and the metrics); a request struct would only rename them for one call site"
)]
pub(super) fn control_layout(
    row: &PageRow,
    cols: &GroupColumns,
    upper: &Band,
    control_band: &Band,
    row_h: f32,
    gap: f32,
    m: &Measurer<'_>,
    help_m: &Measurer<'_>,
    cfg: &ChromeConfig,
) -> (PageControl, Band, Band, Band) {
    let pad = cfg.density.pad_px(cfg.spacing_unit);
    let right = cols.right();
    let control_x = cols.control_x();
    let empty = |x: f32| Band::at(x, upper.y, 0.0, 0.0);
    match row.widget {
        PageWidget::CheckBox => {
            let mut checkbox = widgets::checkbox(m, cfg, row.value() == "true");
            let box_h = checkbox.box_band.h;
            let box_w = checkbox.box_band.w;
            let y = upper.y + centred(upper.h - box_h, cfg);
            let x = cols.inner_x;
            let label_x = x + box_w + cfg.units(1.0);
            let label_w = on_grid(m.width(&row.label), cfg).min((right - label_x).max(0.0));
            checkbox.label_x = label_x;
            checkbox.box_band = Band::at(x, y, box_w, box_h);
            let word = Band::at(label_x, upper.y, label_w, upper.h);
            let box_band = checkbox.box_band;
            let tick = if m.has_glyph('\u{2713}') {
                let w = m.width("\u{2713}").min(box_band.w);
                Some(Band::at(
                    box_band.x + (box_band.w - w) * 0.5,
                    box_band.y,
                    w,
                    box_band.h,
                ))
            } else {
                None
            };
            let inset = cfg.border_px.max(1.0);
            let tick_fill = Band::at(
                box_band.x + inset,
                box_band.y + inset,
                (box_band.w - 2.0 * inset).max(0.0),
                (box_band.h - 2.0 * inset).max(0.0),
            );
            (
                PageControl::CheckBox(PageCheckbox {
                    widget: checkbox,
                    word,
                    tick,
                    tick_fill,
                }),
                word,
                empty(x),
                empty(x),
            )
        }
        PageWidget::Combo | PageWidget::FontSelect => {
            let font_text;
            let (choices, longest): (&[&str], &str) = if row.widget == PageWidget::FontSelect {
                font_text = font_longest(row, m);
                (&["_"], font_text.as_str())
            } else {
                let choices = row.choices.as_deref().unwrap_or(&[]);
                font_text = longest_label(row, m);
                (choices, font_text.as_str())
            };
            let gap1 = cfg.units(1.0);
            let room = cols.combo_room();
            let mut combo = widgets::combo(m, cfg, longest, choices.len());
            if combo.well.w > room {
                let fitted =
                    m.ellipsize(longest, (room - 2.0 * pad - gap1 - combo.arrow.w).max(0.0));
                combo = widgets::combo(m, cfg, &fitted, choices.len());
            }
            // One select width for the whole section: the shared field
            // width, or the widest option when that is wider.
            let target = cols.field_w.max(combo.well.w).min(room);
            let grow = target - combo.well.w;
            combo.well.w = target;
            combo.arrow.x += grow;
            combo.list.w = target;
            shift_combo(&mut combo, control_x, control_band.y);
            let label = Band::at(
                cols.inner_x,
                upper.y,
                (cols.label_w() - 2.0 * gap).max(0.0),
                row_h,
            );
            (
                PageControl::Combo(combo),
                label,
                empty(control_x),
                empty(control_x),
            )
        }
        PageWidget::Field => {
            let kind = control_width::kind_for_key(row.key);
            let colour = is_colour_key(row.key);
            let unit_text = unit_label(row.key);
            let unit_w = unit_text
                .as_deref()
                .map(|text| on_grid(help_m.width(text), cfg))
                .unwrap_or(0.0);
            // A colour's **chip** is a **twenty pixel** square, **centred** on
            // the field and **eight pixels** to its left: a chip as tall as
            // the field's own padding reads as a colour washed over the row,
            // and a chip glued to the field reads as part of it.
            let swatch_side = SETTINGS_SWATCH_SIZE * cfg.scale;
            let swatch_gap = SETTINGS_SWATCH_GAP * cfg.scale;
            let swatch_w = if colour {
                swatch_side + swatch_gap
            } else {
                0.0
            };
            let unit_room = if unit_w > 0.0 { unit_w + gap } else { 0.0 };
            let room = floor_grid(cols.control_room() - swatch_w - unit_room, cfg);
            // The **one** field width of the section: every text, number and
            // select field is `clamp(available − label column, 280, 520)` wide,
            // so the controls stand on one straight edge.
            //
            // The number is short **whether it has a unit or not**: *Connection
            // attempts* and *Keepalive retries* counted the units they had none,
            // and so took the whole field width while every other number on the
            // page stayed short — one page, two widths for one kind of value.
            let short_number = kind == control_width::ControlKind::Number;
            let request = if colour {
                m.width("0") * crate::design::fixed::COLOUR_FIELD_DIGITS + 2.0 * pad
            } else if short_number {
                control_width::field_width(m, kind, cfg)
            } else {
                cols.field_w
            };
            // A field is **never** dropped: when the room is too small for the
            // shared width the field takes what there is, and a stacked row's
            // field is as wide as the row allows.
            let width = request.min(room).max(0.0);
            let mut field = widgets::field(m, cfg, width);
            let field_x = control_x + swatch_w;
            // A list editor is as tall as its lines: the row's height already
            // holds them (`editor_extra`).
            let extra = editor_extra(row, m, cfg);
            field.well.h += extra;
            field.text.h += extra;
            shift_field(&mut field, field_x, control_band.y);
            let swatch = if colour {
                // The chip is **centred** on the field's own plate.
                Band::at(
                    control_x,
                    field.well.y + (field.well.h - swatch_side) * 0.5,
                    swatch_side,
                    swatch_side,
                )
            } else {
                empty(control_x)
            };
            // The unit stands **after** the field, and it is drawn only when
            // it fits inside the row: a row too narrow for the field **and**
            // the unit shows the field and no unit, and a unit that ran past
            // the row's edge was a band outside the row (Minor 10).
            let unit_x = field.well.x + field.well.w + gap;
            let unit = if unit_w > 0.0 && unit_x + unit_w <= right {
                Band::at(unit_x, control_band.y, unit_w, control_band.h)
            } else {
                empty(right)
            };
            let label = Band::at(
                cols.inner_x,
                upper.y,
                (cols.label_w() - 2.0 * gap).max(0.0),
                row_h,
            );
            (PageControl::Field(field), label, swatch, unit)
        }
    }
}

/// Moves a field and its text box by `(dx, dy)`.
pub(super) fn shift_field(field: &mut widgets::Field, dx: f32, dy: f32) {
    shift_band(&mut field.well, dx, dy);
    shift_band(&mut field.text, dx, dy);
}

/// Moves a combo's four bands by `(dx, dy)`.
pub(super) fn shift_combo(combo: &mut widgets::Combo, dx: f32, dy: f32) {
    shift_band(&mut combo.well, dx, dy);
    shift_band(&mut combo.label, dx, dy);
    shift_band(&mut combo.arrow, dx, dy);
    shift_band(&mut combo.list, dx, dy);
}

pub(super) fn shift_band(band: &mut Band, dx: f32, dy: f32) {
    band.x += dx;
    band.y += dy;
}
