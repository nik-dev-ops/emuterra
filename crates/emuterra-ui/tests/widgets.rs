//! Seven widgets, one **content** row metric, and **every** distance a whole number of
//! `ui.spacing_unit`. The claims, and why a picture cannot make them:
//!
//! * a row is the **panels'** rule — `ceil(line) + 2 × the density's padding`, on the grid —
//!   so it is 32 / 24 / 24 px for comfortable, compact and dense, and the **text room** (the
//!   row minus the padding on both sides) is 16 px in all three: a denser row is less air
//!   around the same text, not more room in it;
//! * A row is never shorter than the line it draws, and it grows with the type.
//! * a checkbox is a square whose side is the text's line, a field and a combo are sunken
//!   wells with the density's padding, a group box's legend stands in a gap in its top edge,
//!   a list view's columns are measured one by one, a tree's marks are squares under a row
//!   height that is the caller's, and a status cell's groove is one unit wide under the
//!   strip's own height;
//! * nothing is a constant: the same widgets are asked at a **second grid** and a **second
//!   type size**, where every literal a hand-written `4` or `16` would disagree.
//!
//! Every widget is asked in **all three densities**, because the density is the setting that
//! moves the padding and the row height, and a widget measured at the comfortable density is
//! the case a constant would survive.

use emuterra_session::design::Density;
use emuterra_session::Settings;
use emuterra_ui::chrome::{Band, ChromeConfig, Measurer};
use emuterra_ui::look::Edge;
use emuterra_ui::type_scale::on_grid;
use emuterra_ui::widgets::{
    checkbox, combo, field, group_box, list_view, row_height, status_cell, tree, Column,
};

/// The face the window draws its chrome with.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// The area a group box is asked to frame in the tests below.
const BODY: Band = Band {
    x: 40.0,
    y: 20.0,
    w: 320.0,
    h: 120.0,
};

fn face() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("the bundled Inter loads")
}

/// The chrome in one density, everything else at the schema's defaults.
fn config(density: Density) -> ChromeConfig {
    config_in(density, None, None)
}

/// The chrome in one density at the schema's type size, or at `font_pt`.
fn config_at(density: Density, font_pt: f32) -> ChromeConfig {
    config_in(density, Some(font_pt), None)
}

/// The chrome in one density, at a type size and a spacing grid of the test's choosing.
fn config_in(density: Density, font_pt: Option<f32>, unit: Option<f32>) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.density", density.as_str())
        .expect("the schema accepts a density");
    if let Some(pt) = font_pt {
        settings
            .set("ui.chrome_font_pt", &pt.to_string())
            .expect("the schema accepts a type size");
    }
    if let Some(unit) = unit {
        settings
            .set("ui.spacing_unit", &unit.to_string())
            .expect("the schema accepts a spacing grid");
    }
    ChromeConfig::from_settings(&settings)
}

/// Whether `value` is a whole number of the config's spacing units.
///
/// Independent of the module under test on purpose: it divides and compares, so a band that
/// the code only *believes* is on the grid cannot agree with it.
fn on_the_grid(value: f32, cfg: &ChromeConfig) -> bool {
    let units = value / cfg.spacing_unit;
    (units - units.round()).abs() < 1e-3
}

/// Every value handed in is a whole number of `ui.spacing_unit`.
fn assert_on_the_grid(what: &str, values: &[f32], cfg: &ChromeConfig) {
    for value in values {
        assert!(
            on_the_grid(*value, cfg),
            "{what} is {value} px, which is {} units of {} px — not a whole number",
            value / cfg.spacing_unit,
            cfg.spacing_unit
        );
    }
}

/// `value` rounded **up** to a `unit` px grid, written out here so an expectation is never
/// the function the module rounds with.
fn grid_up(value: f32, unit: f32) -> f32 {
    (value / unit).ceil() * unit
}

/// `value` rounded **down** to a `unit` px grid, for the same reason.
fn grid_down(value: f32, unit: f32) -> f32 {
    (value / unit).floor() * unit
}

/// The row is the **panels'** rule: the line, the padding on both sides, on the grid.
///
/// The **text room** is the row minus the padding on both sides, and it is the **same 16 px
/// in every density**: a denser row has less air around the same text. The density's own
/// ladder (`Density::row_px`, 5 / 4 / 3 units) scales the schema's *heights* — the tree's 20
/// / 16 / 12 — and is a different fact.
#[test]
fn a_row_is_the_measured_line_and_the_density_s_padding() {
    let face = face();
    let mut rows = Vec::new();
    let mut rooms = Vec::new();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let unit = cfg.spacing_unit;
        let pad = cfg.density.pad_px(unit);
        // The rule, computed here without the function under test.
        let expected = grid_up(m.line_height().ceil() + 2.0 * pad, unit);
        let row = row_height(&m, &cfg);
        assert_eq!(
            row,
            expected,
            "the {density} row is {row} px, not `ceil(line) + 2 x padding` on the grid ({expected} px)"
        );
        assert_eq!(
            row,
            emuterra_ui::type_scale::row_height(&m, &cfg),
            "the {density} row is not the panels' row"
        );
        rows.push(row);
        rooms.push(row - 2.0 * pad);
    }
    assert_eq!(
        rows,
        [32.0, 24.0, 24.0],
        "the three densities are not 32 / 24 / 24 px"
    );
    assert_eq!(
        rooms,
        [16.0, 16.0, 16.0],
        "the text room is not 16 px in every density — a denser row has less air, not less text"
    );
}

/// A row is never shorter than the text it draws, and every row is on the grid.
///
/// The second half — the grid — is what keeps a panel built out of rows on the rhythm of
/// the bands around it.
#[test]
fn a_row_is_never_shorter_than_its_text_and_always_on_the_grid() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        for font_px in [cfg.font_px, cfg.font_px * 1.5] {
            let m = Measurer::new(&face, font_px);
            let row = row_height(&m, &cfg);
            assert_on_the_grid(&format!("a {density} row at {font_px} px"), &[row], &cfg);
            assert!(
                row >= m.line_height(),
                "a {density} row at {font_px} px is {row} px for a {} px line — the row \
                 clips its own text",
                m.line_height()
            );
        }
    }
}

/// A bigger type makes a taller row, in every density.
///
/// The row is measured, so `ui.chrome_font_pt` moves it. A row built from a constant would
/// stay put while the text grew into it.
#[test]
fn a_bigger_type_makes_a_taller_row() {
    let face = face();
    for density in Density::ALL {
        let small = config(density);
        let large = config_at(density, 13.0);
        assert!(
            large.font_px > small.font_px,
            "the fixture did not raise the type: {} against {}",
            large.font_px,
            small.font_px
        );
        let small_row = row_height(&Measurer::new(&face, small.font_px), &small);
        let large_row = row_height(&Measurer::new(&face, large.font_px), &large);
        assert!(
            large_row > small_row,
            "a {density} row is {small_row} px at {} px of type and {large_row} px at {} px",
            small.font_px,
            large.font_px
        );
    }
}

/// A checkbox is a square whose side is the text's line, and its label is one gap away.
#[test]
fn a_checkbox_is_a_square_with_its_label_one_gap_to_its_right() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let line = m.line_height();
        for state in [false, true] {
            let box_widget = checkbox(&m, &cfg, state);
            assert_eq!(box_widget.checked, state);
            assert_eq!(box_widget.edge, Edge::Sunken, "a checkbox's box is a well");
            assert_eq!(
                box_widget.box_band.w, box_widget.box_band.h,
                "a {density} checkbox is {} x {} — not a square",
                box_widget.box_band.w, box_widget.box_band.h
            );
            assert_eq!(
                box_widget.box_band.w,
                on_grid(line, &cfg),
                "a {density} checkbox is not the line's height on the grid"
            );
            assert!(
                box_widget.box_band.w >= line,
                "a {density} box of {} px cannot hold a {line} px line",
                box_widget.box_band.w
            );
            assert_eq!(
                box_widget.label_x,
                box_widget.box_band.x + box_widget.box_band.w + cfg.spacing_unit,
                "the label does not start one spacing unit past the box"
            );
            assert_on_the_grid(
                "a checkbox",
                &[
                    box_widget.box_band.x,
                    box_widget.box_band.y,
                    box_widget.box_band.w,
                    box_widget.box_band.h,
                    box_widget.label_x,
                ],
                &cfg,
            );
        }
    }
}

/// A field is a **sunken** well, and its text sits inside it with the density's padding.
#[test]
fn a_field_is_a_sunken_well_with_its_text_inset_by_the_padding() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let pad = cfg.density.pad_px(cfg.spacing_unit);
        // A width off the grid, so a field that returned it unchanged would be caught.
        let asked = 137.0;
        let well = field(&m, &cfg, asked);
        assert_eq!(well.edge, Edge::Sunken, "a field is a well, not a plate");
        assert_eq!(
            well.well.w,
            grid_up(asked, cfg.spacing_unit),
            "a {density} field asked for {asked} px is {} px wide, not the request on the grid",
            well.well.w
        );
        assert_eq!(well.well.h, row_height(&m, &cfg), "a field is one row tall");
        assert_eq!(well.text.x, well.well.x + pad, "the text is not padded");
        assert_eq!(well.text.y, well.well.y + pad, "the text is not padded");
        assert_eq!(well.text.w, well.well.w - 2.0 * pad);
        assert_eq!(well.text.h, well.well.h - 2.0 * pad);
        assert_eq!(
            well.text.h, 16.0,
            "a {density} field's text room is {} px, not the row's 16",
            well.text.h
        );
        assert!(
            well.text.h >= m.line_height(),
            "a {density} field's text box is {} px for a {} px line",
            well.text.h,
            m.line_height()
        );
        assert_on_the_grid(
            "a field",
            &[
                well.well.x,
                well.well.y,
                well.well.w,
                well.well.h,
                well.text.x,
                well.text.y,
                well.text.w,
                well.text.h,
            ],
            &cfg,
        );
    }
}

/// A combo is a **sunken** well with an arrow at its right end, and its list below.
#[test]
fn a_combo_is_a_sunken_well_with_an_arrow_at_its_right_end() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let pad = cfg.density.pad_px(cfg.spacing_unit);
        let row = row_height(&m, &cfg);
        let picker = combo(&m, &cfg, "UTF-8", 7);
        assert_eq!(picker.edge, Edge::Sunken, "a combo's well is sunken");
        assert_eq!(picker.well.h, row);
        assert_eq!(
            picker.arrow.w, picker.arrow.h,
            "the arrow's box is not a square"
        );
        assert_eq!(
            picker.arrow.x + picker.arrow.w + pad,
            picker.well.x + picker.well.w,
            "the arrow is not at the well's right end, inset by the padding"
        );
        assert!(
            picker.label.x > picker.well.x,
            "the label is not inside the well"
        );
        assert!(
            picker.label.x + picker.label.w <= picker.arrow.x,
            "the label runs under the arrow"
        );
        assert_eq!(
            picker.label.h,
            row - 2.0 * pad,
            "the label's box is not the well's inside"
        );
        assert_eq!(
            picker.well.w,
            pad + picker.label.w + cfg.spacing_unit + picker.arrow.w + pad,
            "the well is not its label, its gap, its arrow and the padding"
        );
        assert_eq!(picker.list.y, picker.well.y + picker.well.h);
        assert_eq!(picker.list.w, picker.well.w);
        assert_eq!(picker.list.h, 7.0 * row, "the list is not seven rows tall");
        assert_on_the_grid(
            "a combo",
            &[
                picker.well.x,
                picker.well.y,
                picker.well.w,
                picker.well.h,
                picker.label.x,
                picker.label.y,
                picker.label.w,
                picker.label.h,
                picker.arrow.x,
                picker.arrow.y,
                picker.arrow.w,
                picker.arrow.h,
                picker.list.w,
                picker.list.h,
            ],
            &cfg,
        );
    }
}

/// A group box's legend stands in a **gap** in its top edge, one unit wider each side.
#[test]
fn a_group_box_holds_its_legend_in_a_gap_in_its_top_edge() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let unit = cfg.spacing_unit;
        for legend in ["Properties", "Network and proxy"] {
            let group = group_box(&m, &cfg, legend, &BODY);
            assert_eq!(group.edge, Edge::Etched, "a group box's frame is etched");
            assert_eq!(group.frame, BODY, "the frame is not the body it was given");
            assert!(
                group.legend.w >= m.width(legend),
                "the legend's band is narrower than the legend"
            );
            assert_eq!(
                group.gap.w,
                group.legend.w + 2.0 * unit,
                "the gap is not one unit wider than the legend on each side"
            );
            assert!(
                group.gap.w > group.legend.w,
                "the gap is not wider than the legend it holds"
            );
            assert_eq!(
                group.gap.x,
                group.legend.x - unit,
                "the gap does not start one unit left of the legend"
            );
            assert_eq!(
                group.gap.y, group.frame.y,
                "the gap is not in the frame's top edge"
            );
            assert_eq!(
                group.gap.h, cfg.border_px,
                "the gap is not the width of the top line"
            );
            assert!(
                group.legend.x >= group.frame.x
                    && group.legend.x + group.legend.w <= group.frame.x + group.frame.w,
                "the legend does not stand inside the frame"
            );
            assert_on_the_grid(
                "a group box",
                &[
                    group.frame.x,
                    group.frame.y,
                    group.frame.w,
                    group.frame.h,
                    group.legend.x,
                    group.legend.y,
                    group.legend.w,
                    group.legend.h,
                    group.gap.x,
                    group.gap.y,
                    group.gap.w,
                ],
                &cfg,
            );
        }
        // A longer legend widens the hole: the width is the legend's, not a constant.
        let short = group_box(&m, &cfg, "A", &BODY);
        let long = group_box(&m, &cfg, "A much longer legend", &BODY);
        assert!(
            long.gap.w > short.gap.w,
            "the gap is a constant: {} px for both legends",
            short.gap.w
        );
    }
}

/// A list view's columns are **each measured**, and the selection is a whole row.
#[test]
fn a_list_view_measures_its_columns_and_selects_a_whole_row() {
    let face = face();
    let columns = [
        Column {
            header: std::borrow::Cow::Borrowed("N"),
            cells: vec!["a"]
                .into_iter()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
        },
        Column {
            header: std::borrow::Cow::Borrowed("State"),
            cells: vec!["connected", "reconnecting"]
                .into_iter()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
        },
    ];
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let pad = cfg.density.pad_px(cfg.spacing_unit);
        let row = row_height(&m, &cfg);
        let list = list_view(&m, &cfg, &columns);
        assert_eq!(list.row_h, row);
        assert_eq!(list.header.h, row, "the header is not one row tall");
        assert_eq!(list.columns.len(), columns.len());

        // Each column is its own widest text — header or cell — plus the padding, and
        // never so wide as one more whole unit than that.
        for (index, column) in columns.iter().enumerate() {
            let widest = column
                .cells
                .iter()
                .chain(std::iter::once(&column.header))
                .map(|text| m.width(text))
                .fold(0.0_f32, f32::max);
            let band = list.columns[index];
            assert!(
                band.w >= widest + 2.0 * pad,
                "column {index} is {} px for a {widest} px text and {pad} px of padding",
                band.w
            );
            assert!(
                band.w < widest + 2.0 * pad + cfg.spacing_unit,
                "column {index} is {} px for a {widest} px text — more than a unit wider",
                band.w
            );
            assert_eq!(band.h, row, "a column is not one row tall");
            assert_eq!(
                band.y, list.header.y,
                "a column's band is not the header's row"
            );
        }
        assert_ne!(
            list.columns[0].w, list.columns[1].w,
            "the columns share one width instead of being measured one by one"
        );

        // The columns tile the header: no gap, no overlap, and the header's width is
        // their sum.
        assert_eq!(list.columns[0].x, list.header.x);
        assert_eq!(
            list.columns[1].x,
            list.columns[0].x + list.columns[0].w,
            "the second column does not start where the first ends"
        );
        assert_eq!(
            list.header.w,
            list.columns[0].w + list.columns[1].w,
            "the header is not the columns' width"
        );

        // The selection is the **whole row**: the same band as the row, as wide as the panel
        // it is drawn in, whatever column the click was in.
        let drawn = 420.0;
        for index in 0..3 {
            let line = list.row(index, drawn);
            assert_eq!(list.selection(index, drawn), line);
            assert_eq!(
                list.selection(index, drawn).w,
                drawn,
                "the selection does not span the row it is drawn in"
            );
            assert_eq!(list.selection(index, drawn).h, row);
            assert!(
                list.selection(index, drawn).w > list.columns[1].x + list.columns[1].w,
                "the selection stops at the columns instead of spanning the panel"
            );
            assert_eq!(
                line.y,
                list.header.y + list.header.h + row * index as f32,
                "row {index} is not stacked below the header"
            );
        }
        // A width the caller has off the grid is snapped down into it.
        assert_eq!(
            list.row(0, 323.5).w,
            grid_down(323.5, cfg.spacing_unit),
            "the row's width is not snapped to the grid"
        );
        assert_on_the_grid(
            "a list view",
            &[
                list.header.x,
                list.header.y,
                list.header.w,
                list.header.h,
                list.row(0, 323.5).y,
                list.row(2, 323.5).y,
                list.row(0, 323.5).w,
                list.columns[0].w,
                list.columns[1].x,
                list.columns[1].w,
            ],
            &cfg,
        );
    }
}

/// A tree's marks are squares under the row height it is **given**, and the selection is
/// the **whole** row.
#[test]
fn a_tree_s_marks_are_squares_and_its_selection_is_the_whole_row() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let line = m.line_height();
        // The tree's rows are the schema's own: `ui.tree_row_height` through the density's
        // ladder, 20 / 16 / 12 px at the shipped defaults — not the content row.
        let row = cfg.tree_row_height;
        let tree_widget = tree(&m, &cfg, row);
        assert_eq!(
            tree_widget.row_h, row,
            "the tree's row is not the height it was given"
        );
        assert_ne!(
            tree_widget.row_h,
            row_height(&m, &cfg),
            "the tree's row is the content row, which does not fit the strip"
        );
        assert_eq!(
            tree_widget.twisty.w, tree_widget.twisty.h,
            "the twisty's band is not a square"
        );
        assert_eq!(
            tree_widget.twisty.w,
            on_grid(line, &cfg).min(row),
            "the twisty is not the smaller of the line and the row, on the grid"
        );
        assert!(
            tree_widget.twisty.w <= row,
            "a {density} twisty of {} px stands taller than its {row} px row",
            tree_widget.twisty.w
        );
        assert_eq!(
            tree_widget.icon.w, tree_widget.icon.h,
            "the icon's band is not a square"
        );
        assert_eq!(
            tree_widget.icon.x,
            tree_widget.twisty.x + tree_widget.twisty.w + cfg.spacing_unit,
            "the icon does not follow the twisty by one spacing unit"
        );
        assert_eq!(
            tree_widget.label_x,
            tree_widget.icon.x + tree_widget.icon.w + cfg.spacing_unit,
            "the label does not follow the icon by one spacing unit"
        );

        let width = 320.0;
        assert_eq!(
            tree_widget.selection(width),
            tree_widget.row(width),
            "the selection is not the row"
        );
        assert_eq!(
            tree_widget.selection(width).w,
            width,
            "the selection does not span the row's whole width"
        );
        assert_eq!(tree_widget.selection(width).h, row);
        assert!(
            tree_widget.label_x < width,
            "the row's marks do not fit in a {width} px sidebar"
        );
        // A sidebar width off the grid is snapped down into it.
        assert_eq!(
            tree_widget.row(323.5).w,
            grid_down(323.5, cfg.spacing_unit),
            "the row's width is not snapped to the grid"
        );
        assert_on_the_grid(
            "a tree",
            &[
                tree_widget.twisty.x,
                tree_widget.twisty.y,
                tree_widget.twisty.w,
                tree_widget.twisty.h,
                tree_widget.icon.x,
                tree_widget.icon.w,
                tree_widget.label_x,
                tree_widget.row_h,
                tree_widget.row(323.5).w,
            ],
            &cfg,
        );
    }
}

/// A tree's **icon** is the smaller of `ui.tree_icon_px` (on the grid) and the row.
///
/// `ui.tree_icon_px` is 18 px and the dense tree's row is 12 (`ui.tree_row_height` run
/// through the density's ladder), so a vocabulary that took the schema's icon as the box
/// reported an 18 px icon for a 12 px row: a picture taller than the row it belongs to,
/// painted over its neighbours because pictures are drawn after every rectangle — and the
/// number F3–F5 would measure their own rows from.
///
/// ## The rule is `on_grid(tree_icon_px).min(row)`, and the helper's equality has a scope
///
/// `chrome::tree_picture_side` — the number the badges read — is `tree_icon_px.min(row_h)`:
/// the same clamp **without** the grid step. The two numbers therefore agree only while the
/// schema's icon is already on the grid (`ui.spacing_unit` accepts 2–16, and the shipped
/// grid of 4 lifts the 18 px default to a 20 px box). The equality below is asserted only
/// there, and the 5 px grid case at the end pins the vocabulary's own rule where the two
/// names part company.
#[test]
fn a_tree_s_icon_is_never_taller_than_its_row() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let row = cfg.tree_row_height;
        let tree_widget = tree(&m, &cfg, row);
        assert_eq!(
            tree_widget.icon.w, tree_widget.icon.h,
            "the icon's band is not a square"
        );
        assert!(
            tree_widget.icon.w <= tree_widget.row_h,
            "{density:?}: a {} px icon in a {} px row",
            tree_widget.icon.w,
            tree_widget.row_h
        );
        assert_eq!(
            tree_widget.icon.w,
            on_grid(cfg.tree_icon_px, &cfg).min(row),
            "{density:?}: the icon is not the smaller of `ui.tree_icon_px` and the row"
        );
        // The helper's number is this one only while the icon is already on the grid.
        if on_grid(cfg.tree_icon_px, &cfg) == cfg.tree_icon_px {
            assert_eq!(
                tree_widget.icon.w,
                emuterra_ui::chrome::tree_picture_side(&cfg, row),
                "{density:?}: on a grid the icon is already on, the vocabulary and the \
                 painter's helper disagree about the icon's side"
            );
        }
    }
    // The dense row is the one where the clamp binds, so a test that never reaches it
    // would pass on the defect.
    let cfg = config(Density::Dense);
    let m = Measurer::new(&face, cfg.font_px);
    let tree_widget = tree(&m, &cfg, cfg.tree_row_height);
    assert!(
        cfg.tree_row_height < on_grid(cfg.tree_icon_px, &cfg),
        "the dense row ({} px) does not bind a {} px icon, so this case proves nothing",
        cfg.tree_row_height,
        on_grid(cfg.tree_icon_px, &cfg)
    );
    assert_eq!(
        tree_widget.icon.w, cfg.tree_row_height,
        "the dense icon is not the row"
    );
    // A grid the schema's icon is not on: the box steps up to the grid and the clamp still
    // holds. This is where `tree_picture_side` answers 18 and the box is 20, which is why
    // the equality above is scoped to a grid the icon is already on.
    let cfg = config_in(Density::Comfortable, None, Some(5.0));
    let m = Measurer::new(&face, cfg.font_px);
    let off = tree(&m, &cfg, cfg.tree_row_height);
    assert_eq!(
        on_grid(cfg.tree_icon_px, &cfg),
        20.0,
        "an 18 px icon on a 5 px grid is a 20 px box"
    );
    assert_eq!(
        off.icon.w, 20.0,
        "the vocabulary did not step the icon's box up to the 5 px grid"
    );
    assert!(
        off.icon.w <= off.row_h,
        "a 20 px icon in a {} px row",
        off.row_h
    );
}

/// A status cell's groove is **one spacing unit** wide, and it is sunken.
#[test]
fn a_status_cell_s_groove_is_one_unit_wide_and_sunken() {
    let face = face();
    for density in Density::ALL {
        let cfg = config(density);
        let m = Measurer::new(&face, cfg.font_px);
        let pad = cfg.density.pad_px(cfg.spacing_unit);
        // The strip's height is the schema's own: `ui.status_bar_height` is 20 px.
        let strip = cfg.status_bar_height;
        let cell = status_cell(&m, &cfg, "SSH", strip);
        assert_eq!(cell.edge, Edge::Sunken, "the groove is not a groove");
        assert_eq!(
            cell.band.h, strip,
            "the cell is not the height the strip gave it"
        );
        assert_ne!(
            cell.band.h,
            row_height(&m, &cfg),
            "the cell is the content row, which does not fit the strip"
        );
        assert!(
            cell.band.h >= m.line_height(),
            "the {strip} px strip is shorter than the {} px line",
            m.line_height()
        );
        assert_eq!(
            cell.groove.w, cfg.spacing_unit,
            "the groove is {} px, not one spacing unit",
            cell.groove.w
        );
        assert_eq!(
            cell.groove.x + cell.groove.w,
            cell.band.x + cell.band.w,
            "the groove is not at the cell's trailing edge"
        );
        assert_eq!(
            cell.groove.h, cell.band.h,
            "the groove is not the cell's height"
        );
        assert_eq!(cell.text.x, cell.band.x + pad, "the text is not padded");
        assert_eq!(
            cell.text.y, cell.band.y,
            "the text is not given the cell's whole height"
        );
        assert_eq!(cell.text.h, cell.band.h);
        assert_eq!(
            cell.text.x + cell.text.w + pad,
            cell.groove.x,
            "the text does not stop one padding short of the groove"
        );
        assert_on_the_grid(
            "a status cell",
            &[
                cell.band.x,
                cell.band.y,
                cell.band.w,
                cell.band.h,
                cell.text.x,
                cell.text.y,
                cell.text.h,
                cell.groove.x,
                cell.groove.w,
                cell.groove.h,
            ],
            &cfg,
        );
        // A strip height off the grid — the interface's zoom makes one — is snapped down
        // into the cell, so the cell stays inside its strip.
        let zoomed = status_cell(&m, &cfg, "SSH", 26.6);
        assert_eq!(
            zoomed.band.h,
            grid_down(26.6, cfg.spacing_unit),
            "an off-grid strip height is not snapped down into the cell"
        );
    }
}

/// Every distance follows `ui.spacing_unit` — not the `4` it usually is.
///
/// At the shipped `ui.spacing_unit = 4` a hand-written `4` and `cfg.units(1.0)` are the same
/// number, so every assertion above would still pass with a literal in the module. A grid of
/// **6** separates them: a gap is 6 px and not 4, the padding is 12 and not 8, and a row is a
/// whole number of 6s. This is the test a constant distance fails.
#[test]
fn every_distance_follows_the_spacing_unit_and_not_a_four() {
    let face = face();
    let cfg = config_in(Density::Comfortable, None, Some(6.0));
    assert_eq!(cfg.spacing_unit, 6.0, "the fixture did not widen the grid");
    let m = Measurer::new(&face, cfg.font_px);
    let unit = cfg.spacing_unit;
    let pad = cfg.density.pad_px(unit);

    let row = row_height(&m, &cfg);
    assert_on_the_grid("a row at a 6 px grid", &[row], &cfg);

    let box_widget = checkbox(&m, &cfg, true);
    assert_eq!(box_widget.label_x, box_widget.box_band.w + unit);

    let tree_widget = tree(&m, &cfg, cfg.tree_row_height);
    assert_eq!(tree_widget.icon.x, tree_widget.twisty.w + unit);
    assert_eq!(
        tree_widget.label_x,
        tree_widget.icon.x + tree_widget.icon.w + unit
    );

    let cell = status_cell(&m, &cfg, "SSH", cfg.status_bar_height);
    assert_eq!(cell.groove.w, unit, "the groove is not one unit of six");
    assert_eq!(
        cell.band.h,
        grid_down(cfg.status_bar_height, unit),
        "the cell is not the strip's height on the six px grid"
    );

    let group = group_box(&m, &cfg, "Properties", &BODY);
    assert_eq!(group.gap.w, group.legend.w + 2.0 * unit);
    assert_eq!(
        group.legend.x,
        group.frame.x + 2.0 * unit,
        "the legend is not indented by two units"
    );

    let picked = combo(&m, &cfg, "UTF-8", 3);
    assert_eq!(
        picked.well.w,
        2.0 * pad + picked.label.w + unit + picked.arrow.w,
        "the combo's well is not its label, its arrow and the grid"
    );

    let list = list_view(
        &m,
        &cfg,
        &[Column {
            header: std::borrow::Cow::Borrowed("N"),
            cells: vec!["a"]
                .into_iter()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
        }],
    );
    let widest = m.width("N").max(m.width("a"));
    assert_eq!(list.columns[0].w, on_grid(widest, &cfg) + 2.0 * pad);
    assert_eq!(list.header.h, row);

    let well = field(&m, &cfg, 137.0);
    assert_eq!(well.text.x, well.well.x + pad, "the field is not padded");
    assert_eq!(
        well.well.w,
        on_grid(137.0, &cfg),
        "the field's width is not on the six px grid"
    );
}

/// The marks and the combo's label are **measured**, at any grid and any type size.
///
/// The test a hand-written `16.0` fails: the checkbox's box, the combo's arrow, the tree's
/// twisty and the label's width are asked for directly at **two grids** and **two type
/// sizes**, so their expectations are four different numbers and no literal can match them
/// all.
#[test]
fn the_mark_and_the_label_are_measured_at_any_grid_and_type() {
    let face = face();
    let mut marks = Vec::new();
    for (unit, font_pt) in [(4.0, 9.0), (6.0, 9.0), (4.0, 13.0), (6.0, 13.0)] {
        let cfg = config_in(Density::Comfortable, Some(font_pt), Some(unit));
        assert_eq!(cfg.spacing_unit, unit, "the fixture did not set the grid");
        let m = Measurer::new(&face, cfg.font_px);
        let line = m.line_height();
        let expected_mark = grid_up(line, unit);

        let box_widget = checkbox(&m, &cfg, false);
        assert_eq!(
            box_widget.box_band.w, expected_mark,
            "the box at a {unit} px grid and {font_pt} pt is {} px for a {line} px line",
            box_widget.box_band.w
        );
        assert_eq!(box_widget.box_band.h, expected_mark);

        let picker = combo(&m, &cfg, "UTF-8", 3);
        assert_eq!(
            picker.arrow.w, expected_mark,
            "the arrow at a {unit} px grid and {font_pt} pt is not the mark"
        );
        let label_w = m.width("UTF-8");
        assert_eq!(
            picker.label.w,
            grid_up(label_w, unit),
            "the label at a {unit} px grid and {font_pt} pt is {} px for a {label_w} px text",
            picker.label.w
        );

        let tree_widget = tree(&m, &cfg, cfg.tree_row_height);
        assert_eq!(
            tree_widget.twisty.w,
            expected_mark.min(cfg.tree_row_height),
            "the twisty at a {unit} px grid and {font_pt} pt is not the mark the row allows"
        );
        assert!(
            box_widget.box_band.w >= line,
            "a box of {} px cannot hold a {line} px line",
            box_widget.box_band.w
        );
        marks.push(expected_mark);
    }
    assert!(
        marks.windows(2).any(|pair| pair[0] != pair[1]),
        "the fixtures ask for one mark everywhere, so a literal would survive: {marks:?}"
    );
}
