//! The type scale and the row metrics.
//!
//! Four claims, and each one is the half of the type scale a picture cannot make:
//!
//! * a row is **never shorter than its own text**;
//! * a **dense** row is never taller than a **comfortable** one, so `ui.density` keeps
//!   its ordering when the padding it moves becomes part of a row;
//! * a row lands on the **`ui.spacing_unit` grid**, so the panel built out of rows is on
//!   the same rhythm as the bands around it;
//! * the three **levels are the schema's** (15/13/11 pt × `terminal.px_per_pt` × the
//!   chrome's scale), not three numbers written into a painter.

use emuterra_session::design::TYPE_SCALE;
use emuterra_session::Settings;
use emuterra_termgpu::pipeline::FaceId;
use emuterra_ui::chrome::{ChromeConfig, Measurer};
use emuterra_ui::type_scale::{face_for, row_height, Level, TypeScale};

/// The face the window draws its chrome with.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

fn inter() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("the bundled Inter loads")
}

/// The schema's defaults: the shape this project ships.
fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// The same chrome in one density, so a test can ask the three modes without writing the
/// density's numbers anywhere.
fn with_density(name: &str) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.density", name)
        .expect("the schema accepts a density");
    ChromeConfig::from_settings(&settings)
}

/// A row is never shorter than the text it draws.
///
/// The claim is checked in **every** density and at a **larger** font as well, because
/// the padding is a whole number of spacing units and a bigger face is the case where a
/// constant would show.
#[test]
fn row_height_is_never_shorter_than_the_text_line() {
    let face = inter();
    for density in ["comfortable", "compact", "dense"] {
        let cfg = with_density(density);
        for font_px in [cfg.font_px, cfg.font_px * 1.5] {
            let m = Measurer::new(&face, font_px);
            let row = row_height(&m, &cfg);
            assert!(
                row >= m.line_height(),
                "a {density} row at {font_px} px is {row} px tall for a {} px line — the row \
                 clips its own text",
                m.line_height()
            );
        }
    }
}

/// A dense row is never taller than a comfortable one.
///
/// `ui.density` "changes the padding and the row height". Once the row is the line
/// plus that padding, the ordering that a person relies on is
/// `comfortable >= compact >= dense` — and at the shipped defaults it is **strict** for dense against
/// comfortable, because the two paddings are one and two spacing units and the grid
/// rounding cannot close a four-pixel gap.
#[test]
fn a_dense_row_is_never_taller_than_a_comfortable_one() {
    let face = inter();
    let heights: Vec<(&str, f32)> = ["comfortable", "compact", "dense"]
        .into_iter()
        .map(|density| {
            let cfg = with_density(density);
            let m = Measurer::new(&face, cfg.font_px);
            (density, row_height(&m, &cfg))
        })
        .collect();
    let [comfortable, compact, dense] = [heights[0].1, heights[1].1, heights[2].1];
    assert!(
        comfortable >= compact && compact >= dense,
        "the densities are out of order: {heights:?}"
    );
    assert!(
        dense < comfortable,
        "`dense` is not denser than `comfortable` at the shipped defaults: {heights:?}"
    );
}

/// The row height is a **whole number of spacing units**.
///
/// Two reasons, and either alone would be enough: a panel's height is the sum of its rows
/// and its padding, so a fractional row makes every panel edge miss the grid; and a row
/// that is half a pixel off its neighbour is a column of text that visibly crawls.
#[test]
fn the_row_height_is_on_the_spacing_grid() {
    let face = inter();
    for density in ["comfortable", "compact", "dense"] {
        let cfg = with_density(density);
        let unit = cfg.spacing_unit.max(1.0);
        for font_px in [cfg.font_px, 13.0, 17.5] {
            let m = Measurer::new(&face, font_px);
            let row = row_height(&m, &cfg);
            let units = row / unit;
            assert!(
                (units - units.round()).abs() < 1e-3,
                "a {density} row at {font_px} px is {row} px, which is {units} units of \
                 {unit} px — not a whole number of them"
            );
        }
    }
}

/// The three levels come from the chrome's scale, not from a literal.
///
/// The sizes are `TYPE_SCALE`'s points converted by `terminal.px_per_pt` and multiplied
/// by the chrome's own `scale`. So: the three **ratios** are the schema's, they are
/// **pixels** and not the bare point numbers, and doubling the window's scale doubles
/// all three. A painter that carried `15.0`, `13.0` and `11.0` as its own constants
/// would fail every one of those.
#[test]
fn the_three_levels_come_from_the_chrome_scale_not_from_a_literal() {
    let cfg = chrome_config();
    let scale = TypeScale::from_chrome(&cfg);
    assert!(
        scale.title_px > scale.body_px && scale.body_px > scale.help_px,
        "the levels are not in order: {scale:?}"
    );

    // The **ratios** are `TYPE_SCALE`'s, whatever the face and the display say.
    for (what, got, want) in [
        (
            "title / body",
            scale.title_px / scale.body_px,
            TYPE_SCALE[2] / TYPE_SCALE[1],
        ),
        (
            "body / help",
            scale.body_px / scale.help_px,
            TYPE_SCALE[1] / TYPE_SCALE[0],
        ),
    ] {
        assert!(
            (got - want).abs() < 1e-4,
            "the {what} ratio is {got} and the schema's is {want}"
        );
    }

    // Pixels, not points: at any display above 72 dpi every level is larger than its own
    // point number, which is what makes the *literal* reading of TYPE_SCALE impossible.
    for (level, px, pt) in [
        ("title", scale.title_px, TYPE_SCALE[2]),
        ("body", scale.body_px, TYPE_SCALE[1]),
        ("help", scale.help_px, TYPE_SCALE[0]),
    ] {
        let expected = pt * cfg.px_per_pt * cfg.scale;
        assert!(
            (px - expected).abs() < 1e-3,
            "the {level} level is {px} px and `terminal.px_per_pt` x the chrome's scale \
             gives {expected}"
        );
    }

    // The chrome's **own** scale is the second multiplier: a window at twice the scale
    // asks for twice the type, a band that grew with its label.
    let doubled = ChromeConfig::from_settings_with_scale(&Settings::default(), cfg.scale * 2.0);
    let twice = TypeScale::from_chrome(&doubled);
    for (what, once, double) in [
        ("title", scale.title_px, twice.title_px),
        ("body", scale.body_px, twice.body_px),
        ("help", scale.help_px, twice.help_px),
    ] {
        assert!(
            (double - once * 2.0).abs() < 1e-3,
            "the {what} level is {double} px at twice the scale and should be {}",
            once * 2.0
        );
    }

    // And the faces of the table: the title is the strong face, the other two regular.
    assert_eq!(face_for(Level::Title), FaceId::UI_STRONG);
    assert_eq!(face_for(Level::Body), FaceId::UI);
    assert_eq!(face_for(Level::Help), FaceId::UI);
}

/// `ui.type_scale` is read: a custom scale changes the chrome's pixel sizes, and an
/// invalid one draws the default and says so in the strip's note.
#[test]
fn a_custom_type_scale_changes_the_chrome_sizes() {
    let mut settings = Settings::default();
    settings
        .set("ui.type_scale", r#"["10", "14", "20"]"#)
        .unwrap();
    let cfg = ChromeConfig::from_settings(&settings);
    let ts = TypeScale::from_chrome(&cfg);
    let k = cfg.px_per_pt * cfg.scale;
    assert!((ts.help_px - 10.0 * k).abs() < 1e-3);
    assert!((ts.body_px - 14.0 * k).abs() < 1e-3);
    assert!((ts.title_px - 20.0 * k).abs() < 1e-3);
    assert_eq!(cfg.theme_problem, None);
}

#[test]
fn an_invalid_type_scale_falls_back_with_a_note() {
    let mut settings = Settings::default();
    settings
        .set("ui.type_scale", r#"["15", "13", "11"]"#)
        .unwrap();
    let cfg = ChromeConfig::from_settings(&settings);
    let ts = TypeScale::from_chrome(&cfg);
    let k = cfg.px_per_pt * cfg.scale;
    assert!((ts.body_px - TYPE_SCALE[1] * k).abs() < 1e-3);
    let note = cfg.theme_problem.expect("the strip says why");
    assert!(note.contains("ui.type_scale"), "{note}");
}
