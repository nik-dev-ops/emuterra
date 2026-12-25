//! The carets, and the fields they belong to.
//!
//! ## What this file is for
//!
//! * the **quick connect** field's caret and the **search bar**'s caret were drawn
//!   **above** their own text — `y - m.px * 0.75`, as if `text_y` were a baseline
//!   when it is the **top of the line box**. The search bar's caret was so high that
//!   it fell **outside the field**;
//! * the **Home tab** drew a terminal caret in its **top-left corner**, on a page
//!   that owns no session and has nothing to type into.
//!
//! ## Why the claims are about **geometry** and not about pixels
//!
//! A caret is a rectangle, and a rectangle's position is arithmetic. The picture is
//! `ci/gui-demo.sh`'s job; this file's is to make the picture the only thing left to
//! prove. The rules are asked of the **same functions the painters call**, so a
//! painter and a test cannot take different paths — and the expectations are written
//! out here, so a painter that changes the arithmetic changes the test.

use emuterra_ui::chrome::{self, ChromeConfig, Measurer};

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&settings())
}

/// The face the **chrome** is drawn in — the same one the window uses, so the line
/// metrics the caret is measured against are the real ones.
fn ui_face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_measurer<'a>(cfg: &ChromeConfig, face: &'a fontdue::Font) -> Measurer<'a> {
    Measurer::new(face, cfg.font_px)
}

/// The **text's line**: where a label's line box begins, rounded, and how tall it is.
///
/// The expectation is written out here and not taken from the painter, so the test
/// says what the caret should be rather than what the code happens to do.
fn text_line(inner: &chrome::Band, m: &Measurer) -> (f32, f32) {
    let top = inner.y + (inner.h - m.line_height()).max(0.0) * 0.5;
    (top.round(), m.line_height())
}

/// The quick-connect field's caret is **inside the field** and **on the text's line**.
#[test]
fn the_quick_connect_caret_is_inside_the_field_and_on_the_texts_line() {
    let cfg = a_config();
    let face = ui_face();
    let m = a_measurer(&cfg, &face);

    // The band the field is drawn in: the sidebar's quick-connect row.
    let band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 300.0,
        h: 24.0,
    };
    let field = band;
    assert!(!field.is_empty(), "the row has room for a field");
    let inner = chrome::field_inner(field, chrome::QUICK_FIELD_BORDER_PX);

    let caret_x = inner.x + 10.0;
    let caret = chrome::field_caret_band(inner, caret_x, &m);

    assert!(
        caret.y >= field.y && caret.y + caret.h <= field.y + field.h,
        "the caret is outside the field: the field is {field:?} and the caret is {caret:?}"
    );
    let (top, line) = text_line(&inner, &m);
    assert_eq!(
        caret.y, top,
        "the caret is not on the text's line: the caret is at {} and the line is at {top}",
        caret.y
    );
    assert_eq!(
        caret.h, line,
        "the caret is not as tall as the text it marks: the caret is {} and the line is {line}",
        caret.h
    );
}

/// The search bar's caret is **inside the bar** and **on the text's line**.
///
/// The search bar's needle sits in a text box that is **exactly one line tall**, so
/// the old arithmetic put the caret **above the bar altogether** — the caret was
/// outside the field it belonged to.
#[test]
fn the_search_bar_caret_is_inside_the_bar_and_on_the_texts_line() {
    let cfg = a_config();
    let face = ui_face();
    let m = a_measurer(&cfg, &face);
    let l = chrome::layout((1400, 900), &cfg);

    let bar = chrome::search_bar(&l, &cfg, &m, "needle", None).expect("the search bar is drawn");
    let inner = chrome::search_inner(bar);
    assert!(!inner.is_empty(), "the bar has room for the needle");

    let caret_x = inner.x + 10.0;
    let caret = chrome::field_caret_band(inner, caret_x, &m);

    assert!(
        caret.y >= bar.y && caret.y + caret.h <= bar.y + bar.h,
        "the caret is outside the search bar: the bar is {bar:?} and the caret is {caret:?}"
    );
    let (top, line) = text_line(&inner, &m);
    assert_eq!(
        caret.y, top,
        "the caret is not on the text's line: the caret is at {} and the line is at {top}",
        caret.y
    );
    assert_eq!(
        caret.h, line,
        "the caret is not as tall as the text it marks: the caret is {} and the line is {line}",
        caret.h
    );
}

/// The two fields' carets are the **same rule**, and it is the modal input's.
///
/// The modal input draws its caret at `text_y(row, m).round()` with the line's own
/// height, and the two fields above draw theirs through the **same function** — so
/// a field that drifts from the panel's rule drifts from the panel.
#[test]
fn the_field_caret_is_the_modal_inputs_rule() {
    let cfg = a_config();
    let face = ui_face();
    let m = a_measurer(&cfg, &face);

    let band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 300.0,
        h: 24.0,
    };
    let field = band;
    let inner = chrome::field_inner(field, chrome::QUICK_FIELD_BORDER_PX);

    // The modal input's own arithmetic, written out — on a band of the **same
    // height** as the field's text box, because the rule is about the *offset
    // inside* the band and not about where the band happens to be.
    let modal_band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 200.0,
        h: inner.h,
    };
    let modal_top = (modal_band.y + (modal_band.h - m.line_height()).max(0.0) * 0.5).round();
    let modal_line = m.line_height().min(modal_band.h);

    let (top, line) = text_line(&inner, &m);
    assert_eq!(
        top - inner.y,
        modal_top - modal_band.y,
        "the two rules put the caret at different heights inside the band"
    );
    assert_eq!(
        line, modal_line,
        "the two rules draw carets of different heights"
    );

    let caret = chrome::field_caret_band(inner, inner.x + 4.0, &m);
    assert_eq!(
        caret.y - inner.y,
        modal_top - modal_band.y,
        "the field's caret is not the modal's"
    );
    assert_eq!(caret.h, modal_line, "the field's caret is not the modal's");
}

/// The **Home tab** draws **no terminal caret**.
///
/// The Home tab owns no session: there is no terminal under the page, so there is
/// nothing to type into and no caret to blink.
///
/// The claim is about the **grid** the Home tab draws, because that is where the
/// cursor's visibility comes from: the snapshot the renderer reads carries
/// `cursor.visible`, and an empty grid's cursor is **visible** by default.
#[test]
fn the_home_tab_s_grid_has_no_cursor() {
    let grid = emuterra_ui::app::home_grid(20, 5);
    assert!(
        !grid.modes().cursor_visible,
        "the Home tab's grid has a visible cursor, and the renderer draws it"
    );
    // And the **control**: an ordinary grid's cursor **is** visible, so the
    // assertion above is about the Home tab and not about every grid.
    let ordinary = emuterra_termcore::Grid::new(20, 5);
    assert!(
        ordinary.modes().cursor_visible,
        "an ordinary grid has a visible cursor, so the Home tab's is a decision"
    );
}
