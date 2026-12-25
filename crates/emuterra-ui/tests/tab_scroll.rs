//! The **scrolling tab bar**.
//!
//! Before this, the strip `break`ed at the first tab that did not fit, so every tab
//! past the edge was unreachable. The replacement is three rules, and this file holds
//! each of them:
//!
//! * the tabs shrink to a **minimum** before anything scrolls;
//! * past that minimum the strip shows a **window** of whole tabs, moved by the wheel
//!   and by two arrows (a click, and a held press that repeats);
//! * the tab that is **active** is always in the window when it changes.
//!
//! The tabs are real local shells (`Session::spawn_local`), because the strip's
//! widths come from the titles of real sessions and the window must be measured with
//! the widths it actually draws.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{tab_max_width, tab_min_width, ChromeConfig, Hit};
use std::time::Duration;

// ---------------------------------------------------------------------------
// The tab row's **rim**.
// ---------------------------------------------------------------------------

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The chrome's **state** with the tab row and nothing else in it.
///
/// The shell selector's **labels** are borrowed, so the state cannot be a
/// constant; the caller keeps them alive.
fn a_tab_row_state<'a>(
    labels: &'a [String],
    focused_tab: Option<usize>,
) -> emuterra_ui::chrome::ChromeState<'a> {
    use emuterra_ui::chrome::{Scrollbar, SideTab, StatusStrip};
    emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],
        shell_choice_labels: labels,
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The painted chrome of the tab row, with the **hit map** it was painted from.
///
/// The map is returned because the test needs the **bands the window itself**
/// computed — a band of the test's own would let it pass on a picture the
/// person cannot click.
fn the_tab_row(
    labels: &[String],
    focused_tab: Option<usize>,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    emuterra_ui::chrome::HitMap,
    ChromeConfig,
) {
    let (chrome, map, cfg, _layout) = the_tab_row_and_strip(labels, focused_tab);
    (chrome, map, cfg)
}

/// The tab row **and the strip it belongs to**.
///
/// The layout is returned because the strip's own foot is the strip's, and a
/// control that runs into the foot loses the bottom of its own frame.
fn the_tab_row_and_strip(
    labels: &[String],
    focused_tab: Option<usize>,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    emuterra_ui::chrome::HitMap,
    ChromeConfig,
    emuterra_ui::chrome::Layout,
) {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&settings());
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let state = a_tab_row_state(labels, focused_tab);
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    (painted, map, cfg, l)
}

/// The tab row of a window at **another scale** — the same row, drawn with
/// another person's interface size.
fn the_tab_row_of(
    labels: &[String],
    focused_tab: Option<usize>,
    settings: emuterra_session::Settings,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    emuterra_ui::chrome::HitMap,
    ChromeConfig,
) {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let state = a_tab_row_state(labels, focused_tab);
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    (painted, map, cfg)
}

/// The rectangles of the chrome that lie **inside** `band**.
///
/// A control's own frame is drawn inside its band, and so is a **bevel**: the
/// four strips a classic edge is made of. Both are inside, and the test asks
/// which of them it is.
fn the_rects_inside(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    band: emuterra_ui::chrome::Band,
) -> Vec<(f32, f32, f32, f32, f32, f32)> {
    let epsilon = 0.5;
    chrome
        .rects
        .iter()
        .filter(|rect| {
            rect.x >= band.x - epsilon
                && rect.y >= band.y - epsilon
                && rect.x + rect.w <= band.x + band.w + epsilon
                && rect.y + rect.h <= band.y + band.h + epsilon
        })
        .map(|rect| (rect.x, rect.y, rect.w, rect.h, rect.border, rect.radius))
        .collect()
}

/// **The two shell controls carry one even rim**.
///
/// ## What was wrong
///
/// The *New local shell* control was drawn with the window's **classic bevel**
/// (`paint_edge`): a light strip along the top and the left and a dark strip
/// along the bottom and the right, each of them the grid's own step (four
/// pixels). The shell selector beside it had a **one pixel** rim. Two
/// controls in the same row, one of them a picture frame and the other a
/// hairline.
///
/// ## What the test says
///
/// Each control is **one** plate with **one** rim of the **hairline's** width,
/// and **no** bevel: a strip of the grid's step inside the control's band is
/// the bevel, and a control that has one breaks the rule.
#[test]
fn the_shell_controls_carry_one_even_rim() {
    let labels = vec![emuterra_session::tr!("local-shell.default")];
    let (chrome, map, cfg) = the_tab_row(&labels, None);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);

    for (name, spot) in [
        ("the shell selector", map.shell_choice.as_ref()),
        ("New local shell", map.new_tab.as_ref()),
    ] {
        let band = spot.unwrap_or_else(|| panic!("{name} is on the row")).band;
        let inside = the_rects_inside(&chrome, band);

        // The **bevel** is gone: no strip of the grid's step inside the control.
        let bevels: Vec<_> = inside
            .iter()
            .filter(|(_, _, w, h, border, _)| {
                *border <= 0.0 && (*w <= cfg.border_px + 0.01 || *h <= cfg.border_px + 0.01)
            })
            .collect();
        assert!(
            bevels.is_empty(),
            "{name} is drawn with a bevel: {bevels:?} (the grid's step is {})",
            cfg.border_px
        );

        // And it has **one** rim, of the hairline's width, on all four sides.
        let rims: Vec<_> = inside
            .iter()
            .filter(|(_, _, _, _, border, _)| *border > 0.0)
            .collect();
        assert_eq!(rims.len(), 1, "{name} has {} rims: {inside:?}", rims.len());
        let (_, _, _, _, border, radius) = rims[0];
        assert!(
            (border - tokens.hairline).abs() < 0.01,
            "{name}'s rim is {border} px wide and the token table says {} px",
            tokens.hairline
        );
        assert!(
            (radius - cfg.corner_radius).abs() < 0.01,
            "{name}'s corners are {radius} px round and the configured radius is {} px",
            cfg.corner_radius
        );
    }
}

/// **The controls' bottom rim is on the screen** — the strip's foot does not
/// eat it.
///
/// The strip's **foot** is drawn after the controls: it covers the tabs' square
/// bottom corners with the strip's own surface. A control whose band runs into
/// that foot therefore loses its **bottom rim**.
///
/// So a control of the row ends **where the foot begins**, and all four sides
/// of its frame are painted.
#[test]
fn the_shell_controls_end_where_the_strips_foot_begins() {
    let labels = vec![emuterra_session::tr!("local-shell.default")];
    let (_chrome, map, cfg, layout) = the_tab_row_and_strip(&labels, None);
    // The foot is the strip's bottom rows: `max(crown, border_px)`, the same
    // number the foot painter uses.
    let foot = cfg.corner_radius.max(cfg.border_px);
    let foot_top = layout.tab_bar.y + layout.tab_bar.h - foot;

    for (name, spot) in [
        ("the shell selector", map.shell_choice.as_ref()),
        ("New local shell", map.new_tab.as_ref()),
    ] {
        let band = spot.unwrap_or_else(|| panic!("{name} is on the row")).band;
        assert!(
            band.y + band.h <= foot_top + 0.01,
            "{name} runs into the strip's foot (its band ends at {}, the foot begins at {}): \
             its bottom rim would be painted over",
            band.y + band.h,
            foot_top
        );
    }
}

/// **The two controls' rims are the same width** — one row, one frame.
#[test]
fn the_shell_controls_share_one_rim_width() {
    let labels = vec![emuterra_session::tr!("local-shell.default")];
    let (chrome, map, _cfg) = the_tab_row(&labels, None);

    let mut widths = Vec::new();
    for spot in [map.shell_choice.as_ref(), map.new_tab.as_ref()] {
        let band = spot.expect("the control is on the row").band;
        let rim = the_rects_inside(&chrome, band)
            .into_iter()
            .find(|(_, _, _, _, border, _)| *border > 0.0)
            .unwrap_or_else(|| panic!("the control at {band:?} has no rim"));
        widths.push(rim.4);
    }
    assert!(
        (widths[0] - widths[1]).abs() < 0.01,
        "the two controls' rims are {widths:?} px wide — one row, one frame"
    );
}

/// **The shell row's rim is even at 150 %** — the same frame at another size.
#[test]
fn the_shell_controls_carry_one_even_rim_at_every_scale() {
    for scale in [1.0_f32, 1.5_f32] {
        let mut settings = settings();
        settings
            .set("ui.ui_scale", &format!("{scale}"))
            .expect("the interface's scale is a setting");
        let labels = vec![emuterra_session::tr!("local-shell.default")];
        let (chrome, map, cfg) = the_tab_row_of(&labels, None, settings);
        let tokens = emuterra_ui::look::FormTokens::from(&cfg);
        assert!(
            (tokens.hairline - scale).abs() < 0.01,
            "at {scale} the hairline is {} px",
            tokens.hairline
        );

        for (name, spot) in [
            ("the shell selector", map.shell_choice.as_ref()),
            ("New local shell", map.new_tab.as_ref()),
        ] {
            let band = spot.unwrap_or_else(|| panic!("{name} is on the row")).band;
            let inside = the_rects_inside(&chrome, band);

            // The **bevel** is gone at this scale too.
            let bevels: Vec<_> = inside
                .iter()
                .filter(|(_, _, w, h, border, _)| {
                    *border <= 0.0 && (*w <= cfg.border_px + 0.01 || *h <= cfg.border_px + 0.01)
                })
                .collect();
            assert!(
                bevels.is_empty(),
                "at {scale} {name} is drawn with a bevel: {bevels:?}"
            );

            // And it is **one** rim, of the hairline's width, on all four sides.
            let rims: Vec<_> = inside
                .iter()
                .filter(|(_, _, _, _, border, _)| *border > 0.0)
                .collect();
            assert_eq!(
                rims.len(),
                1,
                "at {scale} {name} has {} rims: {inside:?}",
                rims.len()
            );
            let (_, _, _, _, border, radius) = rims[0];
            assert!(
                (border - tokens.hairline).abs() < 0.01,
                "at {scale} {name}'s rim is {border} px wide and the token table says {} px",
                tokens.hairline
            );
            assert!(
                (radius - cfg.corner_radius).abs() < 0.01,
                "at {scale} {name}'s corners are {radius} px round and the configured radius is {} px",
                cfg.corner_radius
            );
        }
    }
}

/// **The keyboard's ring is the accent** on the shell row's controls.
///
/// The focus ring is the accent colour, `cfg.accent`. A ring in another colour
/// is a fault.
#[test]
fn the_shell_controls_focus_ring_is_the_accent() {
    let labels = vec![emuterra_session::tr!("local-shell.default")];
    // The keyboard is on the shell selector: the tab cursor's first stop after
    // the tabs themselves.
    let (chrome, map, cfg) = the_tab_row(&labels, Some(0));
    let band = map
        .shell_choice
        .as_ref()
        .expect("the shell selector is on the row")
        .band;

    let rings: Vec<_> = chrome
        .rects
        .iter()
        .filter(|rect| {
            (rect.x - band.x).abs() < 1.0
                && (rect.y - band.y).abs() < 1.0
                && (rect.w - band.w).abs() < 1.0
                && (rect.h - band.h).abs() < 1.0
                && rect.border > 0.0
        })
        .collect();
    assert!(
        rings.iter().any(|rect| rect.border_color == cfg.accent),
        "the shell selector's focus ring is not the accent: {rings:?}"
    );
}

/// Wide enough for the shell selector, new-shell control and at least one minimum-width tab.
const WINDOW: (u32, u32) = (1200, 800);
/// A window narrow enough that the tabs cannot all fit, but not too narrow to use.
const NARROW: (u32, u32) = (560, 420);

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application with **twelve** local shells in twelve tabs, one frame drawn.
fn an_app_of_twelve(size: (u32, u32)) -> TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    );
    crate::shell_ready::wait_for_shell_ready("tab-scroll shell 0", || {
        app.tick();
        app.pane_has_output(0)
    });
    for _ in 1..12 {
        assert!(app.open_local_tab(), "a local shell could not be opened");
        let pane = app.pane_count() - 1;
        crate::shell_ready::wait_for_shell_ready("a newly opened tab-scroll shell", || {
            app.tick();
            app.pane_has_output(pane)
        });
    }
    app.refresh_hits(size);
    app
}

/// Puts the strip's window back at the **first** session tab.
///
/// A fresh window opens on its **last** tab — the one the person just opened — and the
/// strip scrolls to it, so a test that wants to walk from the left edge says so. The
/// walk is the wheel's own function, and a large negative step clamps at the floor.
fn show_the_first_tab(app: &mut TerminalApp) {
    app.scroll_tabs_by(-1000);
    app.refresh_hits(WINDOW);
    assert_eq!(app.tab_scroll(), 0, "the strip is at its first window");
}

/// **Twelve tabs reach the minimum and the arrows appear.**
#[test]
fn twelve_tabs_reach_the_minimum_and_the_arrows_appear() {
    let app = an_app_of_twelve(WINDOW);
    let map = app.hit_map();
    assert!(
        map.tab_scroll_left.is_some() && map.tab_scroll_right.is_some(),
        "the arrows appear because the tabs do not fit at the minimum"
    );
    assert!(map.tab_scroll_max > 0, "the strip has somewhere to scroll");
    assert!(
        map.tabs.len() < app.tab_count(),
        "the window shows fewer tabs than the strip holds — that is why it scrolls"
    );
    for spot in &map.tabs {
        if spot.hit == Hit::Tab(0) {
            continue; // the pinned Home tab is narrower than a session tab
        }
        assert!(
            spot.band.w + 0.01 >= tab_min_width(),
            "a session tab at {} px is narrower than the minimum {}",
            spot.band.w,
            tab_min_width()
        );
        assert!(
            spot.band.w <= tab_max_width() + 0.01,
            "a tab at {} px is wider than the maximum {}",
            spot.band.w,
            tab_max_width()
        );
    }
}

#[test]
fn shell_selector_and_new_local_shell_control_are_right_aligned() {
    let app = an_app_of_twelve(WINDOW);
    let map = app.hit_map();
    let shell = map.shell_choice.as_ref().expect("shell selector").band;
    let new_shell = map.new_tab.as_ref().expect("new local shell control").band;

    assert!(
        shell.x + shell.w + 8.0 <= new_shell.x + 0.01,
        "the selector precedes the action with an 8 px gap"
    );
    assert_eq!(shell.y, new_shell.y, "controls share the tab row");
    assert_eq!(shell.h, new_shell.h, "controls match the tab height");
    let tab_bar = app.layout_for(WINDOW).tab_bar;
    assert!(
        ((tab_bar.x + tab_bar.w) - (new_shell.x + new_shell.w) - 8.0).abs() < 0.01,
        "New local shell keeps its 8 px right margin"
    );
    assert!(
        new_shell.w >= 100.0,
        "the action has room for its label and terminal icon"
    );
    assert!(
        map.tabs
            .iter()
            .map(|spot| spot.band.x + spot.band.w)
            .all(|right| right <= shell.x),
        "session tabs end before the right-aligned shell controls"
    );
}

/// **Every tab is reachable** by moving the window — none is past an edge nothing
/// scrolls.
#[test]
fn every_tab_is_reachable_by_the_wheel_and_the_arrows() {
    let mut app = an_app_of_twelve(WINDOW);
    show_the_first_tab(&mut app);
    let count = app.tab_count();
    let mut seen: Vec<usize> = Vec::new();
    for spot in &app.hit_map().tabs {
        if let Hit::Tab(i) = spot.hit {
            seen.push(i);
        }
    }
    // Walk the window to the right until it cannot move, collecting every tab it
    // shows. The first move is the one the wheel's notch makes; the rest are the
    // right arrow's steps.
    while app.scroll_tabs_by(1) {
        app.refresh_hits(WINDOW);
        for spot in &app.hit_map().tabs {
            if let Hit::Tab(i) = spot.hit {
                seen.push(i);
            }
        }
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen,
        (0..count).collect::<Vec<_>>(),
        "every tab must be reachable, including the ones past the first window"
    );
    assert!(
        app.hit_map().tab_scroll > 0,
        "the walk actually moved the strip"
    );
}

/// **The arrows move exactly one tab**, and a **held** press repeats one tab per
/// [`TAB_SCROLL_REPEAT_MS`] step rather than all at once.
///
/// ## Why this test drives the clock instead of sleeping
///
/// The repeat's interval is the app's own constant, and the app's clock is a
/// `std::time::Instant` read inside `tick`.
///
/// So the sleeps are gone. The test asks the app **when** its next step is due
/// ([`TerminalApp::tab_scroll_hold_deadline_for_test`]) and stands one millisecond
/// before it, on it, and between it and the next one
/// ([`TerminalApp::tick_held_arrows_at`]). That asserts *more* than the sleep did —
/// the step is bounded on both sides rather than "at least one step happened, and no
/// second one did" — and no number in this file can drift from the app: the interval
/// is read from [`emuterra_ui::app::TAB_SCROLL_REPEAT_MS`].
///
/// [`TAB_SCROLL_REPEAT_MS`]: emuterra_ui::app::TAB_SCROLL_REPEAT_MS
#[test]
fn the_arrows_move_one_tab_and_a_held_press_repeats() {
    let mut app = an_app_of_twelve(WINDOW);
    show_the_first_tab(&mut app);
    let map = app.hit_map();
    let right = map.tab_scroll_right.expect("the right arrow").band;
    let at = (right.x + right.w * 0.5, right.y + right.h * 0.5);
    // The step the app repeats at, taken from the app and not typed here.
    let step = Duration::from_millis(emuterra_ui::app::TAB_SCROLL_REPEAT_MS);

    assert_eq!(app.tab_scroll(), 0);
    app.click_at(at.0, at.1);
    assert_eq!(app.tab_scroll(), 1, "a click moves the window by one tab");

    // The hold is running and it says when its next step is due: the click above was
    // the press's own step, so this is the **repeat**.
    let before = app.tab_scroll();
    let due = app
        .tab_scroll_hold_deadline_for_test()
        .expect("a held arrow has a next step due");

    // One millisecond before it is due, the repeat has **not** fired: that is what
    // "the repeat is timed" means, and it is checked one tick short of the step
    // rather than one sleep short of it.
    assert!(
        !app.tick_held_arrows_at(due - Duration::from_millis(1)),
        "the repeat fired before its step was due"
    );
    assert_eq!(
        app.tab_scroll(),
        before,
        "a tick before the step moved the window"
    );

    // On the instant it is due, it fires — and it fires **one** tab.
    assert!(
        app.tick_held_arrows_at(due),
        "the repeat did not fire when it was due"
    );
    assert_eq!(
        app.tab_scroll(),
        before + 1,
        "a held press repeats exactly one tab per step"
    );

    // A second tick at the same instant, and one half a step later, are not steps:
    // the repeat is timed, not once per frame.
    let fired = app.tab_scroll();
    assert!(
        !app.tick_held_arrows_at(due),
        "a second tick at the same instant repeated"
    );
    assert!(
        !app.tick_held_arrows_at(due + step / 2),
        "a tick between two steps repeated: the repeat is not once per frame"
    );
    assert_eq!(
        app.tab_scroll(),
        fired,
        "a tick between two steps moved the window"
    );

    // The next step is due exactly one interval after the one that fired, so the rate
    // is the app's constant and not whatever the loop happens to tick at; and it
    // fires, so a held arrow keeps repeating for as long as it is held.
    assert_eq!(
        app.tab_scroll_hold_deadline_for_test(),
        Some(due + step),
        "the next step is not one interval after the last"
    );
    assert!(
        app.tick_held_arrows_at(due + step),
        "the held arrow stopped repeating after its first step"
    );
    assert_eq!(
        app.tab_scroll(),
        fired + 1,
        "the held arrow repeats one tab per step, and only one"
    );
    let released = app.tab_scroll();

    // Release stops it — at any later instant, not only before the next step.
    app.on_button_released();
    assert_eq!(
        app.tab_scroll_hold_deadline_for_test(),
        None,
        "a released arrow still holds a deadline"
    );
    assert!(
        !app.tick_held_arrows_at(due + step * 10),
        "the released arrow fired"
    );
    assert_eq!(
        app.tab_scroll(),
        released,
        "an arrow that kept repeating after the release would be a button nobody could stop"
    );

    // The left arrow goes back one...
    app.refresh_hits(WINDOW);
    let left = app.hit_map().tab_scroll_left.expect("the left arrow").band;
    app.click_at(left.x + left.w * 0.5, left.y + left.h * 0.5);
    assert_eq!(
        app.tab_scroll(),
        released - 1,
        "the left arrow moves the window back one"
    );

    // ... and a repeat that cannot move ends instead of leaving a timer behind: at
    // the first tab the left arrow's step is due, does not move, and clears the hold.
    app.on_button_released();
    show_the_first_tab(&mut app);
    app.refresh_hits(WINDOW);
    let left = app.hit_map().tab_scroll_left.expect("the left arrow").band;
    app.click_at(left.x + left.w * 0.5, left.y + left.h * 0.5);
    assert_eq!(app.tab_scroll(), 0, "the first tab is the floor");
    let at_the_floor = app
        .tab_scroll_hold_deadline_for_test()
        .expect("the press still holds a deadline");
    assert!(
        !app.tick_held_arrows_at(at_the_floor),
        "the repeat moved the window past the first tab"
    );
    assert_eq!(
        app.tab_scroll_hold_deadline_for_test(),
        None,
        "a repeat that cannot move left a timer running"
    );
}

/// **The active tab is scrolled into view** whenever it changes.
#[test]
fn the_active_tab_is_scrolled_into_view() {
    let mut app = an_app_of_twelve(WINDOW);
    let last = app.tab_count() - 1;

    // A click on a tab that is currently **off** the window: the strip must scroll
    // to it.
    assert!(app.select_tab(last));
    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tabs.iter().any(|s| s.hit == Hit::Tab(last)),
        "the last tab is not in the window after being selected"
    );

    // Back to the first: the strip follows the other way.
    assert!(app.select_tab(0));
    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tabs.iter().any(|s| s.hit == Hit::Tab(0)),
        "the Home tab cannot be scrolled away"
    );

    // And a **closed** tab leaves the strip showing the tab that took its place.
    assert!(app.select_tab(last));
    app.refresh_hits(WINDOW);
    let before = app.pane_count();
    assert!(app.close_pane(before - 1), "the last tab closed");
    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tabs.iter().any(|s| s.hit == Hit::Tab(app.active_tab())),
        "the strip shows the tab that took the closed one's place"
    );
}

/// **No tab is half drawn or hit outside its band**: a tab's rectangle is wholly in
/// the strip, and its centre is the tab.
#[test]
fn no_tab_is_drawn_outside_the_strip_or_half_a_target() {
    let mut app = an_app_of_twelve(WINDOW);
    for _ in 0..3 {
        app.scroll_tabs_by(1);
    }
    app.refresh_hits(WINDOW);
    let bar = app.layout_for(WINDOW).tab_bar;
    let map = app.hit_map();
    assert!(!map.tabs.is_empty());
    for spot in &map.tabs {
        let b = spot.band;
        assert!(b.x + 0.01 >= bar.x, "a tab starts left of the strip: {b:?}");
        assert!(
            b.x + b.w <= bar.x + bar.w + 0.01,
            "a tab ends right of the strip: {b:?} in {bar:?}"
        );
        assert!(
            (b.y - bar.y).abs() < 0.01 && (b.h - bar.h).abs() < 0.01,
            "a tab is not the strip's own height: {b:?}"
        );
        assert!(b.w >= 1.0, "a tab with no width is not a target");
        assert_eq!(
            map.hit_test(b.x + b.w * 0.5, b.y + b.h * 0.5),
            spot.hit,
            "the middle of a drawn tab is not the tab"
        );
        // The gap either side belongs to no tab — and in particular not to this one.
        assert_ne!(
            map.hit_test(b.x + b.w + 1.0, b.y + b.h * 0.5),
            spot.hit,
            "a tab is clickable past its right edge"
        );
    }
    // And a tab the window scrolled to is closed by its own cross, not by the tab
    // next to it: the crosses come from the same plan, and a cross is **inside its
    // tab's band** — never half a target hanging over the next tab or the strip's
    // edge.
    for close in &map.tab_closes {
        assert!(
            close.band.x >= bar.x && close.band.x + close.band.w <= bar.x + bar.w + 0.01,
            "a cross runs off the strip: {:?}",
            close.band
        );
        let Hit::TabClose(index) = close.hit else {
            unreachable!()
        };
        let tab = map
            .tabs
            .iter()
            .find(|spot| spot.hit == Hit::Tab(index))
            .expect("a visible cross belongs to a visible tab")
            .band;
        assert!(
            close.band.x >= tab.x - 0.01 && close.band.x + close.band.w <= tab.x + tab.w + 0.01,
            "a cross is not inside its own tab: {:?} in {tab:?}",
            close.band
        );
        assert_eq!(
            map.hit_test(
                close.band.x + close.band.w * 0.5,
                close.band.y + close.band.h * 0.5
            ),
            close.hit,
            "a visible cross is not the target at its own centre"
        );
    }
}

/// **The wheel over the tab bar moves the tabs and not the terminal.**
#[test]
fn the_wheel_over_the_tab_bar_never_scrolls_the_terminal() {
    let mut app = an_app_of_twelve(WINDOW);
    show_the_first_tab(&mut app);
    // Some history, so a terminal scroll would be visible as a viewport offset.
    crate::shell_ready::wait_for_shell_ready("the twelve local tab shells", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.apply(emuterra_ui::app::Action::Write(b"seq 1 300\r".to_vec()));
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while std::time::Instant::now() < until {
        app.tick();
        if app.pane_contains(app.active_index().unwrap(), "300") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let bar = app.layout_for(WINDOW).tab_bar;
    let over_bar = (bar.x + bar.w - 60.0, bar.y + bar.h * 0.5);
    app.on_pointer_moved(over_bar.0, over_bar.1);
    let viewport = app.viewport_top();
    let before = app.tab_scroll();

    // `terminal.wheel_lines` is 3 by default and `on_wheel` receives **lines**, so a
    // full notch is three of them — and it must move **one** tab, not three.
    let per_notch = settings().int_or_default("terminal.wheel_lines").max(1) as f32;
    assert!(app.on_wheel(-per_notch), "the strip took the wheel");

    assert_eq!(
        app.viewport_top(),
        viewport,
        "the wheel over the tabs scrolled the terminal behind them"
    );
    assert_eq!(
        app.tab_scroll(),
        before + 1,
        "and the tabs moved one notch's worth — one tab"
    );
    // A partial notch (a touchpad) still moves one tab rather than rounding to none.
    assert!(app.on_wheel(-0.2));
    assert_eq!(app.tab_scroll(), before + 2);
}

/// **A panel over the bar takes the wheel first**: the strip does not move under a
/// menu a person is reading.
#[test]
fn the_wheel_does_not_move_the_tabs_under_an_open_menu() {
    let mut app = an_app_of_twelve(WINDOW);
    assert!(app.open_tab_menu(1), "the first session tab's menu");
    let bar = app.layout_for(WINDOW).tab_bar;
    app.on_pointer_moved(bar.x + bar.w * 0.5, bar.y + bar.h * 0.5);
    let before = app.tab_scroll();
    app.on_wheel(-1.0);
    assert_eq!(
        app.tab_scroll(),
        before,
        "the tab strip moved under an open menu"
    );
}

/// **A narrow window still leaves a usable tab and the arrows.**
#[test]
fn a_narrow_window_still_leaves_a_tab_and_the_arrows() {
    let app = an_app_of_twelve(NARROW);
    let map = app.hit_map();
    let bar = app.layout_for(NARROW).tab_bar;
    assert!(map.tab_scroll_left.is_some(), "the left arrow is there");
    assert!(map.tab_scroll_right.is_some(), "the right arrow is there");
    assert!(
        !map.tabs.is_empty(),
        "a strip too narrow for its tabs must still show one"
    );
    for spot in &map.tabs {
        assert!(spot.band.w >= 1.0);
        assert!(
            spot.band.x + spot.band.w <= bar.x + bar.w + 0.01,
            "a tab runs off a narrow strip: {:?}",
            spot.band
        );
    }
}

/// **A tab the strip scrolled to is clickable**: the hit target travels with the
/// window, so the tab a person sees is the tab a click selects.
#[test]
fn a_tab_scrolled_into_the_window_is_the_tab_a_click_selects() {
    let mut app = an_app_of_twelve(WINDOW);
    show_the_first_tab(&mut app);
    // Scroll far enough that at least one tab has moved.
    assert!(app.scroll_tabs_by(2));
    app.refresh_hits(WINDOW);
    let spot = app
        .hit_map()
        .tabs
        .iter()
        .find(|s| matches!(s.hit, Hit::Tab(i) if i != app.active_tab()))
        .cloned()
        .expect("a tab other than the active one is visible");
    let Hit::Tab(expected) = spot.hit else {
        unreachable!()
    };
    app.click_at(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(app.active_tab(), expected);
}

/// **A window opens showing the tab it is on**, even when the strip is scrolled.
///
/// The first frame is a **resize** from no window at all, and a strip that started at
/// the left edge would hide the session the person just opened.
#[test]
fn the_first_frame_shows_the_tab_the_window_is_on() {
    let app = an_app_of_twelve(WINDOW);
    let map = app.hit_map();
    assert!(
        map.tabs
            .iter()
            .any(|spot| spot.hit == Hit::Tab(app.active_tab())),
        "the active tab is outside the first frame's strip"
    );
    assert!(map.tab_scroll > 0, "the strip had to scroll to show it");
}

/// **The strip's keyboard cursor is scrolled into view**, so `Right` can walk onto a
/// tab the window had left past its edge.
///
/// The cursor is not the active tab, so this is a second rule and not the active
/// tab's: a focus ring drawn off the strip would be a keyboard that can reach a tab
/// nobody can see.
#[test]
fn the_strips_keyboard_cursor_is_scrolled_into_view() {
    let mut app = an_app_of_twelve(WINDOW);
    show_the_first_tab(&mut app);
    let count = app.tab_count();
    let right = emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Right,
        ctrl: false,
        shift: false,
        alt: false,
    };
    let active = app.active_tab();
    for _ in 0..count {
        assert!(app.tabs_press(right), "the strip took Right");
        let cursor = app.tab_cursor().expect("the cursor is on a tab");
        let map = app.refresh_hits(WINDOW);
        assert!(
            map.tabs.iter().any(|spot| spot.hit == Hit::Tab(cursor)),
            "the cursor is on tab {cursor} and the strip does not show it"
        );
    }
    assert_eq!(
        app.active_tab(),
        active,
        "moving the cursor did not change which tab is showing"
    );
}
