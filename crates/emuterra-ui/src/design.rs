//! The design system's **token table** — one table.
//!
//! Spec.
//!
//! ## Why this file exists
//!
//! Because the window had **no** table. Every painter that wanted "the height of a control" or "the
//! radius of a field" wrote a number at its call site, and the numbers were *close* to one another
//! rather than equal to one another: three button heights, two radii, four gaps.
//!
//! ## The table
//!
//! | token | value |
//! |---|---|
//! | spacing grid | 4 px; steps 4 / 8 / 12 / 16 / 24 / 32 |
//! | radius | 4 px controls; 8 px dialogs, panels, menus |
//! | control height | 32 px (dense toolbars 26 px) |
//! | text | body 14/20 px; secondary 12/16 px; section title 14 px semibold; panel title 20/28 px semibold; page title 20 px semibold |
//! | layout | section gap 24; content padding 24 (pages 32); footer 64 (72 for a one-line confirm); label column 168 to 240; nav 208 wide with 36 px items; info bar padding 12/12; expander 48 px |
//!
//! The terminal chrome (tab strip, menus, status strip) keeps its own metrics, and
//! `ci/form-tokens.tsv` keeps the old values as `native-metric` rows only for the five that
//! changed.
//! | colours | `surface-0`, `surface-1`, `surface-2`, `inset`, `border`, `fg`, `fg-muted`, `accent`, `accent-muted`, `ok`, `warn`, `danger` |
//!
//! ## The colours are the **theme's own roles**, renamed
//!
//! The table names **no new hues**. The window's [`ChromeConfig`] already carries every one of them
//! under its own name, so [`Colour`] is a **rename** and not a new set of values:
//!
//! | the table | the window's role |
//! |---|---|
//! | `surface-0` | `surface_0` |
//! | `surface-1` | `surface_1` |
//! | `surface-2` | `surface_2` |
//! | `inset` | `sunken` |
//! | `border` | `border` |
//! | `fg` | `text_primary` |
//! | `fg-muted` | `text_muted` |
//! | `accent` | `accent` |
//! | `accent-muted` | `accent_muted` |
//! | `ok` | `success` |
//! | `warn` | `warning` |
//! | `danger` | `danger` |
//!
//! ## The sizes are **logical pixels**, scaled by the interface's scale
//!
//! Every size here is multiplied by [`ChromeConfig::scale`], so a window at
//! 150 % draws a 42 px control and the table's numbers stay the logical ones a
//! person reads.
//!
//! ## The table is checked
//!
//! `crates/emuterra-ui/tests/design_tokens.rs` checks the window against the
//! token table in `ci/form-tokens.tsv`, so the two cannot drift apart.

use crate::chrome::ChromeConfig;

/// The **spacing grid** — 4 px, and the five steps the design uses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spacing {
    /// 4 px — the grid itself, and the gap inside a control.
    pub xs: f32,
    /// 8 px — the gap between two controls, and between a section title and its body.
    pub sm: f32,
    /// 12 px — the gap between two **groups**, and a foot's padding.
    pub md: f32,
    /// 16 px — a body's padding, and the gap between a label and its field.
    pub lg: f32,
    /// 24 px — the gap between two **sections**.
    pub xl: f32,
    /// 32 px — a page's own padding.
    pub xxl: f32,
}

/// The **corner radii** — 4 px for a control, 8 px for a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Radius {
    /// 4 px — buttons, fields, selects, check boxes (never more than the
    /// window's own `ui.corner_radius`, so square corners stay square).
    pub control: f32,
    /// 8 px — dialogs, panels, menus.
    pub frame: f32,
}

/// The **type sizes**, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeSize {
    /// 14 px — the body: a field's value, a table's cell, a row's label.
    pub body: f32,
    /// 20 px — the body's line height.
    pub body_line: f32,
    /// 12 px — the secondary text: a help line, a column's header, a muted value.
    pub secondary: f32,
    /// 16 px — the secondary text's line height.
    pub secondary_line: f32,
    /// 14 px — a section title, in the **strong** face.
    pub section: f32,
    /// 20 px — a panel's title, in the strong face.
    pub dialog_title: f32,
    /// 28 px — the panel title's line height.
    pub dialog_title_line: f32,
    /// 20 px — a page's title, in the strong face.
    pub page_title: f32,
}

/// The **layout metrics** of a panel, a dialog window and a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    /// 24 px — the gap between two sections of a body.
    pub section_gap: f32,
    /// 24 px — a window body's padding.
    pub content_pad: f32,
    /// 32 px — a tab page's padding.
    pub page_pad: f32,
    /// 64 px — a footer band.
    pub footer_h: f32,
    /// 72 px — the footer of a one-line confirmation.
    pub footer_h_confirm: f32,
    /// 168 px — the label column.
    pub label_col: f32,
    /// 240 px — the widest the label column grows to.
    pub label_col_max: f32,
    /// 12 px — the gap between a label and its control.
    pub label_gap: f32,
    /// 12 px — the gap between two rows.
    pub row_gap: f32,
    /// 96 px — a button's narrowest width.
    pub button_min_w: f32,
    /// 20 px — a button's horizontal padding.
    pub button_pad: f32,
    /// 64 px — the narrowest width of a **compact** inline action button.
    pub inline_button_min_w: f32,
    /// 12 px — the horizontal padding of a compact inline action button.
    pub inline_button_pad: f32,
    /// 208 px — the left navigation's width.
    pub nav_w: f32,
    /// 36 px — one navigation item.
    pub nav_item_h: f32,
    /// 12 px — an info bar's vertical padding.
    pub infobar_pad_v: f32,
    /// 16 px — an info bar's horizontal padding.
    pub infobar_pad_h: f32,
    /// 48 px — an expander's header.
    pub expander_h: f32,
    /// 96 px — a short field (a number with a unit) and the narrowest value box.
    pub short_field_w: f32,
    /// 6 px — the air before a group's heading and under a section rule.
    pub group_lead: f32,
}

/// Sizes that are **not** scaled by the interface (they were literals in the
/// panel painters, and the painters that use them have no config in
/// hand: the tag chips, the list frame, the scrollbar floor). One home, named.
pub mod fixed {
    /// A panel's narrowest width at 96 dpi.
    pub const PANEL_MIN_W: f32 = 400.0;
    /// A form panel's widest width at 96 dpi.
    pub const PANEL_MAX_W: f32 = 640.0;
    /// The width from which host-picker choices use two columns, at 96 dpi.
    pub const PANEL_TWO_COLUMN_W: f32 = 560.0;
    /// A table panel's widest width at 96 dpi.
    pub const PANEL_TABLE_MAX_W: f32 = 1000.0;
    /// Gap between a tag chip's remove cross and the next input.
    pub const TAG_REMOVE_GAP: f32 = 8.0;
    /// A tag chip's remove cross width.
    pub const TAG_REMOVE_W: f32 = 20.0;
    /// A tag chip's text padding.
    pub const TAG_CHIP_PAD: f32 = 12.0;
    /// The gap between two tag chips, and a chip's left text inset.
    pub const TAG_CHIP_GAP: f32 = 6.0;
    /// The remove cross's left inset.
    pub const TAG_REMOVE_INSET: f32 = 4.0;
    /// The chip band's vertical inset (top and bottom each half of it).
    pub const TAG_CHIP_V_INSET: f32 = 4.0;
    /// The caret bar's vertical inset in a tags field.
    pub const TAG_CARET_V_INSET: f32 = 4.0;
    /// The caret bar's total vertical shrink.
    pub const TAG_CARET_SHRINK: f32 = 8.0;
    /// The narrowest a table's last column (comment, path) is squeezed to
    /// before the facts in the columns before it are scaled down.
    pub const TABLE_LAST_FLOOR: f32 = 96.0;
    /// The height a layout is probed at to learn a content's whole height.
    pub const LAYOUT_PROBE_H: f32 = 4096.0;
    /// The rows a list or a multi-line field keeps when a window is squeezed.
    pub const MIN_SHRUNK_ROWS: f32 = 3.0;
    /// The severity icon of an info bar.
    pub const INFOBAR_ICON: f32 = 16.0;
    /// The width of an info bar's icon cell (16 px glyph, 8 px gap).
    pub const INFOBAR_ICON_W: f32 = 24.0;
    /// The height of a step indicator: the dots, the line, the labels.
    pub const STEPS_H: f32 = 56.0;
    /// A step indicator's dot.
    pub const STEP_DOT: f32 = 16.0;
    /// The smallest info bar mark and expander chevron.
    pub const MIN_MARK: f32 = 4.0;
    /// The smallest expander chevron.
    pub const MIN_CHEVRON: f32 = 6.0;
    /// The marker of a selected list row.
    pub const LIST_MARKER: f32 = 3.0;
    /// A list frame's inset.
    pub const LIST_FRAME_INSET: f32 = 0.0;
    /// A list item's inset.
    pub const LIST_INSET: f32 = 12.0;
    /// A list scrollbar thumb's shortest length.
    pub const LIST_THUMB_MIN: f32 = 16.0;
    /// A list scrollbar's thinnest width.
    pub const LIST_BAR_MIN_W: f32 = 4.0;
    /// The gap between two lines of buttons.
    pub const BUTTON_LINE_GAP: f32 = 8.0;
    /// The gap between a label and its value inside a row.
    pub const VALUE_GAP: f32 = 12.0;
    /// A field's narrowest width, in ems.
    pub const FIELD_MIN_EM: f32 = 16.0;
    /// The Settings side menu's narrowest width.
    pub const SETTINGS_SIDE_MENU_MIN_W: f32 = 180.0;
    /// The Settings side menu's widest width.
    pub const SETTINGS_SIDE_MENU_MAX_W: f32 = 260.0;
    /// Below this page width the side menu shows icons only.
    pub const SETTINGS_SIDE_MENU_ICON_BELOW_W: f32 = 700.0;
    /// The narrowest content column of the Settings page.
    pub const SETTINGS_CONTENT_MIN_W: f32 = 260.0;
    /// A colour swatch's side.
    pub const SETTINGS_SWATCH_SIZE: f32 = 20.0;
    /// The gap beside a colour swatch.
    pub const SETTINGS_SWATCH_GAP: f32 = 8.0;
    /// The air above a heading on the Settings page.
    pub const SETTINGS_HEADING_AIR: f32 = 8.0;
    /// The air between two rows on the Settings page.
    pub const SETTINGS_ROW_AIR: f32 = 4.0;
    /// The air under a row whose help is open, before the next row.
    pub const SETTINGS_HELP_AIR: f32 = 12.0;
    /// The colour picker's square ground.
    pub const SETTINGS_COLOUR_SQUARE: f32 = 224.0;
    /// The digits a colour value's field asks room for.
    pub const COLOUR_FIELD_DIGITS: f32 = 9.0;
    /// The digits a path field asks room for.
    pub const PATH_FIELD_CHARS: f32 = 52.0;
}

/// The **colour roles** — the theme's own, renamed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colour {
    /// The window's own background.
    pub surface_0: [f32; 4],
    /// A panel's background.
    pub surface_1: [f32; 4],
    /// A raised surface: a hovered row, a secondary button.
    pub surface_2: [f32; 4],
    /// A field's background — the **inset** colour.
    pub inset: [f32; 4],
    /// A control's border.
    pub border: [f32; 4],
    /// The body's text.
    pub fg: [f32; 4],
    /// The secondary text.
    pub fg_muted: [f32; 4],
    /// The accent — the primary button's fill, the focus ring.
    pub accent: [f32; 4],
    /// The muted accent — a selected row's fill.
    pub accent_muted: [f32; 4],
    /// The **ok** status — a connected session.
    pub ok: [f32; 4],
    /// The **warn** status — a degraded session.
    pub warn: [f32; 4],
    /// The **danger** status — a destructive action.
    pub danger: [f32; 4],
}

/// The **token table** — the whole of spec the design in one value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesignTokens {
    /// The spacing grid.
    pub spacing: Spacing,
    /// The corner radii.
    pub radius: Radius,
    /// The layout metrics.
    pub metrics: Metrics,
    /// A control's height — 32 px.
    pub control_h: f32,
    /// A **dense** control's height — 26 px, for a toolbar.
    pub dense_control_h: f32,
    /// The type sizes.
    pub type_size: TypeSize,
    /// The colour roles.
    pub colour: Colour,
}

impl DesignTokens {
    /// The table, from the window's own chrome.
    pub fn from(cfg: &ChromeConfig) -> Self {
        let s = cfg.scale;
        Self {
            spacing: Spacing {
                xs: 4.0 * s,
                sm: 8.0 * s,
                md: 12.0 * s,
                lg: 16.0 * s,
                xl: 24.0 * s,
                xxl: 32.0 * s,
            },
            radius: Radius {
                // The control's radius is 4 px, and never more than the
                // **window's own** radius setting (`ui.corner_radius`), so a
                // person who wants square corners still has them.
                control: (4.0 * s).min(cfg.corner_radius),
                frame: 8.0 * s,
            },
            metrics: Metrics {
                section_gap: 24.0 * s,
                content_pad: 24.0 * s,
                page_pad: 32.0 * s,
                footer_h: 64.0 * s,
                footer_h_confirm: 72.0 * s,
                label_col: 168.0 * s,
                label_col_max: 240.0 * s,
                label_gap: 12.0 * s,
                row_gap: 12.0 * s,
                button_min_w: 96.0 * s,
                button_pad: 20.0 * s,
                inline_button_min_w: 64.0 * s,
                inline_button_pad: 12.0 * s,
                nav_w: 208.0 * s,
                nav_item_h: 36.0 * s,
                infobar_pad_v: 12.0 * s,
                infobar_pad_h: 12.0 * s,
                expander_h: 48.0 * s,
                short_field_w: 96.0 * s,
                group_lead: 6.0 * s,
            },
            control_h: 32.0 * s,
            dense_control_h: 26.0 * s,
            type_size: TypeSize {
                body: 14.0 * s,
                body_line: 20.0 * s,
                secondary: 12.0 * s,
                secondary_line: 16.0 * s,
                section: 14.0 * s,
                dialog_title: 20.0 * s,
                dialog_title_line: 28.0 * s,
                page_title: 20.0 * s,
            },
            colour: Colour {
                surface_0: cfg.surface_0,
                surface_1: cfg.surface_1,
                surface_2: cfg.surface_2,
                inset: cfg.sunken,
                border: cfg.border,
                fg: cfg.text_primary,
                fg_muted: cfg.text_muted,
                accent: cfg.accent,
                accent_muted: cfg.accent_muted,
                ok: cfg.success,
                warn: cfg.warning,
                danger: cfg.danger,
            },
        }
    }
}

/// The token table of a window's chrome — the short form of
/// [`DesignTokens::from`].
pub fn tokens(cfg: &ChromeConfig) -> DesignTokens {
    DesignTokens::from(cfg)
}
