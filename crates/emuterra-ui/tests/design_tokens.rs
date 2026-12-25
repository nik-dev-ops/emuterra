//! The **unified design system's** token table and its four button variants.
//!
//! Spec.
//!
//! ## What this file holds
//!
//! * the **token table** — one table: the spacing grid, the
//!   radii, the control height, the type sizes and the colour roles, and the
//!   token table file (`ci/form-tokens.tsv`) the window is checked
//!   against;
//! * the **four button variants** — and that there are exactly four, because a
//!   fifth is a variant the design system does not have;
//! * the **foot's order** — the Windows one, primary first.

use emuterra_session::Settings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::design::DesignTokens;
use emuterra_ui::look::{self, FormTokens, Interaction};
use emuterra_ui::modal::{ButtonRole, ModalButton};

fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// The **token table** holds the design numbers.
#[test]
fn the_token_table_holds_the_design_numbers() {
    let cfg = chrome_config();
    let tokens = DesignTokens::from(&cfg);

    // The **spacing grid** — 4 px, and the five steps the design uses.
    assert_eq!(tokens.spacing.xs, 4.0, "the grid's own step");
    assert_eq!(tokens.spacing.sm, 8.0, "the gap between two controls");
    assert_eq!(tokens.spacing.md, 12.0, "a foot's padding");
    assert_eq!(tokens.spacing.lg, 16.0, "a body's padding");
    assert_eq!(tokens.spacing.xl, 24.0, "the gap between two sections");
    assert_eq!(tokens.spacing.xxl, 32.0, "a page's padding");

    // The **radii** — 4 px for a control, 8 px for a frame.
    assert_eq!(tokens.radius.control, 4.0, "a control's radius");
    assert_eq!(tokens.radius.frame, 8.0, "a dialog's radius");

    // The **control height** — 32 px, and 26 px for a dense toolbar.
    assert_eq!(tokens.control_h, 32.0, "a control's height");
    assert_eq!(tokens.dense_control_h, 26.0, "a dense control's height");

    // The **type sizes**.
    assert_eq!(tokens.type_size.body, 14.0, "the body");
    assert_eq!(tokens.type_size.secondary, 12.0, "the secondary text");
    assert_eq!(tokens.type_size.section, 14.0, "a section title");
    assert_eq!(tokens.type_size.dialog_title, 20.0, "a dialog's title");
    assert_eq!(tokens.type_size.page_title, 20.0, "a page's title");
}

/// The **colours** are the theme's own roles — renamed, and no new hue.
#[test]
fn the_token_tables_colours_are_the_themes_own_roles() {
    let cfg = chrome_config();
    let tokens = DesignTokens::from(&cfg);
    assert_eq!(tokens.colour.surface_0, cfg.surface_0, "surface-0");
    assert_eq!(tokens.colour.surface_1, cfg.surface_1, "surface-1");
    assert_eq!(tokens.colour.surface_2, cfg.surface_2, "surface-2");
    assert_eq!(tokens.colour.inset, cfg.sunken, "inset");
    assert_eq!(tokens.colour.border, cfg.border, "border");
    assert_eq!(tokens.colour.fg, cfg.text_primary, "fg");
    assert_eq!(tokens.colour.fg_muted, cfg.text_muted, "fg-muted");
    assert_eq!(tokens.colour.accent, cfg.accent, "accent");
    assert_eq!(tokens.colour.accent_muted, cfg.accent_muted, "accent-muted");
    assert_eq!(tokens.colour.ok, cfg.success, "ok");
    assert_eq!(tokens.colour.warn, cfg.warning, "warn");
    assert_eq!(tokens.colour.danger, cfg.danger, "danger");
}

/// The table is **scaled** with the interface — a window at 150 % draws the
/// same picture, larger.
#[test]
fn the_token_table_scales_with_the_interface() {
    let mut settings = Settings::default();
    settings
        .set("ui.ui_scale", "1.5")
        .expect("the scale is a number");
    let cfg = ChromeConfig::from_settings(&settings);
    let tokens = DesignTokens::from(&cfg);
    assert_eq!(tokens.control_h, 48.0, "32 px at 150 %");
    assert_eq!(tokens.spacing.lg, 24.0, "16 px at 150 %");
}

/// There are **exactly four** button variants.
#[test]
fn only_the_four_button_variants_exist() {
    assert_eq!(
        ButtonRole::ALL.len(),
        4,
        "the design system has four variants: primary, secondary, ghost, danger — {:?}",
        ButtonRole::ALL
    );
    for role in [
        ButtonRole::Primary,
        ButtonRole::Secondary,
        ButtonRole::Ghost,
        ButtonRole::Danger,
    ] {
        assert!(
            ButtonRole::ALL.contains(&role),
            "{role:?} is not among the variants"
        );
    }
}

/// The **ghost** button has no fill and no border until the pointer is on it.
#[test]
fn a_ghost_button_has_no_plate_until_the_pointer_is_on_it() {
    let cfg = chrome_config();
    let tokens = FormTokens::from(&cfg);
    let rest = look::button_look(ButtonRole::Ghost, Interaction::Rest, &tokens);
    assert!(rest.fill.is_none(), "a ghost button has no fill at rest");
    assert!(
        rest.border.is_none(),
        "a ghost button has no border at rest"
    );
    let hover = look::button_look(ButtonRole::Ghost, Interaction::Hover, &tokens);
    assert!(
        hover.fill.is_some(),
        "a ghost button shows a plate under the pointer"
    );
}

/// The **danger** button is a secondary with danger-coloured text — the filled
/// danger belongs to the primary of a destructive confirm alone.
#[test]
fn a_danger_button_is_a_secondary_with_danger_text() {
    let cfg = chrome_config();
    let tokens = FormTokens::from(&cfg);
    let danger = look::button_look(ButtonRole::Danger, Interaction::Rest, &tokens);
    let secondary = look::button_look(ButtonRole::Secondary, Interaction::Rest, &tokens);
    assert_eq!(
        danger.fill, secondary.fill,
        "a danger button wears the secondary's plate"
    );
    assert_eq!(danger.text, tokens.danger_label, "in the danger colour");

    // The **filled** danger is the destructive primary's own look.
    let filled = look::danger_filled_look(Interaction::Rest, &tokens);
    assert_eq!(filled.fill, Some(tokens.danger_fill), "the danger fill");
}

/// The **foot** paints the primary **first** — the Windows order.
#[test]
fn the_foot_paints_the_primary_action_first() {
    let buttons = vec![
        ModalButton::new("cancel", "Cancel"),
        ModalButton::new("apply", "Apply"),
        ModalButton::new("ok", "OK").primary(),
    ];
    let order = emuterra_ui::modal::button_paint_order(&buttons);
    let painted: Vec<&str> = order.iter().map(|i| buttons[*i].key.as_str()).collect();
    assert_eq!(
        painted,
        vec!["ok", "apply", "cancel"],
        "the Windows order is primary, then the ordinary buttons"
    );
}

/// The **plain danger** button stands away from the action the panel
/// exists for, before Cancel (the far right changes nothing) — and the **destructive primary** stands where the primary
/// stands.
#[test]
fn the_danger_button_stands_away_from_the_primary() {
    let buttons = vec![
        ModalButton::new("cancel", "Cancel"),
        ModalButton::new("delete", "Delete").danger(),
        ModalButton::new("connect", "Connect").primary(),
    ];
    let order = emuterra_ui::modal::button_paint_order(&buttons);
    let painted: Vec<&str> = order.iter().map(|i| buttons[*i].key.as_str()).collect();
    assert_eq!(
        painted,
        vec!["connect", "delete", "cancel"],
        "a destructive command stands apart from the primary and the far right is Cancel"
    );

    // The **destructive primary** is the action of a destructive confirm, and
    // it stands where the action stands.
    let buttons = vec![
        ModalButton::new("delete", "Delete").destructive_primary(),
        ModalButton::new("cancel", "Cancel"),
    ];
    let order = emuterra_ui::modal::button_paint_order(&buttons);
    let painted: Vec<&str> = order.iter().map(|i| buttons[*i].key.as_str()).collect();
    assert_eq!(
        painted,
        vec!["delete", "cancel"],
        "the destructive primary is the action of the confirm"
    );
}

/// The **Settings page's** foot reads OK · Cancel · Apply.
#[test]
fn the_settings_page_foot_reads_ok_cancel_apply() {
    use emuterra_ui::settings_page::{PageButton, PAGE_BUTTONS};
    assert_eq!(
        PAGE_BUTTONS,
        [PageButton::Ok, PageButton::Cancel, PageButton::Apply],
        "the Windows order: the action first"
    );
}

/// The **token table file** holds the table's metrics, and the window's own
/// values are the table's.
///
/// The window is checked against its own token table.
#[test]
fn the_shared_contract_holds_the_token_tables_metrics() {
    let cfg = chrome_config();
    let tokens = DesignTokens::from(&cfg);
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ci/form-tokens.tsv");
    let source = std::fs::read_to_string(path).expect("the shared token contract");
    let mut checked = 0;
    for line in source.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut columns = line.split('\t');
        let kind = columns.next().unwrap_or_default();
        let name = columns.next().unwrap_or_default();
        let expected = columns.next().unwrap_or_default();
        // `native-metric` rows are the window's own values; `metric` rows are
        // the general ones.
        if kind != "metric" && kind != "native-metric" {
            continue;
        }
        let actual = match name {
            "spacing-xs" => tokens.spacing.xs,
            "spacing-sm" => tokens.spacing.sm,
            "spacing-md" => tokens.spacing.md,
            "spacing-lg" => tokens.spacing.lg,
            "spacing-xl" => tokens.spacing.xl,
            "radius-control" => tokens.radius.control,
            "radius-frame" => tokens.radius.frame,
            "control-height" => tokens.control_h,
            "control-height-dense" => tokens.dense_control_h,
            "text-body" => tokens.type_size.body,
            "text-secondary" => tokens.type_size.secondary,
            "text-section" => tokens.type_size.section,
            "text-dialog-title" => tokens.type_size.dialog_title,
            "text-page-title" => tokens.type_size.page_title,
            other => panic!("the contract names a metric the window has no answer for: {other}"),
        };
        let expected: f32 = expected
            .parse()
            .unwrap_or_else(|_| panic!("the metric {name} is not a number: {expected}"));
        assert_eq!(
            actual, expected,
            "the window's {name} is {actual} and the token table says {expected}"
        );
        checked += 1;
    }
    assert!(
        checked >= 14,
        "the contract holds only {checked} of the table's metrics"
    );
}
