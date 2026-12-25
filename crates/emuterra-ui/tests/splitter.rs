//! The splitter: the sidebar's edge is a drag handle, a double click collapses it, and both
//! survive a restart.
//!
//! ## What was missing
//!
//! The layout had a `splitter` band and a `Hit::Splitter` and nothing else.
//! `ui.sidebar_width` was a number in a file that no one could change with a mouse: the
//! window opened at the width it always opens at, for ever, and `chrome.rs` bounded it with
//! a **literal** `0.6` that the schema had no key for.
//!
//! ## What is pinned here
//!
//! * the **geometry**: the hit zone is centred on the edge, and a drag is clamped by the
//!   schema's own range for `ui.sidebar_width` and by `ui.sidebar_max_fraction`;
//! * the **one rule about writing**: a drag writes nothing and a release writes the width —
//!   into the file `emt config set` writes, read back through `Settings::load`;
//! * the **collapse**: a double click and a click on the already-open side tab, the width it
//!   comes back to, and that `ui.sidebar_collapsed` survives a restart;
//! * the **one key that must never put the keyboard in a field nobody can see**:
//!   `Ctrl+Shift+S` expands a collapsed sidebar before it focuses the filter.
//!
//! ## Why the write test uses a temp directory
//!
//! Because the claim is that the window and the CLI write **the same file**.
//! `Settings::update` is the CLI's own call (`crates/emuterra-cli/src/cmd_config.rs`), it
//! takes the file lock and it writes only the keys that differ from the defaults — so a test
//! that wrote the file itself would be testing a second writer.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, Bindings, TerminalApp, SIDEBAR_AUTO_COLLAPSE_WIDTH};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};
use emuterra_ui::splitter::{
    pointer_icon, sidebar_limits, splitter_drag, splitter_hit, toggle_collapse, Axis, PointerIcon,
    Splitter,
};

/// A window big enough that `ui.sidebar_max_fraction` is what bounds the sidebar rather
/// than `ui.sidebar_width`'s own default.
const SIZE: (u32, u32) = (1400, 900);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled test font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> Bindings {
    Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// The application over `cfg`, with a tree and a local shell.
fn an_app_over(cfg: ChromeConfig) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "emuterra",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        cfg,
    )
    .with_tree(
        chrome::session_tree(&["gitlab-1".to_string(), "staging".to_string()], None),
        "emuterra",
    )
}

fn an_app() -> TerminalApp {
    an_app_over(a_config())
}

/// An application whose `persist` has a real file to write to.
fn an_app_with(settings_file: &std::path::Path) -> TerminalApp {
    an_app().with_settings_path(settings_file)
}

/// The splitter's own point, from the window's map — never a typed-in coordinate.
fn splitter_point(app: &TerminalApp) -> (f32, f32) {
    let map = app.hit_map();
    let spot = map.splitter.as_ref().expect("the splitter is on screen");
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// A side tab's point, from the map.
fn side_tab_point(app: &TerminalApp, tab: chrome::SideTab) -> (f32, f32) {
    let map = app.hit_map();
    let spot = map
        .side_tabs
        .iter()
        .find(|s| s.hit == Hit::SideTab(tab))
        .unwrap_or_else(|| panic!("{tab:?} is not in the strip: {:?}", map.side_tabs));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// `Ctrl+Shift+S`, the session browser's key.
fn ctrl_shift_s() -> Key {
    Key {
        code: KeyCode::Char('s'),
        shift: true,
        ctrl: true,
        alt: false,
    }
}

/// `a` and `b` are the same number, as far as this crate's `f32` arithmetic is concerned.
///
/// `ui.sidebar_max_fraction` is `0.6` as an `f32`, and `1400 × 0.6f32` is `840.00003`, not
/// `840`. Asserting `== 840.0` would be asserting on the formatter, not on the rule — so
/// the rule is asserted with a tolerance a hundredth of a pixel wide, which is far below
/// anything a person can see and far above the error.
#[track_caller]
fn assert_near(a: f32, b: f32, what: &str) {
    assert!(
        (a - b).abs() < 0.01,
        "{what}: got {a}, expected {b} (a difference of {})",
        (a - b).abs()
    );
}

// ── 1. the geometry ──────────────────────────────────────────────────────────

#[test]
fn the_hit_zone_is_centred_on_the_edge() {
    // `ui.splitter_hit_px` is 6, so three pixels either side of the edge. The edge itself is
    // the **boundary** between the sidebar and the terminal: a zone that started there would
    // be a zone the pointer reaches only after it has left the sidebar.
    let s = Splitter {
        axis: Axis::Vertical,
        at: 348.0,
        min: 188.0,
        max: 868.0,
        hit_px: 6.0,
    };
    for inside in [345.0, 348.0, 351.0] {
        assert!(
            splitter_hit(&s, inside),
            "{inside} is within 3 px of the edge at {} and is not over the splitter",
            s.at
        );
    }
    for outside in [344.0, 352.0] {
        assert!(
            !splitter_hit(&s, outside),
            "{outside} is {outside} and the edge is {}, so it is more than 3 px away",
            s.at
        );
    }
    // The zone travels with the edge: it is not a band measured from the left of the window.
    let moved = Splitter { at: 600.0, ..s };
    assert!(!splitter_hit(&moved, 348.0));
    assert!(splitter_hit(&moved, 600.0));
}

#[test]
fn a_drag_is_clamped_by_the_schema() {
    let cfg = a_config();
    // `min(schema max, w × max_fraction)`. 1400 × 0.6 is 840, which is under the schema's own
    // 1200, so in **this** window the fraction is what binds.
    let (lo, hi) = sidebar_limits(
        1400.0,
        cfg.sidebar_width_min,
        cfg.sidebar_width_max,
        cfg.sidebar_max_fraction,
    );
    assert_near(lo, 160.0, "the schema's own minimum for ui.sidebar_width");
    assert_near(hi, 840.0, "1400 × 0.6 is below the schema's 1200");

    // In **edge** coordinates: the strip of side tabs is 28 px and sits first, so the
    // sidebar's right edge is 28 px right of where a sidebar-width would be.
    let strip = cfg.side_tab_width;
    let s = Splitter {
        axis: Axis::Vertical,
        at: strip + 320.0,
        min: strip + lo,
        max: strip + hi,
        hit_px: cfg.splitter_hit_px,
    };
    let width_of = |edge: f32| edge - strip;

    // Far left: the schema's 160, and not a negative width.
    assert_near(width_of(splitter_drag(&s, s.at, 0.0)), 160.0, "far left");
    assert_near(
        width_of(splitter_drag(&s, s.at, -9000.0)),
        160.0,
        "far off the left of the window",
    );
    // Far right: `min(1200, 0.6 × 1400)`.
    assert_near(
        width_of(splitter_drag(&s, s.at, 9999.0)),
        840.0,
        "far right",
    );
    // And a drag **inside** the range is the edge moved by the pointer, not snapped. `to`
    // is a pointer **x**, so a 400 px sidebar is `strip + 400`.
    assert_near(
        width_of(splitter_drag(&s, s.at, strip + 400.0)),
        400.0,
        "a drag right",
    );
    assert_near(
        width_of(splitter_drag(&s, s.at, strip + 200.0)),
        200.0,
        "a drag left",
    );
}

#[test]
fn the_max_fraction_is_a_setting_and_not_a_literal() {
    let mut s = emuterra_session::Settings::default();
    // The default width is 320, which `0.6 × 1400 = 840` does not bind — so the width is set
    // high as well, or the test would pass with the literal still in place.
    s.set("ui.sidebar_width", "1200")
        .expect("the schema has the key");
    s.set("ui.sidebar_max_fraction", "0.3")
        .expect("the schema has the key");
    let cfg = ChromeConfig::from_settings(&s);
    assert_eq!(cfg.sidebar_max_fraction, 0.3);

    let l = chrome::layout(SIZE, &cfg);
    assert_near(
        l.sidebar.w,
        420.0,
        "1400 × 0.3 is 420, and a literal 0.6 left in the layout would have given 840",
    );
    let (lo, hi) = sidebar_limits(
        1400.0,
        cfg.sidebar_width_min,
        cfg.sidebar_width_max,
        cfg.sidebar_max_fraction,
    );
    assert_near(lo, 160.0, "the schema's minimum");
    assert_near(hi, 420.0, "1400 × 0.3");
    // The default, so the shipped window is not changed by the presence of the key.
    assert_eq!(a_config().sidebar_max_fraction, 0.6);
    assert_near(
        chrome::layout(SIZE, &a_config()).sidebar.w,
        320.0,
        "the default sidebar",
    );
}

// ── 2. the write happens on the release, into the CLI's file ──────────────────

#[test]
fn releasing_the_splitter_writes_the_file_the_cli_reads() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let mut app = an_app_with(&file);
    app.refresh_hits(SIZE);
    let before = app.layout_for(SIZE).sidebar.w;

    let (sx, sy) = splitter_point(&app);
    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - 160.0, sy);
    app.on_button_released();

    let after = app.layout_for(SIZE).sidebar.w;
    assert!(
        after < before,
        "the drag did not narrow the sidebar ({before} -> {after})"
    );
    let written = emuterra_session::Settings::load(&file).expect("the file the window wrote");
    assert_eq!(
        written.get_num("ui.sidebar_width"),
        Some(after.round()),
        "the width in the file is not the width on the screen"
    );
}

#[test]
fn a_drag_writes_nothing_until_release() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    // The CLI's own write, so the file exists and holds one key before the drag starts.
    emuterra_session::Settings::update(&file, "ui.sidebar_width", "320")
        .expect("the file is written");
    let bytes_before = std::fs::read(&file).expect("the file is readable");

    let mut app = an_app_with(&file);
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - 100.0, sy);
    app.on_pointer_moved(sx - 140.0, sy);

    // The width is live — a file write per mouse event is a disk write per mouse event.
    assert!(
        app.layout_for(SIZE).sidebar.w < 320.0,
        "the sidebar did not follow the pointer while the button was down"
    );
    assert_eq!(
        std::fs::read(&file).expect("the file is readable"),
        bytes_before,
        "the file changed during the drag"
    );
    assert_eq!(
        emuterra_session::Settings::load(&file)
            .expect("the file loads")
            .get_num("ui.sidebar_width"),
        Some(320.0),
        "a read of the file mid-drag sees the new width"
    );

    app.on_button_released();
    assert_ne!(
        std::fs::read(&file).expect("the file is readable"),
        bytes_before,
        "the release wrote nothing, so the width is lost at the next start"
    );
}

#[test]
fn a_window_with_no_settings_file_says_so_rather_than_writing_one() {
    // Every test that builds an application without a settings path is this case, and the
    // note is the only place a person would be told their width is not remembered.
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - 100.0, sy);
    app.on_button_released();
    assert_eq!(app.note, "settings not saved: no settings file");
}

// ── 3. the collapse ─────────────────────────────────────────────────────────

#[test]
fn a_double_click_collapses_the_sidebar_and_the_open_side_tab_restores_the_width() {
    // The restore is **not** a second double click on the splitter: a collapsed sidebar has no
    // edge, so there is no splitter on screen to double click
    // (`a_collapsed_sidebar_has_no_splitter_left_to_drag`).
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let open = app.layout_for(SIZE).sidebar.w;
    assert!(open > 0.0, "the sidebar starts open");
    let (sx, sy) = splitter_point(&app);

    assert_eq!(app.double_click_at(sx, sy), Hit::Splitter);
    assert!(
        app.sidebar_is_collapsed(),
        "the double click did not collapse it"
    );
    let closed = app.layout_for(SIZE);
    assert_eq!(closed.sidebar.w, 0.0, "a collapsed sidebar is still drawn");
    assert_eq!(
        closed.quick_connect.w, 0.0,
        "and the quick-connect field goes with it"
    );
    assert!(
        !closed.side_tabs.is_empty(),
        "the side tabs are supposed to **stay**"
    );
    assert!(
        closed.terminal.w > open,
        "the terminal did not get the sidebar's room back"
    );

    // And back again, to the width it had — not to zero and not to the default.
    let (tx, ty) = side_tab_point(&app, chrome::SideTab::Sessions);
    app.click_at(tx, ty);
    assert!(
        !app.sidebar_is_collapsed(),
        "the side tab did not bring it back"
    );
    assert_near(
        app.layout_for(SIZE).sidebar.w,
        open,
        "the sidebar came back at a different width",
    );
    assert_near(
        app.sidebar_restore_width(),
        open,
        "and the remembered width is not the one it had",
    );
}

#[test]
fn a_collapsed_sidebar_has_no_splitter_left_to_drag() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.double_click_at(sx, sy);
    app.refresh_hits(SIZE);
    // A collapsed sidebar leaves only the small visible **handle** (Files
    // redesign, part 8), never the full-height drag edge.
    assert!(
        app.hit_map()
            .splitter
            .is_none_or(|spot| spot.band.h < SIZE.1 as f32 * 0.5),
        "a collapsed sidebar still offers a drag handle, so a drag across the edge would \\
         open it by accident"
    );
}

/// A **collapsed** column publishes no rows.
///
/// The auto-collapse rule closes the column below the design's working width,
/// and the capture hit map then named every tree row with `w=0.0`: a driver
/// that centres a click on such a row computes `x + 0/2` and presses the
/// column's left edge, which is the side-tab strip. The rows are not drawn and
/// not clickable, so they are not targets — and a target that cannot be met is
/// worse than no target, because the run that reports a click on it reports its
/// intent and not its result.
///
/// The way back in stays in the map: the **side tab** is drawn and is a target,
/// and the test checks it, so dropping the rows is not dropping the tree.
#[test]
fn a_collapsed_sidebar_publishes_no_row_targets() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    assert!(
        !map.tree_rows.is_empty(),
        "the fixture's tree has rows while the column is open"
    );

    let (sx, sy) = splitter_point(&app);
    app.double_click_at(sx, sy);
    app.refresh_hits(SIZE);
    let map = app.hit_map();
    assert!(
        map.tree_rows.is_empty(),
        "the closed column still names {} row target(s): {:?}",
        map.tree_rows.len(),
        map.tree_rows
            .iter()
            .map(|spot| spot.band.w)
            .collect::<Vec<_>>()
    );
    assert!(
        map.tree_dots.is_empty()
            && map.tree_badges.is_empty()
            && map.tree_tags.is_empty()
            && map.tree_twisties.is_empty(),
        "the row's marks are targets of a column that is not drawn"
    );
    assert!(
        map.sidebar_filter.is_none(),
        "the filter's row is drawn inside the closed column"
    );

    // The point the map used to name is answered by something that is really
    // there — and it is never a row of a column that is not drawn.
    let l = app.layout_for(SIZE);
    let at = (l.side_tabs.x + l.side_tabs.w * 0.5, l.sidebar.y + 2.0);
    assert!(
        !matches!(map.hit_test(at.0, at.1), Hit::TreeRow(_)),
        "a click in the closed column still answers a tree row"
    );
    assert!(
        map.side_tabs
            .iter()
            .any(|spot| spot.band.w > 0.0 && !spot.band.is_empty()),
        "the rail a driver clicks to open the column is not in the map"
    );

    // The accessibility tree answers the same question the frame does: a node a
    // reader can land on while nothing is drawn is the same defect one sense
    // further along.
    let tree = app.a11y_snapshot(SIZE);
    let rows: Vec<Hit> = tree
        .nodes
        .iter()
        .map(|(hit, _)| *hit)
        .filter(|hit| matches!(hit, Hit::TreeRow(_)))
        .collect();
    assert!(
        rows.is_empty(),
        "a closed column published {} tree row(s) as clickable: {rows:?}",
        rows.len()
    );

    // And the rows come back with the column — the fix is "closed", not "never".
    let (tx, ty) = side_tab_point(&app, chrome::SideTab::Sessions);
    app.click_at(tx, ty);
    app.refresh_hits(SIZE);
    assert!(
        !app.hit_map().tree_rows.is_empty(),
        "the reopened column publishes no rows either"
    );
    let tree = app.a11y_snapshot(SIZE);
    assert!(
        tree.nodes
            .iter()
            .any(|(hit, _)| matches!(hit, Hit::TreeRow(_))),
        "the reopened tree is not clickable for a reader either"
    );
}

#[test]
fn a_click_on_the_open_side_tab_collapses_the_sidebar_too() {
    // Clicking a **different** tab still only switches — otherwise the strip could not be used at
    // all.
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (tx, ty) = side_tab_point(&app, chrome::SideTab::Tools);
    assert_eq!(app.click_at(tx, ty), Hit::SideTab(chrome::SideTab::Tools));
    assert!(
        !app.sidebar_is_collapsed(),
        "clicking a tab that was not open collapsed the sidebar instead of switching to it"
    );
    assert!(
        app.layout_for(SIZE).sidebar.w > 0.0,
        "the sidebar went away with the side-tab click"
    );

    let (tx, ty) = side_tab_point(&app, chrome::SideTab::Tools);
    app.click_at(tx, ty);
    assert!(
        app.sidebar_is_collapsed(),
        "clicking the open tab did not collapse the sidebar"
    );
}

#[test]
fn toggle_collapse_remembers_the_width_it_closed() {
    // The pure rule, so both directions can be read without a window: collapsing remembers,
    // expanding restores what was remembered.
    assert_eq!(
        toggle_collapse(false, 320.0, 260.0),
        (true, 320.0),
        "collapsing does not remember the width it closed"
    );
    assert_eq!(
        toggle_collapse(true, 0.0, 320.0),
        (false, 320.0),
        "expanding did not restore the remembered width"
    );
    // A caller that kept a width of its own is believed before the remembered one.
    assert_eq!(toggle_collapse(true, 200.0, 320.0), (false, 200.0));
}

#[test]
fn the_collapsed_state_survives_a_restart() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let mut app = an_app_with(&file);
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.double_click_at(sx, sy);
    assert!(app.sidebar_is_collapsed());

    let read_back = emuterra_session::Settings::load(&file).expect("the file the window wrote");
    assert_eq!(
        read_back.get_bool("ui.sidebar_collapsed"),
        Some(true),
        "the collapsed state was not written into the file the CLI writes"
    );

    // A **new** application over the file this one wrote: which is what the next launch of
    // the window does with it.
    let restarted = an_app_over(ChromeConfig::from_settings(&read_back));
    assert!(
        restarted.sidebar_is_collapsed(),
        "the restarted window is not collapsed, so the flag did not survive"
    );
    assert_eq!(
        restarted.layout_for(SIZE).sidebar.w,
        0.0,
        "the restarted window drew the sidebar open"
    );
    assert!(
        !restarted.layout_for(SIZE).side_tabs.is_empty(),
        "and the side tabs went with it"
    );
}

// ── 4. the one key that must not type into a field nobody can see ────────────

#[test]
fn ctrl_shift_s_expands_a_collapsed_sidebar_before_focusing_the_filter() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.double_click_at(sx, sy);
    app.refresh_hits(SIZE);
    assert!(app.sidebar_is_collapsed());

    assert_eq!(
        app.press(ctrl_shift_s()),
        Some(Action::ToggleFilter),
        "the session browser's key is not the filter binding"
    );
    let action = app.press(ctrl_shift_s()).expect("the key means something");
    assert!(!app.apply(action), "opening the filter closed the window");

    assert!(
        !app.sidebar_is_collapsed(),
        "Ctrl+Shift+S put the keyboard into a filter that is not on screen"
    );
    assert!(app.filter_is_open(), "and did not open the filter");
    assert!(
        app.layout_for(SIZE).sidebar.w > 0.0,
        "the window says the sidebar is open while the layout draws it collapsed"
    );
}

#[test]
fn ctrl_shift_s_does_not_collapse_a_sidebar_that_is_open() {
    // "It does not collapse: one key with two opposite meanings depending on state is a key
    // a person presses twice to find out which one they got".
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let action = app.press(ctrl_shift_s()).expect("the key means something");
    app.apply(action);
    assert!(!app.sidebar_is_collapsed());
    assert!(
        app.layout_for(SIZE).sidebar.w > 0.0,
        "the key collapsed a sidebar that was open"
    );
}

// ── 5. the pointer and the shape ────────────────────────────────────────────

#[test]
fn the_pointer_shape_follows_the_splitter() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);

    app.on_pointer_moved(sx, sy);
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::ColResize,
        "the pointer is on the splitter and does not say it can resize"
    );

    // And back: the terminal is not a splitter.
    let t = app.layout_for(SIZE).terminal;
    app.on_pointer_moved(t.x + t.w * 0.5, t.y + t.h * 0.5);
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::Default,
        "the pointer left the splitter and kept the resize shape"
    );

    // During a drag the pointer is usually **outside** the 6 px zone, and it must still be
    // a resize cursor for the whole gesture, or the edge appears to let go halfway.
    app.on_pointer_moved(sx, sy);
    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - 300.0, sy);
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::ColResize,
        "the shape went back to default in the middle of a drag"
    );
    // And the drag **owns** the shape: with the pointer 300 px away, it is the release
    // that hands it back — not the pointer happening to be over the splitter again.
    app.on_button_released();
    assert!(
        !app.is_dragging_the_splitter(),
        "the release did not end the drag"
    );
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::Default,
        "the drag still owns the cursor after the button came up"
    );
    app.on_pointer_moved(sx, sy);
    assert_eq!(
        app.pointer_shape(),
        PointerIcon::ColResize,
        "the shape did not come back over the splitter"
    );
}

#[test]
fn pointer_icon_is_a_table_and_not_a_coordinate_test() {
    assert_eq!(
        pointer_icon(&Hit::Splitter, false, false),
        PointerIcon::ColResize
    );
    assert_eq!(
        pointer_icon(&Hit::Splitter, true, false),
        PointerIcon::ColResize,
        "dragging answers the same question as hovering"
    );
    for hit in [
        Hit::Terminal,
        Hit::Nothing,
        Hit::SideTab(chrome::SideTab::Sessions),
        Hit::Tab(0),
        Hit::ToolbarButton(3),
    ] {
        assert_eq!(
            pointer_icon(&hit, false, false),
            PointerIcon::Default,
            "{hit:?} is not a splitter and must not claim to be one"
        );
    }
}

#[test]
fn the_hand_is_the_shape_over_a_url_and_the_drag_still_wins() {
    assert_eq!(
        pointer_icon(&Hit::Terminal, false, true),
        PointerIcon::Hand,
        "a URL is the one thing in the terminal the pointer acts on"
    );
    assert_eq!(
        pointer_icon(&Hit::Terminal, true, true),
        PointerIcon::ColResize,
        "a drag in progress owns the shape"
    );
}

// ── 6. the drag is live, and the PTY only hears about crossed cells ──────────

/// A sidebar width whose terminal lands as far from a cell boundary as the schema's range
/// allows, and how far it landed.
///
/// The next test moves the pointer by **a quarter of that gap, three times**, which
/// provably lands inside the same cell whatever the numbers happen to be. Without it the
/// test would be asserting about arithmetic that happened to fall well, and it would fail
/// about one run in twenty for no reason at all.
///
/// ## The `MARGIN` at each end, and why it is not laziness
///
/// The step must not run into the drag's **own** clamp: a width of 165 with a 2 px step
/// lands on the schema's 160 minimum, and the second move is then a clamped move rather
/// than a small one — which is how the first run of this test failed while reading like it
/// was about the guard. A quarter of the range in from each end leaves nowhere near either
/// limit, whatever the cell turns out to be.
fn a_mid_cell_width(cell: f32) -> (f32, f32) {
    const MARGIN_FRACTION: f32 = 0.25;
    let mut probe = a_config();
    let lo = probe.sidebar_width_min;
    let hi = probe
        .sidebar_width_max
        .min(SIZE.0 as f32 * probe.sidebar_max_fraction);
    let (lo, hi) = (
        lo + (hi - lo) * MARGIN_FRACTION,
        hi - (hi - lo) * MARGIN_FRACTION,
    );
    let mut best = (0.0f32, 0.0f32);
    let mut width = lo;
    while width <= hi {
        probe.sidebar_width = width;
        let frac = (chrome::layout(SIZE, &probe).terminal.w / cell).fract();
        let gap = frac.min(1.0 - frac);
        if gap > best.1 {
            best = (width, gap);
        }
        width += 0.5;
    }
    best
}

#[test]
fn a_drag_that_crosses_no_cell_boundary_sends_no_resize() {
    let mut app = an_app();
    let cell = app.metrics.cell_width.max(1.0);
    let (width, gap) = a_mid_cell_width(cell);
    assert!(
        gap >= 0.4,
        "no width in the schema's range puts the terminal 0.4 of a cell away from a \
         boundary (best gap {gap}), so this test could not say what it means"
    );
    app.chrome.sidebar_width = width;
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    // A **quarter** of the gap to the nearest boundary, so that three of them still land
    // inside the same cell — see `a_mid_cell_width`'s doc. The direction matters and is the
    // opposite of what the arithmetic looks like at first: moving the pointer **left**
    // narrows the sidebar, which **widens** the terminal, which moves the fraction towards
    // 1.
    let step = cell * gap * 0.25;

    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - step, sy);
    // This window has one pane, so the whole assertion is about its only entry.
    let applied = app.applied_grid();
    assert_eq!(applied.len(), 1, "this window has one pane: {applied:?}");
    assert!(
        applied[0].0 > 0,
        "the first drag never reached the PTY, so there is nothing to compare against"
    );

    // Three steps, then all the way back: none of them can cross a boundary.
    app.on_pointer_moved(sx - step * 3.0, sy);
    assert_eq!(
        app.applied_grid(),
        applied,
        "a drag that crossed no cell boundary resized the PTY anyway — every child's stty and \
         every full-screen program redraws on that signal"
    );
    app.on_pointer_moved(sx - step * 2.0, sy);
    assert_eq!(
        app.applied_grid(),
        applied,
        "dragging back a step resized the PTY"
    );
    app.on_pointer_moved(sx, sy);
    assert_eq!(
        app.applied_grid(),
        applied,
        "dragging back to where it started resized the PTY"
    );

    // And six whole cells **does** change it, which is what makes the three above a
    // statement about the guard rather than about a resize that never happens at all.
    app.on_pointer_moved(sx - cell * 6.0, sy);
    assert!(
        app.applied_grid()[0].0 > applied[0].0,
        "six cells of drag produced no extra column, so the guard above proved nothing: {:?}",
        app.applied_grid()
    );
    app.on_button_released();
}

// ── 7. the drag moves the edge and only the edge ────────────────────────────

#[test]
fn a_drag_moves_the_edge_by_the_pointer_travel_and_no_more() {
    // A drag is **relative to where it began**. Rebuilding the
    // splitter from the *current* layout on every step would re-add the previous
    // one each time: three steps of 2 px would arrive as 12, and the edge would accelerate away from a pointer
    // moving at a constant speed. The edge a person is dragging must be the edge they are
    // pointing at, on every single event.
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    let start = app.layout_for(SIZE).sidebar.w;

    app.on_button_pressed((sx, sy));
    for k in 1..=6 {
        app.on_pointer_moved(sx - 2.0 * k as f32, sy);
        assert_near(
            app.layout_for(SIZE).sidebar.w,
            start - 2.0 * k as f32,
            &format!("after {k} steps of 2 px"),
        );
    }
    // And the grab offset is kept: pressing 3 px left of the edge and dragging 100 px left
    // moves the edge by 100 px, not by 97 and not by 103. The point is re-read from the
    // **new** map, because the edge moved during the first drag and `sx` is now 12 px to
    // the right of it — which is not in the hit zone at all.
    app.on_button_released();
    app.refresh_hits(SIZE);
    let (ex, sy) = splitter_point(&app);
    let before = app.layout_for(SIZE).sidebar.w;
    let (ox, oy) = (ex - 3.0, sy);
    app.on_button_pressed((ox, oy));
    app.on_pointer_moved(ox - 100.0, oy);
    assert_near(
        app.layout_for(SIZE).sidebar.w,
        before - 100.0,
        "a drag from 3 px off the edge",
    );
    app.on_button_released();
}

// ── 8. the picture ──────────────────────────────────────────────────────────

#[test]
fn the_edge_is_accent_while_the_pointer_is_on_it_and_while_it_is_dragged() {
    let cfg = a_config();
    let l = chrome::layout(SIZE, &cfg);
    // The line the splitter paints: one `ui.border_units × ui.spacing_unit` wide, centred on
    // the edge, from the top of the content area to its bottom.
    let w = emuterra_ui::look::FormTokens::from(&cfg).hairline;
    let x = l.sidebar.x + l.sidebar.w - w * 0.5;
    let edge = |hovered: Option<Hit>, pressed: Option<Hit>| {
        let painted = paint_with(&l, &cfg, hovered, pressed);
        painted
            .rects
            .iter()
            .find(|r| {
                (r.x - x).abs() < 0.01
                    && (r.y - l.splitter.y).abs() < 0.01
                    && r.w <= w + 0.01
                    && r.h > 1.0
            })
            .unwrap_or_else(|| {
                panic!(
                    "no line on the sidebar's edge among {} rects",
                    painted.rects.len()
                )
            })
            .color
    };

    assert_eq!(
        edge(None, None),
        emuterra_ui::look::FormTokens::from(&cfg).divider,
        "the edge at rest is not the `border` role"
    );
    assert_eq!(
        edge(Some(Hit::Splitter), None),
        cfg.accent,
        "the edge under the pointer is not the accent"
    );
    assert_eq!(
        edge(None, Some(Hit::Splitter)),
        cfg.accent,
        "the edge is not the accent while it is being dragged"
    );
    assert_eq!(edge(Some(Hit::Splitter), Some(Hit::Splitter)), cfg.accent);
}

/// Paint one window at one hover/press and hand the chrome back.
fn paint_with(
    l: &chrome::Layout,
    cfg: &ChromeConfig,
    hovered: Option<Hit>,
    pressed: Option<Hit>,
) -> emuterra_termgpu::pipeline::Chrome {
    use emuterra_ui::chrome::{ChromeState, StatusStrip};
    let tabs = vec![chrome::Tab {
        title: "local".into(),
        color: None,
        active: true,
        kind: chrome::SessionKind::Local,
        connected: false,
        home: false,
        broadcast: false,
        agent: false,
    }];
    let tree = vec![chrome::TreeRow {
        depth: 0,
        label: "local".into(),
        kind: chrome::RowKind::Local,
        connected: true,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    let menu: Vec<String> = chrome::MENU_ITEMS.iter().map(|s| s.to_string()).collect();
    let toolbar: Vec<chrome::ToolbarButton> = chrome::toolbar_buttons();
    let state = ChromeState {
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
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu: &menu,
        toolbar: &toolbar,
        tabs: &tabs,

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        home: None,
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        hovered,
        pressed,
        side_tab: chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let font = a_font();
    let map = chrome::hit_map(&font, l, cfg, &state, 0.0);
    chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        l,
        cfg,
        &state,
        &map,
    )
}

/// **The interface's scale is a unit conversion for the write-back**.
///
/// The chrome holds the sidebar's width in **drawn** pixels and `ui.sidebar_width` is the
/// setting: at 2× a 600 px sidebar is the setting 300, and a window that wrote the drawn
/// number would double the person's sidebar at every restart. The drag's release and the
/// collapse/restore path both divide by `ChromeConfig::scale`.
#[test]
fn a_drag_and_a_restore_at_twice_the_scale_write_the_setting_and_not_the_drawn_width() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    let mut s = emuterra_session::Settings::default();
    s.set("ui.ui_scale", "2.0").expect("the schema accepts 2.0");
    let cfg = ChromeConfig::from_settings(&s);
    assert_eq!(cfg.scale, 2.0, "the fixture did not build at 2×");
    let mut app = an_app_over(cfg).with_settings(&s).with_settings_path(&file);
    app.refresh_hits(SIZE);

    let (sx, sy) = splitter_point(&app);
    app.on_button_pressed((sx, sy));
    app.on_pointer_moved(sx - 160.0, sy);
    app.on_button_released();

    let drawn = app.layout_for(SIZE).sidebar.w;
    assert!(
        drawn < 640.0,
        "the drag did not narrow the 2× sidebar: {drawn}"
    );
    let setting = emuterra_session::Settings::load(&file)
        .expect("the file the window wrote")
        .get_num("ui.sidebar_width")
        .expect("the key is written");
    assert_eq!(
        setting,
        (drawn / 2.0).round(),
        "the file holds the drawn width and not the setting"
    );
    assert!(setting < 320.0, "the file holds a doubled width: {setting}");

    // The collapse remembers the setting, and the expand comes back to the same drawn width.
    let before = app.layout_for(SIZE).sidebar.w;
    app.toggle_sidebar();
    assert_eq!(
        app.layout_for(SIZE).sidebar.w,
        0.0,
        "the sidebar did not collapse"
    );
    app.toggle_sidebar();
    assert_near(
        app.layout_for(SIZE).sidebar.w,
        before,
        "the sidebar came back at another width",
    );
    let setting = emuterra_session::Settings::load(&file)
        .expect("the file still loads")
        .get_num("ui.sidebar_width")
        .expect("the key is still written");
    assert_eq!(
        setting,
        (before / 2.0).round(),
        "the restore wrote the drawn width instead of the setting"
    );
}

// ── the sidebar auto-collapses when the window is narrow ─────────
//
// A person with a small window collapses the hosts sidebar to
// give the terminal room. The window does it for them below the design's working width
// (`SIDEBAR_AUTO_COLLAPSE_WIDTH`), brings the sidebar back at the
// width they left when it grows past it again, and never fights a hand-open while narrow.
// The switch is `ui.sidebar_auto_collapse`. These drive the same `refresh_hits` frame the
// window draws, so a resize here is the resize the product takes.

/// A window above the working width, and one below it.
const WIDE: (u32, u32) = (1400, 900);
const NARROW: (u32, u32) = (1000, 635);

/// An application with `ui.sidebar_auto_collapse` set to `value`.
fn an_app_with_auto_collapse(value: &str) -> TerminalApp {
    let mut s = emuterra_session::Settings::default();
    s.set("ui.sidebar_auto_collapse", value)
        .unwrap_or_else(|e| panic!("ui.sidebar_auto_collapse = {value}: {e}"));
    let cfg = ChromeConfig::from_settings(&s);
    an_app_over(cfg).with_settings(&s)
}

#[test]
fn resizing_below_the_working_width_collapses_and_growing_back_restores_the_width() {
    let mut app = an_app();
    app.refresh_hits(WIDE);
    let open = app.layout_for(WIDE).sidebar.w;
    assert!(open > 0.0, "the sidebar starts open in a wide window");
    assert!(!app.sidebar_is_collapsed());

    // Shrink below the working width: the sidebar gives the terminal its room.
    app.refresh_hits(NARROW);
    assert!(
        app.sidebar_is_collapsed(),
        "resizing narrow did not auto-collapse the sidebar"
    );
    let closed = app.layout_for(NARROW);
    assert_eq!(closed.sidebar.w, 0.0, "a collapsed sidebar is still drawn");
    assert!(
        !closed.side_tabs.is_empty(),
        "the icon rail (the side tabs) is supposed to stay"
    );
    assert_near(
        app.sidebar_restore_width(),
        open,
        "the auto collapse did not remember the open width",
    );

    // Grow back past the working width: it returns at the width the person left.
    app.refresh_hits(WIDE);
    assert!(
        !app.sidebar_is_collapsed(),
        "growing back did not restore the sidebar"
    );
    assert_near(
        app.layout_for(WIDE).sidebar.w,
        open,
        "the sidebar came back at a different width",
    );
}

#[test]
fn a_hand_open_while_narrow_is_kept_until_the_window_crosses_the_width_again() {
    let mut app = an_app();
    app.refresh_hits(WIDE);
    app.refresh_hits(NARROW);
    assert!(
        app.sidebar_is_collapsed(),
        "the narrow resize did not collapse it"
    );

    // The person opens it by hand while narrow.
    app.toggle_sidebar();
    assert!(
        !app.sidebar_is_collapsed(),
        "the hand toggle did not open it"
    );

    // Still narrow: the auto rule must not fight the hand open, even across more resizes.
    app.refresh_hits(NARROW);
    assert!(
        !app.sidebar_is_collapsed(),
        "the auto rule re-collapsed a hand-opened sidebar"
    );
    app.refresh_hits((NARROW.0 + 100, NARROW.1)); // still below the working width
    assert!(
        !app.sidebar_is_collapsed(),
        "a resize within narrow re-collapsed the hand open"
    );

    // Grow wide and shrink again: a fresh narrow episode collapses it once more.
    app.refresh_hits(WIDE);
    assert!(
        !app.sidebar_is_collapsed(),
        "growing wide closed a sidebar the person opened"
    );
    app.refresh_hits(NARROW);
    assert!(
        app.sidebar_is_collapsed(),
        "a fresh narrow episode did not collapse the sidebar again"
    );
}

#[test]
fn the_setting_off_never_auto_collapses() {
    let mut app = an_app_with_auto_collapse("false");
    app.refresh_hits(WIDE);
    let open = app.layout_for(WIDE).sidebar.w;
    assert!(open > 0.0, "the sidebar starts open");

    app.refresh_hits(NARROW);
    assert!(
        !app.sidebar_is_collapsed(),
        "the auto rule collapsed with the setting off"
    );
    assert!(
        app.layout_for(NARROW).sidebar.w > 0.0,
        "the sidebar went away with the setting off"
    );

    app.refresh_hits(WIDE);
    assert!(!app.sidebar_is_collapsed());
    assert_near(
        app.layout_for(WIDE).sidebar.w,
        open,
        "the width changed with the setting off",
    );
}

#[test]
fn a_manual_collapse_is_not_reopened_by_growing_back() {
    let mut app = an_app();
    app.refresh_hits(WIDE);
    app.toggle_sidebar(); // a collapse by hand, while wide
    assert!(app.sidebar_is_collapsed());

    app.refresh_hits(NARROW);
    assert!(
        app.sidebar_is_collapsed(),
        "narrow reopened a manual collapse"
    );
    app.refresh_hits(WIDE);
    assert!(
        app.sidebar_is_collapsed(),
        "growing back reopened a sidebar the person closed by hand"
    );
}

#[test]
fn the_collapse_fires_at_the_designs_working_width() {
    let w = SIDEBAR_AUTO_COLLAPSE_WIDTH;
    let mut app = an_app();
    app.refresh_hits(WIDE);
    // Just above the working width: open. Just below: collapsed.
    app.refresh_hits((w as u32 + 1, 635));
    assert!(
        !app.sidebar_is_collapsed(),
        "just above the working width collapsed the sidebar"
    );
    app.refresh_hits((w as u32 - 1, 635));
    assert!(
        app.sidebar_is_collapsed(),
        "just below the working width did not collapse the sidebar"
    );
}

/// The **working width** is the one the window collapses below, and crossing
/// it is what the Home page's way in to the hosts answers to.
#[test]
fn the_window_collapses_below_the_working_width_and_opens_again_above_it() {
    let mut app = an_app();
    app.refresh_hits(WIDE);
    assert!(!app.sidebar_is_collapsed(), "the sidebar starts open");

    // One pixel below the working width: the sidebar gives the terminal its room.
    app.refresh_hits((1168, 900));
    assert!(
        app.sidebar_is_collapsed(),
        "one pixel below the working width did not collapse the sidebar"
    );

    // One pixel above it: the sidebar comes back.
    app.refresh_hits((1170, 900));
    assert!(
        !app.sidebar_is_collapsed(),
        "the sidebar did not come back above the working width"
    );
}

/// A click on **another** side tab brings a collapsed sidebar back.
///
/// The strip says so: *"sidebar collapsed — click its side tab, or Ctrl+Shift+S,
/// to bring it back"*. The click brought it back only for the tab that was
/// **already open**: a click on another tab switched a panel that is not on the
/// screen, and the person saw nothing happen at all.
#[test]
fn a_click_on_another_side_tab_brings_a_collapsed_sidebar_back() {
    let mut app = an_app();
    app.refresh_hits(SIZE);
    let (sx, sy) = splitter_point(&app);
    app.double_click_at(sx, sy);
    assert!(app.sidebar_is_collapsed(), "the sidebar is collapsed");

    // The **Macros** tab — not the open one.
    let (tx, ty) = side_tab_point(&app, chrome::SideTab::Macros);
    app.click_at(tx, ty);
    assert!(
        !app.sidebar_is_collapsed(),
        "the side tab did not bring the collapsed sidebar back"
    );
    assert!(
        app.layout_for(SIZE).sidebar.w > 0.0,
        "the sidebar is still drawn at no width"
    );
}
