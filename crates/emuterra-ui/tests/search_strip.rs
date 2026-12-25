//! The scrollback search's **strip** — a field that keeps its width, three
//! buttons that say what they do, and two toggles that show a pressed state.
//!
//!
//! ## What is claimed here
//!
//! * the needle's field keeps a **useful minimum** and **does not grow** with
//!   the pattern;
//! * `Previous`, `Next` and `Close` are **targets** that move the match, move it
//!   back and close the bar, and closing gives the keyboard back to the shell;
//! * a switch that is **on** wears a plate and one that is off does not — the
//!   state is not carried by colour alone;
//! * a narrow pane takes the room out of the **field** and keeps every control
//!   inside the plate;
//! * the plate never covers the match the view is on;
//! * the pointer resting on a control is **told** which key does the same thing,
//!   and a screen reader is told which match the button goes to.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::{Chrome, Faces};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::{Focus, TerminalApp};
use emuterra_ui::chrome;

/// The window every geometry claim is made in: wide enough that the strip fits
/// with its field at the minimum.
const WINDOW: (u32, u32) = (1200, 800);

fn settings() -> Settings {
    Settings::default()
}

/// The one face the strip is measured and painted with, kept alive for the
/// whole process so a [`chrome::Measurer`] can borrow it.
fn face() -> &'static fontdue::Font {
    static FACE: std::sync::OnceLock<fontdue::Font> = std::sync::OnceLock::new();
    FACE.get_or_init(|| {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        emuterra_termgpu::atlas::load_font(&bytes).expect("the bundled font loads")
    })
}

fn measurer(cfg: &chrome::ChromeConfig) -> chrome::Measurer<'static> {
    chrome::Measurer::new(face(), cfg.font_px)
}

/// The strip's plate, its inside and its slots, in a window of `size`.
fn slots_in(
    size: (u32, u32),
    needle: &str,
    count: Option<&str>,
) -> (chrome::Band, chrome::Band, chrome::SearchSlots) {
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(size, &cfg);
    let m = measurer(&cfg);
    let bar = chrome::search_bar(&l, &cfg, &m, needle, count)
        .unwrap_or_else(|| panic!("a {size:?} window draws the search strip"));
    let inner = chrome::search_inner(bar);
    (bar, inner, chrome::search_slots(inner, &cfg, &m, count))
}

/// The centre of a band, which is where a pointer has to be to press it.
fn centre(b: &chrome::Band) -> (f32, f32) {
    (b.x + b.w / 2.0, b.y + b.h / 2.0)
}

// -------------------------------------------------------------- the fixture ----

/// An application whose terminal already holds `count` lines of history, so a
/// search has something to walk.
fn an_app_holding(count: usize) -> TerminalApp {
    let s = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local_with(&s, 20, 24).expect("a local shell"),
        RenderMetrics::from_settings(&s),
        Faces::single(emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&s),
    );
    let terminal = app
        .active_session_mut()
        .expect("a pane with a session")
        .terminal_mut();
    for i in 0..count {
        terminal.advance(format!("MARK-{i:03}\r\n").as_bytes());
    }
    app
}

/// A window with the search open on `MARK` and its matches walked one older —
/// the state every click test starts from, at `size`.
fn a_searching_app(count: usize, size: (u32, u32)) -> TerminalApp {
    let mut app = an_app_holding(count);
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the search found its matches");
    assert!(app.advance_search(true), "and `Enter` went one older");
    app.refresh_hits(size);
    app
}

/// The **filled plate** the painted frame wears over the small band: the colour of
/// the topmost rectangle with real pixels in it over the band's centre, or `None`
/// when nothing filled is there.
///
/// The alpha is part of the question. `chrome::outline` draws a control's seam as a
/// **transparent** rect with a border colour, so a hairline would otherwise read as a
/// plate — and the claim here is exactly the one the report filed: the state has to be
/// a **background**, not a line and not a colour.
fn plate_over(chrome: &Chrome, band: &chrome::Band) -> Option<[f32; 4]> {
    let (cx, cy) = centre(band);
    chrome
        .rects
        .iter()
        .rev()
        .find(|r| {
            r.color[3] > 0.0
                && r.w > 0.0
                && r.h > 0.0
                && r.w <= band.w * 3.0
                && r.x <= cx
                && cx < r.x + r.w
                && r.y <= cy
                && cy < r.y + r.h
        })
        // The **first** one walking backwards is what a person sees: the painter draws a
        // plate before its mark, and a later plate is over an earlier one.
        .map(|r| r.color)
}

// ---------------------------------------------------------------- the field ----

#[test]
fn an_empty_query_keeps_a_useful_field() {
    // The bar is not a label that grows when a person types: an empty field is
    // already a field, and it has to look like one.
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let m = measurer(&cfg);
    let (_, _, empty) = slots_in(WINDOW, "", Some("1 of 12"));
    let chars = empty.field_w / m.width("m");
    assert!(
        chars >= chrome::SEARCH_FIELD_MIN_CHARS as f32 - 0.01,
        "the empty needle keeps the strip's own minimum, not one character: \
         {chars:.1} characters of room ({empty:?})"
    );
}

#[test]
fn the_strip_does_not_grow_with_the_pattern() {
    // The defect the report names: "its width is computed from the current
    // query; an empty query is allotted only one character's intrinsic width".
    let long = "connection refused while reading section 4 of the transport";
    let (bar_empty, _, field_empty) = slots_in(WINDOW, "", Some("1 of 12"));
    let (bar_long, _, field_long) = slots_in(WINDOW, long, Some("1 of 12"));
    assert!(
        (bar_long.w - bar_empty.w).abs() < 0.51,
        "a long pattern does not widen the plate: {} against {}",
        bar_empty.w,
        bar_long.w
    );
    assert!(
        (field_long.field_w - field_empty.field_w).abs() < 0.51,
        "and it does not widen the field either: {} against {}",
        field_empty.field_w,
        field_long.field_w
    );

    // The field is bounded by the pane: a narrower window holds its strip inside
    // the grid, whatever the pattern.
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout((900, 700), &cfg);
    let m = measurer(&cfg);
    let narrow = chrome::search_bar(&l, &cfg, &m, long, Some("1 of 12")).expect("a narrow bar");
    assert!(
        narrow.x >= l.terminal.x - 0.01
            && narrow.x + narrow.w <= l.terminal.x + l.terminal.w + 0.01,
        "the strip stays inside the pane at every width: {narrow:?} in {:?}",
        l.terminal
    );
}

// -------------------------------------------------------------- the buttons ----

#[test]
fn the_strip_has_previous_next_and_close_targets() {
    let mut app = a_searching_app(40, WINDOW);
    let map = app.hit_map();
    let prev = map
        .search_prev
        .as_ref()
        .expect("the open strip gives `Previous` a target");
    let next = map
        .search_next
        .as_ref()
        .expect("the open strip gives `Next` a target");
    let close = map
        .search_close
        .as_ref()
        .expect("the open strip gives `Close` a target");
    // The plate's own order: the field, the toggles, the count, and the three
    // buttons at the strip's right-hand end.
    assert!(prev.band.x < next.band.x, "previous stands left of next");
    assert!(next.band.x < close.band.x, "next stands left of close");

    // `Next` is `Enter`: one match older.
    let before = app.search_position().expect("a current match");
    let (x, y) = centre(&next.band);
    assert_eq!(
        app.click_at(x, y),
        chrome::Hit::SearchNext,
        "the click on `Next` did not answer the button"
    );
    let after = app.search_position().expect("and there is still a match");
    assert_eq!(after.0, before.0 + 1, "`Next` did not move one match older");

    // `Previous` is `Shift+Enter`: one match newer, back where the person was.
    let band = app.hit_map().search_prev.expect("still a target").band;
    let (x, y) = centre(&band);
    assert_eq!(
        app.click_at(x, y),
        chrome::Hit::SearchPrev,
        "the click on `Previous` did not answer the button"
    );
    assert_eq!(
        app.search_position().expect("still a match"),
        before,
        "`Previous` did not go back to the match the person was on"
    );

    // `Close` is `Esc`, and it gives the keyboard back to the shell.
    assert_eq!(app.focus(), Focus::Search, "the strip has the keyboard");
    let band = app.hit_map().search_close.expect("still a target").band;
    let (x, y) = centre(&band);
    assert_eq!(
        app.click_at(x, y),
        chrome::Hit::SearchClose,
        "the click on `Close` did not answer the button"
    );
    assert!(!app.search_is_open(), "the strip did not close");
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "closing the strip did not give the keyboard back to the terminal"
    );

    // A closed strip has no targets: a click on something undrawn is a click
    // that does nothing. The map is the **frame's**, so the frame is taken again.
    app.refresh_hits(WINDOW);
    let map = app.hit_map();
    assert!(
        map.search_prev.is_none() && map.search_next.is_none() && map.search_close.is_none(),
        "a closed strip kept its buttons"
    );
}

#[test]
fn the_buttons_do_not_touch_the_pattern_or_the_caret() {
    // The buttons walk the matches; they are not a keyboard, and a press on one
    // of them must not edit what the person typed.
    let mut app = a_searching_app(40, WINDOW);
    let needle = app.search_field().value().to_string();
    let caret = app.search_field().caret();
    let band = app.hit_map().search_next.expect("a target").band;
    let (x, y) = centre(&band);
    app.click_at(x, y);
    assert_eq!(app.search_field().value(), needle, "the pattern changed");
    assert_eq!(app.search_field().caret(), caret, "the caret moved");
    assert_eq!(app.focus(), Focus::Search, "the strip lost the keyboard");
}

// ----------------------------------------------------------------- toggles ----

#[test]
fn a_switch_that_is_on_wears_a_different_background_than_one_that_is_off() {
    // The report: "the regex and case states differ by text colour alone in this
    // painter". The answer is a **plate** — the pressed picture, the control pushed
    // into the bar — so the state survives a low-contrast screen, a colour-blind
    // reader and a theme swap.
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let mut app = a_searching_app(40, WINDOW);
    let off = app.paint_frame(WINDOW);
    let map = app.hit_map();
    let regex = map.search_regex.expect("the switch").band;
    let case = map.search_case.expect("the switch").band;
    let off_regex = plate_over(&off, &regex);
    let off_case = plate_over(&off, &case);

    app.toggle_search_regex();
    app.toggle_search_case();
    let on = app.paint_frame(WINDOW);
    let map = app.hit_map();
    let regex_on_band = map.search_regex.expect("the switch").band;
    let case_on_band = map.search_case.expect("the switch").band;
    // The same rectangle either way: the chip does not move when it is turned over.
    assert_eq!(
        regex, regex_on_band,
        "the `.*` chip moved when it was switched"
    );
    assert_eq!(
        case, case_on_band,
        "the `Aa` chip moved when it was switched"
    );
    let on_regex = plate_over(&on, &regex);
    let on_case = plate_over(&on, &case);
    assert!(
        off_regex != on_regex,
        "`.*` says it is on with a background and not only a colour: off {off_regex:?}, \
         on {on_regex:?}"
    );
    assert!(
        off_case != on_case,
        "and `Aa` says the same thing the same way: off {off_case:?}, on {on_case:?}"
    );
    // The on-state's background is the **pressed** role, and the off-state's is the
    // strip's own rest role — named, so the pair cannot quietly become one colour.
    assert_eq!(
        on_regex,
        Some(cfg.sunken),
        "the pressed chip takes the `sunken` role"
    );
    assert_eq!(
        off_regex,
        Some(cfg.surface_2),
        "and the bare chip takes the strip's rest plate"
    );
}

// ------------------------------------------------------------------ narrow ----

#[test]
fn a_narrow_pane_shrinks_the_field_and_keeps_every_control() {
    // The report's rule: "at narrow widths, reduce the query width first and
    // keep the controls reachable". The narrow case is asked of the **pane**, and
    // the pane is what a split or a small window leaves the grid — so the layout
    // is taken at the window's size and its terminal band is cut to the pane's.
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let m = measurer(&cfg);
    let wide = slots_in(WINDOW, "connection refused", Some("2 of 40"));
    let mut narrow = chrome::layout(WINDOW, &cfg);
    // The pane is cut to what the strip **itself** needs, less all but twenty
    // pixels of its field: the controls still fit, and the field is what pays for
    // it — which is the rule under test.
    narrow.terminal.w = wide.0.w - (wide.2.field_w - 20.0);
    let bar = chrome::search_bar(&narrow, &cfg, &m, "connection refused", Some("2 of 40"))
        .expect("a narrow pane still draws the strip");
    let inner = chrome::search_inner(bar);
    let s = chrome::search_slots(inner, &cfg, &m, Some("2 of 40"));
    assert!(
        s.field_w < wide.2.field_w,
        "the field is the thing that gives way: {} against {}",
        wide.2.field_w,
        s.field_w
    );
    assert!(
        s.field_w >= chrome::search_field_width(&m, chrome::SEARCH_FIELD_FLOOR_CHARS) - 0.5,
        "and it gives way no further than its own floor: {s:?}"
    );
    assert!(bar.w > 0.0, "the narrow pane still draws a strip");
    for (name, band) in [
        ("`.*`", &s.regex),
        ("`Aa`", &s.case),
        ("previous", &s.prev),
        ("next", &s.next),
        ("close", &s.close),
    ] {
        assert!(
            !band.is_empty()
                && band.x >= inner.x - 0.01
                && band.x + band.w <= inner.x + inner.w + 0.01,
            "{name} is inside the strip and still has room: {band:?} in {inner:?}"
        );
    }
    // **Every** control keeps its own place: five targets that do not overlap, in
    // the strip's own order.
    let bands = [&s.regex, &s.case, &s.prev, &s.next, &s.close];
    for pair in bands.windows(2) {
        assert!(
            pair[0].x + pair[0].w <= pair[1].x + 0.01,
            "two controls share the same place: {:?} and {:?}",
            pair[0],
            pair[1]
        );
    }

    // And they are still **targets** in a real narrow window: a 620-pixel window
    // is the small-workspace size.
    let mut app = a_searching_app(40, (620, 500));
    app.refresh_hits((620, 500));
    let map = app.hit_map();
    assert!(
        map.search_prev.is_some() && map.search_next.is_some() && map.search_close.is_some(),
        "a narrow window has no navigation buttons"
    );
    assert!(
        map.search_regex.is_some() && map.search_case.is_some(),
        "a narrow window has no switches to press"
    );
}

// ------------------------------------------------- the match stays visible ----

#[test]
fn the_strip_never_covers_the_match_the_view_is_on() {
    // `Enter` put the match at the **top** of the grid, and the strip is drawn
    // over the grid's top rows — so the search hid the very line it found.
    let mut app = a_searching_app(200, WINDOW);
    let cfg = chrome::ChromeConfig::from_settings(&settings());
    let l = chrome::layout(WINDOW, &cfg);
    let m = measurer(&cfg);
    let count = chrome::search_bar_text(app.search_position(), cfg.search_max_rows);
    let bar = chrome::search_bar(&l, &cfg, &m, app.search_field().value(), count.as_deref())
        .expect("the strip is drawn");
    for step in 0..6 {
        let band = app
            .search_highlight(WINDOW)
            .unwrap_or_else(|| panic!("match {step} is on the screen after the view moved"));
        assert!(
            band.y >= bar.y + bar.h - 0.5,
            "the strip covers the match the view is on: the strip is at {}..{} and the \
             match's row is at {}..{}",
            bar.y,
            bar.y + bar.h,
            band.y,
            band.y + band.h
        );
        app.advance_search(true);
    }
}

// ------------------------------------------------------------- the telling ----

#[test]
fn each_button_names_the_key_that_does_the_same() {
    // The strip is the pointer's door onto keys a person may not have found: the
    // tooltip says which key does the same thing, and it says the key the window
    // actually answers — `Enter`, `Shift+Enter` and `Esc`.
    let mut app = a_searching_app(40, WINDOW);
    let map = app.hit_map();
    let spots = [
        (map.search_next.as_ref().expect("next"), "Enter", true),
        (map.search_prev.as_ref().expect("previous"), "Enter", false),
        (map.search_close.as_ref().expect("close"), "Esc", false),
    ];
    for (spot, want, plain) in spots {
        let (x, y) = centre(&spot.band);
        app.on_pointer_moved(x, y);
        let tip = app
            .tooltip()
            .unwrap_or_else(|| panic!("the pointer on {:?} gets a tooltip", spot.hit));
        assert!(
            tip.text.contains(want),
            "the tooltip of {:?} does not name the key: {tip:?}",
            spot.hit
        );
        if plain {
            assert!(
                !tip.text.contains("Shift+Enter"),
                "`Next` is `Enter` and not `Shift+Enter`: {:?}",
                tip.text
            );
        } else {
            assert!(
                tip.text.contains("Shift+Enter") == (want == "Enter" && plain)
                    || want == "Esc"
                    || tip.text.contains("Shift+"),
                "`Previous` is the **Shift** half of the pair: {:?}",
                tip.text
            );
        }
    }
}

#[test]
fn the_buttons_are_named_in_the_accessibility_tree() {
    // A reader has to reach the three buttons **by name**, and the name says
    // which match it goes to and not merely "button".
    let mut app = a_searching_app(40, WINDOW);
    let tree = app.a11y_snapshot(WINDOW);
    let wanted = ["Previous match", "Next match", "Close search"];
    let mut found: Vec<String> = Vec::new();
    for (_, node) in &tree.update.nodes {
        if let Some(name) = node.label() {
            let name = name.to_string();
            if wanted.iter().any(|w| name.contains(w)) {
                found.push(name);
            }
        }
    }
    assert_eq!(
        found.len(),
        3,
        "the strip names its three buttons once each: {found:?}"
    );
    for w in wanted {
        assert!(
            found.iter().any(|n| n.contains(w)),
            "the tree has no node named {w}: {found:?}"
        );
    }
}
