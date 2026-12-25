//! The session tree's own icons — **colour** and **size**.
//!
//! "Folder and server icons are small and hard to tell apart; make them different and a
//! bit bigger."
//!
//! Three claims, and each is a sentence the window cannot satisfy by accident:
//!
//! * a **folder** row and a **host** row do not wear the same colour, and the three
//!   kinds of row that are neither (a local shell, a serial device) keep the grey they
//!   always had;
//! * both colours reach **3:1** (WCAG 1.4.11, non-text) on **every fill a tree row is
//!   drawn on** — the sidebar's own background, the hovered row's plate and the selected
//!   row's plate — in **every** shipped theme, because an icon that reads until the
//!   pointer arrives is the opposite of what a hover is for;
//! * the tree's icon is the tree's **own** setting (`ui.tree_icon_px`, 18 px by
//!   default), it is bigger than the 16 px it used to borrow from the tabs and fields,
//!   and it is still never taller than the row it is drawn in.

use emuterra_session::design::Density;
use emuterra_session::themes::Role;
use emuterra_session::Settings;
use emuterra_ui::chrome::{ChromeConfig, Measurer};
use emuterra_ui::icons::{icon_for_key, manifest, IconId};
use emuterra_ui::look::{contrast_ratio, FormTokens};
use emuterra_ui::type_scale::on_grid;
use emuterra_ui::widgets::tree;

/// The face the window draws its chrome with.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

fn face() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("the bundled Inter loads")
}

/// The chrome at the schema's defaults, in one density and one theme.
fn config(density: Density, theme: &str) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.density", density.as_str())
        .expect("the schema accepts a density");
    settings
        .set("ui.theme", theme)
        .expect("the schema accepts the theme");
    ChromeConfig::from_settings(&settings)
}

/// The tint a use wears, by use name.
fn tint_of(use_name: &'static str) -> Option<Role> {
    manifest()
        .get(IconId(use_name))
        .unwrap_or_else(|| panic!("the manifest has the use {use_name}"))
        .tint
}

/// **A folder row and a host row are told apart by colour**, and the tree's keys are
/// what ask for those pictures.
///
/// The defect was that `folder`, `folder_open` and `host` all wore `icon-grey`: three
/// rows in one column, three grey outline pictures, and a person reading a tree of
/// folders and hosts by shape alone. The rows' **keys** are checked as well as the
/// uses, because a manifest that coloured a use nobody asks for would pass the first
/// half of this test and leave the tree grey.
#[test]
fn a_folder_row_and_a_host_row_do_not_wear_the_same_colour() {
    // The uses themselves.
    assert_eq!(tint_of("folder"), Some(Role::IconAmber), "folder");
    assert_eq!(tint_of("folder_open"), Some(Role::IconAmber), "folder_open");
    assert_eq!(tint_of("host"), Some(Role::IconBlue), "host");
    // The rows that are neither keep the grey they always had.
    assert_eq!(tint_of("local"), Some(Role::IconGrey), "local");
    assert_eq!(tint_of("serial"), Some(Role::IconGrey), "serial");
    // The selected Files row's folder is the selected label's own colour and is not
    // part of this change.
    assert_eq!(
        tint_of("folder_selected"),
        Some(Role::TextOnAccent),
        "folder_selected"
    );

    // And the tree's own keys ask for those uses.
    for (key, wanted) in [
        ("row.folder", "folder"),
        ("row.folder-open", "folder_open"),
        ("row.session", "host"),
        ("row.local", "local"),
        ("row.serial", "serial"),
    ] {
        let id = icon_for_key(key).unwrap_or_else(|| panic!("the table has the key {key}"));
        assert_eq!(id, IconId(wanted), "the key {key} asks for another use");
    }
}

/// **Both colours reach 3:1 on every fill a tree row is drawn on, in every theme.**
///
/// ## Why three fills and not one
///
/// A tree row is drawn on the sidebar's own background (`surface_1`) at rest, on the
/// hovered row's plate (`row_hover_fill`, the mix of `surface_1` and `surface_3`) under
/// the pointer and on the selected row's plate (`btn2_fill`, which is `surface_3`). An
/// icon that passes on the first and fails on the other two is legible until the
/// pointer arrives or the row is selected — the two moments a person is looking at the
/// row most closely.
///
/// ## Why 3:1
///
/// WCAG 1.4.11 Non-text Contrast: an icon that carries meaning beside a text label is
/// a graphical object, and 3:1 is the component level the themes already use for the
/// border and the focus ring.
#[test]
fn the_tree_icons_reach_3_to_1_on_every_fill_a_tree_row_is_drawn_on() {
    let mut checked = 0;
    let mut findings: Vec<String> = Vec::new();
    for theme in [
        "emuterra-dark",
        "emuterra-light",
        "emuterra-classic",
        "solarized",
        "dracula",
        "one-dark",
    ] {
        let cfg = config(Density::Comfortable, theme);
        let tokens = FormTokens::from(&cfg);
        let fills = [
            ("the sidebar's background", cfg.surface_1),
            ("the hovered row's plate", tokens.row_hover_fill),
            ("the selected row's plate", tokens.btn2_fill),
        ];
        for (role, name) in [
            (Role::IconAmber, "icon-amber"),
            (Role::IconBlue, "icon-blue"),
        ] {
            let icon = match role {
                Role::IconAmber => cfg.icon_amber,
                _ => cfg.icon_blue,
            };
            for (fill_name, fill) in fills {
                checked += 1;
                let ratio = contrast_ratio(icon, fill);
                if ratio < 3.0 {
                    findings.push(format!(
                        "{theme}: {name} on {fill_name} is {ratio:.2}:1, and a tree icon needs \
                         3:1 (WCAG 1.4.11)"
                    ));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "{} of {checked} tree-icon pairs miss 3:1:\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

/// **The tree's icon is the tree's own setting, and it is never taller than its row.**
///
/// `ui.tree_icon_px` is 18 px by default — bigger than the 16 px the tree used to
/// borrow from the tabs and the fields — and the box is the schema's edge on the
/// grid, clamped to the row, exactly as it was when the number came from
/// `ui.small_icon_px`. The **badge** side is the same clamp without the grid step
/// ([`emuterra_ui::chrome::tree_picture_side`]), which is the split `tests/widgets.rs`
/// already documents.
#[test]
fn the_tree_icon_is_the_tree_s_own_setting_and_never_taller_than_its_row() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density, "emuterra-dark");
        let m = Measurer::new(&face, cfg.font_px);
        let row = cfg.tree_row_height;
        let widget = tree(&m, &cfg, row);

        // The setting is the tree's own, and it is bigger than the 16 px it borrowed.
        assert_eq!(
            cfg.tree_icon_px, 18.0,
            "{density:?}: ui.tree_icon_px is not 18 px at the shipped defaults"
        );
        assert!(
            cfg.tree_icon_px > cfg.small_icon_px,
            "{density:?}: the tree's icon ({}) is not bigger than the tabs' and fields' ({})",
            cfg.tree_icon_px,
            cfg.small_icon_px
        );

        // The box: the schema's edge on the grid, clamped to the row.
        assert_eq!(
            widget.icon.w,
            on_grid(cfg.tree_icon_px, &cfg).min(row),
            "{density:?}: the icon's box is not the smaller of ui.tree_icon_px (on the grid) \
             and the row"
        );
        assert!(
            widget.icon.w <= widget.row_h,
            "{density:?}: a {} px icon in a {} px row",
            widget.icon.w,
            widget.row_h
        );
        // The badge's side is the same clamp without the grid step.
        assert_eq!(
            emuterra_ui::chrome::tree_picture_side(&cfg, row),
            cfg.tree_icon_px.min(row),
            "{density:?}: the badge's side is not ui.tree_icon_px clamped to the row"
        );
    }

    // A person who sets the key moves the picture: 32 px is the schema's maximum, and
    // in the comfortable density (a 20 px row) it is clamped to the row rather than
    // painted over the neighbours.
    let mut settings = Settings::default();
    settings
        .set("ui.tree_icon_px", "32")
        .expect("the schema accepts 32 px");
    let cfg = ChromeConfig::from_settings(&settings);
    let m = Measurer::new(&face, cfg.font_px);
    let widget = tree(&m, &cfg, cfg.tree_row_height);
    assert_eq!(
        cfg.tree_icon_px, 32.0,
        "the setting did not reach the chrome"
    );
    assert_eq!(
        widget.icon.w, cfg.tree_row_height,
        "a 32 px icon in a {} px row is not clamped to the row",
        cfg.tree_row_height
    );
}
