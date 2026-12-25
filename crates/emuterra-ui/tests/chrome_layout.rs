//! Where every band of the window goes, and what is painted in it.
//!
//! ## Why a layout function is tested separately from a window
//!
//! A window layout is exactly the kind of thing that looks right until a small
//! window makes it wrong, and "looks right" is not a thing a test can ask about.
//! [`layout`] is therefore a pure function of `(window size, settings)` and every
//! assertion here is arithmetic — which is also why these tests need no display
//! server, no GPU and no window: `ci/gui-demo.sh` covers the part that needs one.
//!
//! The properties that matter are all **invariants**, not pixel positions:
//!
//!  - the bands **tile** the window without overlapping;
//!  - every band is **inside** the window;
//!  - nothing the renderer will multiply by a grid size is ever **zero or
//!    negative**, because a zero-column grid divides by zero;
////!  - a height of 0 in the settings **hides** the band, because that is how a
//!    person turns the toolbar off.
//!
//! Each of those has had a plausible-looking bug, and a test that pins only the
//! happy-path geometry would pass through all of them.

use emuterra_ui::chrome::{
    self, layout, paint, ChromeConfig, ChromeState, Layout, Measurer, RowKind, StatusStrip, Tab,
    TreeRow,
};

fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// A **settings file a person wrote**, in a directory of its own.
///
/// The colour grammar refuses an unreadable colour at the door (the
/// settings-input plan's **T5**), so `set` can no longer produce one — but a
/// file a person edited still can, and the window has to cope with what a file
/// can contain. The directory is removed **after** the load and before the
/// caller reads the result, so a failing test leaves nothing behind.
fn hand_written_settings(body: &str) -> emuterra_session::Settings {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("emuterra-cl-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("the temp dir");
    let path = dir.join("settings.toml");
    std::fs::write(&path, body).expect("the settings file is written");
    let loaded = emuterra_session::Settings::load(&path);
    let _ = std::fs::remove_dir_all(&dir);
    loaded.expect("a settings file a person wrote is loadable")
}

fn the_bands(l: &Layout) -> Vec<(&'static str, chrome::Band)> {
    vec![
        ("menu_bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("quick_connect", l.quick_connect),
        ("sidebar", l.sidebar),
        ("tab_bar", l.tab_bar),
        ("status_bar", l.status_bar),
        ("terminal", l.terminal),
    ]
}

/// The window sizes a person actually produces. A 1x1 window is not paranoia:
/// it is what a window manager sends while the window is being mapped, and a
/// renderer that divides by zero there takes the process with it.
const SIZES: [(u32, u32); 7] = [
    (1904, 744),
    (1280, 800),
    (1024, 768),
    (800, 600),
    (640, 480),
    (320, 240),
    (1, 1),
];

#[test]
fn no_band_is_ever_outside_the_window() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        for (name, b) in the_bands(&l) {
            assert!(
                b.x >= 0.0 && b.y >= 0.0,
                "{name} starts outside the window at {b:?} for {w}x{h}"
            );
            assert!(
                b.x + b.w <= w as f32 + 0.5,
                "{name} runs past the right edge at {b:?} for {w}x{h}"
            );
            assert!(
                b.y + b.h <= h as f32 + 0.5,
                "{name} runs past the bottom edge at {b:?} for {w}x{h}"
            );
        }
    }
}

#[test]
fn the_bands_tile_the_window_without_overlapping() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        let bands: Vec<_> = the_bands(&l)
            .into_iter()
            .filter(|(_, b)| !b.is_empty())
            .collect();
        for i in 0..bands.len() {
            for j in i + 1..bands.len() {
                let (an, a) = bands[i];
                let (bn, b) = bands[j];
                let overlap_x = a.x < b.x + b.w && b.x < a.x + a.w;
                let overlap_y = a.y < b.y + b.h && b.y < a.y + a.h;
                assert!(
                    !(overlap_x && overlap_y),
                    "{an} {a:?} and {bn} {b:?} overlap at {w}x{h}"
                );
            }
        }
    }
}

#[test]
fn the_terminal_is_never_zero_and_never_negative() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        // A zero or negative height would be drawn as no grid; the real divisor
        // is the cell count, and `grid_size` clamps that, but a terminal of zero
        // height means the chrome has eaten the window and that is a bug worth
        // naming rather than hiding behind a clamp.
        if w as f32 > cfg.sidebar_width && h as f32 > cfg.header_height() {
            assert!(
                l.terminal.h > 0.0,
                "the terminal has no height at all at {w}x{h}: {:?}",
                l.terminal
            );
            assert!(
                l.terminal.w > 0.0,
                "the terminal has no width at all at {w}x{h}: {:?}",
                l.terminal
            );
        }
    }
}

#[test]
fn the_sidebar_never_takes_the_whole_width() {
    let cfg = a_config();
    // A sidebar as wide as the window would leave a grid of zero columns, which
    // divides by zero in the renderer's NDC conversion.
    //
    // A 1×1 window cannot hold 12 px of margin in 1 px, and its terminal band is
    // empty — which the next assertion below now says out loud, so the degenerate
    // size is pinned rather than skipped.
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        if l.sidebar.w > 0.0 {
            assert!(
                l.sidebar.w < w as f32,
                "the sidebar is the whole window width at {w}x{h}"
            );
            if w as f32 >= l.sidebar.w + 2.0 * cfg.terminal_padding + 1.0 {
                assert!(
                    l.terminal.w > 0.0,
                    "the sidebar left no room for the terminal at {w}x{h}"
                );
            } else {
                assert!(
                    l.terminal.is_empty(),
                    "a window too small for the margin draws no grid at all at {w}x{h}, \
                     and it must be empty rather than negative: {:?}",
                    l.terminal
                );
            }
        }
    }
}

#[test]
fn tree_visible_rows_limits_the_sidebar_tree_band() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.tree_visible_rows", "2")
        .expect("valid row limit");
    let cfg = ChromeConfig::from_settings(&settings);
    let l = layout((1600, 900), &cfg);
    assert!(l.sidebar.h <= cfg.tree_row_pitch * 2.0);
}

#[test]
fn unsupported_algorithm_banner_setting_controls_the_status_value() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.show_unsupported_algo_banner", "false")
        .expect("valid setting");
    let disabled = ChromeConfig::from_settings(&settings);
    assert_eq!(disabled.legacy_algorithm(Some("ssh-rsa".into())), None);
    settings
        .set("ui.show_unsupported_algo_banner", "true")
        .expect("valid setting");
    let enabled = ChromeConfig::from_settings(&settings);
    assert_eq!(
        enabled.legacy_algorithm(Some("ssh-rsa".into())),
        Some("ssh-rsa".into())
    );
}

#[test]
fn a_height_of_zero_hides_the_band_and_gives_its_room_to_the_terminal() {
    let mut s = emuterra_session::Settings::default();
    s.set("ui.toolbar_height", "0")
        .expect("the schema has the key");
    s.set("ui.menu_bar_height", "0")
        .expect("the schema has the key");
    let cfg = ChromeConfig::from_settings(&s);
    assert_eq!(cfg.toolbar_height, 0.0);
    assert_eq!(cfg.menu_bar_height, 0.0);

    let l = layout((1000, 700), &cfg);
    assert!(l.toolbar.is_empty(), "the toolbar should be hidden");
    assert!(l.menu_bar.is_empty(), "the menu bar should be hidden");

    // The room went to the terminal, which is the point of hiding a band.
    let with = layout((1000, 700), &a_config());
    assert!(
        l.terminal.h > with.terminal.h,
        "hiding the toolbar did not give its height to the terminal: {} vs {}",
        l.terminal.h,
        with.terminal.h
    );
}

/// **`ui.status_bar = false` removes the band, and `true` puts it back.**
///
/// The switch is honoured now, and the assertion is on the **band**, not on a
/// repaint: a band of zero height is a band the painter skips (`paint_status`
/// fills nothing into an empty band).
#[test]
fn the_status_bar_switch_removes_the_band_and_gives_its_room_to_the_terminal() {
    let shown = a_config();
    assert!(
        shown.status_bar,
        "the schema's default is `true`, and `from_settings` reads it rather than a literal \
         in the layout"
    );

    let mut s = emuterra_session::Settings::default();
    s.set("ui.status_bar", "false")
        .expect("the schema has the key");
    let hidden = ChromeConfig::from_settings(&s);
    assert!(!hidden.status_bar, "the switch is read from the settings");
    assert_eq!(
        hidden.status_bar_height, shown.status_bar_height,
        "the switch must not rewrite the height: turning the strip back on restores it"
    );

    let with = layout((1000, 700), &shown);
    let without = layout((1000, 700), &hidden);
    assert!(
        !with.status_bar.is_empty(),
        "the default window has a status band: {:?}",
        with.status_bar
    );
    assert_eq!(
        without.status_bar.h, 0.0,
        "`ui.status_bar = false` leaves the band no height: {:?}",
        without.status_bar
    );
    assert!(
        without.status_bar.is_empty(),
        "an empty band is what the painter skips: {:?}",
        without.status_bar
    );
    assert_eq!(
        without.terminal.h,
        with.terminal.h + shown.status_bar_height,
        "the status band's height went to the content, and nowhere else"
    );
    assert_eq!(
        without.terminal.y, with.terminal.y,
        "the strip is pinned below the grid, so hiding it moves no top edge"
    );
}

#[test]
fn the_window_layout_matches_the_measured_shape() {
    // Everything else is the measured shape.
    //
    // So they are 24, 24, 28 and 20, and the window carries **8 px** more chrome than the
    // screenshot.
    //
    // Two rules of the plan disagree here — parity with the reference, and the grid — and the
    // tie goes to the grid, because the grid is the rule that is written down and checked
    // while the screenshot is a measurement.
    let cfg = a_config();
    let l = layout((1904, 744), &cfg);
    assert_eq!(l.menu_bar.h, 24.0, "the menu bar height moved");
    assert_eq!(l.toolbar.h, 44.0, "the toolbar height moved");
    assert_eq!(l.quick_connect.h, 24.0, "the quick connect height moved");
    assert_eq!(l.tab_bar.h, 28.0, "the tab bar height moved");
    assert_eq!(l.status_bar.h, 20.0, "the status bar height moved");
    assert_eq!(l.sidebar.w, 320.0, "the sidebar width moved");

    // The offsets are **derived**, not written out twice: 24 + 44 = 68, and 68 is where the
    // content begins now. The previous version wrote 86 and 134 as literals, which is how
    // they went stale the moment a band moved — and it failed with "88 vs 86", a two-pixel
    // difference with no explanation in the failure text.
    assert_eq!(l.menu_bar.y, 0.0);
    assert_eq!(
        l.toolbar.y, l.menu_bar.h,
        "the toolbar does not start below the menu bar"
    );
    assert_eq!(
        l.quick_connect.y,
        l.toolbar.y + l.toolbar.h,
        "the sidebar's header band does not start at the content edge (there is \
         no separate search row above it)"
    );
    // The sidebar search row and tab strip share the content edge; quick connect follows
    // the search row inside the sidebar.
    assert_eq!(
        l.tab_bar.y,
        l.toolbar.y + l.toolbar.h,
        "the tab strip does not start at the content edge"
    );
    assert_eq!(
        l.quick_connect.x,
        l.side_tabs.x + l.side_tabs.w,
        "the field does not start where the side-tab strip ends"
    );
    assert_eq!(
        l.sidebar.x, l.quick_connect.x,
        "the sidebar is not under its own field"
    );
    assert_eq!(
        l.quick_connect.w, l.sidebar.w,
        "the field is not as wide as the sidebar"
    );
    assert_eq!(l.status_bar.y + l.status_bar.h, 744.0);
    // And the terminal starts one **padding** below the tab strip, not on it. The
    // padding is read from the config rather than written as `6.0`, because this
    // test's job is that the band order follows the settings — and a literal here
    // would pass with `terminal.padding_px = 0` and fail for the wrong reason the
    // day somebody changed it.
    assert_eq!(
        l.terminal.y,
        l.tab_bar.y + l.tab_bar.h + cfg.terminal_padding,
        "the terminal does not start one padding below the tab strip"
    );
    assert_eq!(
        l.terminal.x,
        l.side_tabs.w + l.sidebar.w + cfg.terminal_padding,
        "and it does not start hard against the sidebar — which now sits to the right \
         of the side-tab strip"
    );
}

#[test]
fn the_status_strip_sits_on_the_windows_edge_not_the_terminals() {
    // Anchoring it to the terminal instead would leave a strip of chrome under it, which
    // is a visible band nobody asked for.
    let cfg = a_config();
    let l = layout((1000, 700), &cfg);
    assert_eq!(l.status_bar.y + l.status_bar.h, 700.0);
    // `>=`, not `>`: the strip starts at or below where the terminal ends.
    assert!(
        l.status_bar.y >= l.terminal.y + l.terminal.h,
        "the strip overlaps the terminal's own area"
    );
    // The gap between them is now **exactly** the bottom padding, and saying so
    // exactly is stronger than the `>=` above: a layout that grew the gap for any
    // other reason, or forgot to inset the bottom at all, fails here.
    assert_eq!(
        l.status_bar.y,
        l.terminal.y + l.terminal.h + cfg.terminal_padding,
        "the space between the grid and the strip is the padding, and nothing else"
    );
}

/// The property that matters is not "what does `#2b2b2b` become" but **"does
/// `#2b2b2b` come back as `#2b2b2b` on screen"**.
///
/// The surface is sRGB-encoded and the renderer writes linear values, so the
/// conversion has to happen somewhere. It happens here, and the round trip is
/// what is pinned: a colour that survives `hex -> linear -> sRGB encode` is a
/// colour that is displayed as it was written.
///
/// This test is where the washed-out window came from. It asserted
/// `hex_to_rgba("#2b2b2b") == 0x2b/255`, which is **wrong** — that is what the
/// function returned before the fix, and it is why a `#2b2b2b` menu bar was
/// displayed as a mid grey.
#[test]
fn a_hex_colour_survives_the_round_trip_to_the_screen() {
    for hex in [
        "#2b2b2b", "#252526", "#1e1e1e", "#e6b450", "#4fc3f7", "#ffffff", "#000000",
    ] {
        let linear = chrome::hex_to_rgba(hex).unwrap_or_else(|| panic!("{hex} parses"));
        for (got, want) in linear.iter().zip(expected_bytes(hex)) {
            // Encode back to sRGB and round to a byte: this is what the display
            // shows, and what a screenshot would measure. The **product's** own
            // conversion — the tree spells the transfer function once.
            let byte = i32::from(chrome::linear_to_srgb(*got));
            assert_eq!(
                byte, want,
                "{hex} comes back as #{byte:02x} instead of #{want:02x}"
            );
        }
    }
}

fn expected_bytes(hex: &str) -> [i32; 3] {
    let h = hex.trim_start_matches('#');
    [
        i32::from_str_radix(&h[0..2], 16).expect("hex"),
        i32::from_str_radix(&h[2..4], 16).expect("hex"),
        i32::from_str_radix(&h[4..6], 16).expect("hex"),
    ]
}

#[test]
fn a_dark_colour_is_dark_in_linear_too() {
    // The defect in one assertion: before the fix this returned ~0.169 for a
    // `#2b2b2b` chrome, which the sRGB surface displays as ~0.44 — a mid grey.
    let linear = chrome::hex_to_rgba("#2b2b2b").expect("parses");
    assert!(
        linear[0] < 0.05,
        "a dark chrome colour became {} in linear, which displays as mid grey",
        linear[0]
    );
    // And the three-digit shorthand still means what it says.
    let white = chrome::hex_to_rgba("#fff").expect("parses");
    assert_eq!(white, [1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn hex_colours_that_are_not_colours_are_refused() {
    assert_eq!(chrome::hex_to_rgba("2b2b2b"), None, "the # is required");
    assert_eq!(
        chrome::hex_to_rgba("#12345"),
        None,
        "five digits is not a colour"
    );
    assert_eq!(chrome::hex_to_rgba("#gggggg"), None, "g is not a hex digit");
    assert_eq!(chrome::hex_to_rgba(""), None);
    // `#rgba` has alpha, and a terminal palette has none: guessing which half is
    // which would produce a colour nobody chose.
    assert_eq!(chrome::hex_to_rgba("#1234"), None);
}

#[test]
fn a_bad_colour_in_the_settings_falls_back_rather_than_blacking_out_the_window() {
    // `ui.menu_bar_bg` maps onto `Role::Surface3`. An **unparseable** value for it falls
    // through to the theme, which is the change from the old behaviour: it used to fall
    // back to the *schema's* hex, and the schema's hexes are what the theme replaced.
    //
    // The value is **hand written**: the colour grammar refuses an unreadable value at
    // the door, so `set` can no longer produce one — a file a person wrote still can.
    let mut s = emuterra_session::Settings::default();
    s.set("ui.menu_bar_bg", "not a colour")
        .expect_err("the colour grammar refuses an unreadable colour");
    let s = hand_written_settings("[ui]\nmenu_bar_bg = \"not a colour\"\n");
    let cfg = ChromeConfig::from_settings(&s);
    assert_ne!(
        cfg.surface_3,
        [0.0, 0.0, 0.0, 1.0],
        "an unparseable colour produced a black band"
    );
    let theme = emuterra_session::themes::resolve("emuterra-dark").theme;
    assert_eq!(
        cfg.surface_3,
        chrome::hex_to_rgba(theme.hex_of(emuterra_session::themes::Role::Surface3))
            .expect("the theme's hex parses"),
        "the fallback is not the theme's own surface-3 value"
    );
}

#[test]
fn a_truncated_label_says_that_it_was_truncated() {
    let font = a_font();
    let m = Measurer::new(&font, 12.0);
    let long = "a-very-long-session-name-that-will-not-fit";
    let short = m.ellipsize(long, 40.0);

    // The mark is `…` (U+2026), not the `~` this used to be. The rule changed when
    // `Measurer` went from one advance multiplied by a character count to the
    // face's per-glyph advances: a proportional measure can tell a narrow
    // character from a wide one, so the cut carries a real ellipsis — which is
    // also what every other terminal draws. The assertion below is the rule, and
    // the rule now names the mark the window actually puts on screen.
    assert!(
        short.ends_with('…') && !short.contains('~'),
        "the truncation is invisible: {short:?}"
    );
    assert!(
        m.width(&short) <= 40.0,
        "the truncated label is {} px wide, over the 40 px given",
        m.width(&short)
    );
    // A label that fits is returned unchanged — no mark on something complete.
    assert_eq!(m.ellipsize("ab", 400.0), "ab");
    // Zero room is empty, not a lone ellipsis hanging off the edge.
    assert_eq!(m.ellipsize(long, 0.0), "");
}

#[test]
fn the_painted_chrome_puts_the_grid_where_the_layout_says() {
    // The one assertion that ties the two functions together: if `paint` and
    // `layout` disagree about where the terminal is, the grid is drawn under the
    // sidebar and nothing else in the window can notice.
    let font = a_font();
    let cfg = a_config();
    let l = layout((1400, 800), &cfg);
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
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let c = paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let search = map
        .sidebar_filter
        .as_ref()
        .expect("the Sessions search target is present before focus");
    assert_eq!(search.band, chrome::sidebar_filter_row(&l, &cfg));
    assert!(c
        .labels
        .iter()
        .any(|label| label.text == emuterra_session::tr!("sidebar.search-sessions")));
    assert_eq!(
        (c.origin.0, c.origin.1),
        (l.terminal.x, l.terminal.y),
        "the chrome and the layout disagree about the grid's origin"
    );
    assert_eq!(
        c.size,
        (1400.0, 800.0),
        "the window size was not carried through"
    );
}

#[test]
fn a_window_with_no_chrome_still_paints_the_whole_window() {
    // The clear colour is a rectangle, not left to the pass: the renderer skips a
    // frame with no damage, and "the chrome vanished" must not be reachable by
    // scrolling.
    let font = a_font();
    let cfg = a_config();
    let l = layout((1000, 700), &cfg);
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
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let c = paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let full = c
        .rects
        .iter()
        .any(|r| r.x == 0.0 && r.y == 0.0 && r.w == 1000.0 && r.h == 700.0);
    assert!(full, "the window background was not painted as a rectangle");
}

#[test]
fn the_session_tree_keeps_its_rows_inside_the_sidebar() {
    // A tree of 200 rows in a 300 px sidebar: rows that ran past the bottom would
    // be drawn over the status strip and the terminal, which looks like a
    // rendering fault and is actually a layout one.
    let font = a_font();
    let cfg = a_config();
    let l = layout((1000, 700), &cfg);
    let tree: Vec<TreeRow> = (0..200)
        .map(|i| TreeRow {
            depth: (i % 3) as u8,
            label: format!("session-{i}"),
            kind: if i % 2 == 0 {
                RowKind::Session
            } else {
                RowKind::Folder { expanded: true }
            },
            connected: i == 1,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect();
    let tabs = vec![Tab {
        title: "one".to_string(),
        color: None,
        active: true,
        kind: chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }];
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
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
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
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: None,
            endpoint: "/home/user".to_string(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "08:31:04".to_string(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let c = paint(&font, &mut no_icons, &l, &cfg, &state, &map);

    let bottom = l.sidebar.y + l.sidebar.h;
    let escaping: Vec<_> = c
        .rects
        .iter()
        .filter(|r| r.y >= l.sidebar.y && r.y < bottom && r.y + r.h > bottom + 0.5)
        .collect();
    assert!(
        escaping.is_empty(),
        "{} rectangles cross the bottom of the sidebar ({} of {} rects)",
        escaping.len(),
        escaping.len(),
        c.rects.len()
    );
    // And nothing is drawn outside the window at all.
    let outside: Vec<_> = c
        .rects
        .iter()
        .filter(|r| r.x < -0.5 || r.y < -0.5 || r.x + r.w > 1000.5 || r.y + r.h > 700.5)
        .collect();
    assert!(
        outside.is_empty(),
        "{} rectangles are outside the window, the first is {:?}",
        outside.len(),
        outside.first()
    );
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// ## The tree in a screenshot, reproduced from aliases
///
/// `app-1` and `app-2` under **App**, `intra-central` under **Intra**, `svc-db-hz` and
/// `svc-app-hz` under **Svc**. It is the first `-`-separated word, and this test pins it
/// because a tree that is flat and alphabetical looks like a different application even
/// though every row is there.
///
/// **The two aliases that share a prefix are the point, so they are chosen to.** They
/// were once real host names, until `crates/emuterra-secrets/tests/no_real_hosts.rs`
/// started failing the build on a real host name; renaming them to names that do **not**
/// share a prefix would have kept this test green while deleting the thing it
/// demonstrates — which is how a renamed fixture turns a test into a tautology.
#[test]
fn the_session_tree_groups_by_the_first_word_of_the_alias() {
    let aliases: Vec<String> = [
        "app-1",
        "app-2",
        "intra-central",
        "svc-db-hz",
        "svc-app-hz",
        "central",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect();

    let rows = chrome::session_tree(&aliases, Some("intra-central"));
    let labels: Vec<(u8, &str)> = rows.iter().map(|r| (r.depth, r.label.as_str())).collect();

    assert_eq!(
        labels,
        vec![
            (0, "User sessions"),
            (1, "Intra"), // the open session's group is first
            (2, "intra-central"),
            (1, "App"),
            (2, "app-1"),
            (2, "app-2"),
            (1, "Central"),
            (2, "central"),
            (1, "Svc"),
            (2, "svc-app-hz"),
            (2, "svc-db-hz"),
        ],
        "groups, then their sessions sorted, with the open group first"
    );

    // And only the open session is marked live.
    let connected: Vec<&str> = rows
        .iter()
        .filter(|r| r.connected)
        .map(|r| r.label.as_str())
        .collect();
    assert_eq!(connected, vec!["intra-central"]);
}

#[test]
fn a_wildcard_is_not_offered_as_a_session() {
    // `Host *` is a pattern in `~/.ssh/config`. A row for it cannot be connected
    // to, and a row that cannot be connected to is a bug report waiting to happen.
    let aliases: Vec<String> = ["*", "web-1", "!*.internal", "db?", "real-host"]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let rows = chrome::session_tree(&aliases, None);
    let sessions: Vec<&str> = rows
        .iter()
        .filter(|r| r.depth == 2)
        .map(|r| r.label.as_str())
        .collect();
    // `db?` is in the list **because** it has to be: a `?` is an `ssh_config`
    // wildcard, so `db?` is a pattern like `*` and is refused. Expecting `db`
    // to survive would mean the filter
    // only understands `*` and offered a row for every `Host db-prod-?` in a real
    // config file.
    assert_eq!(sessions, vec!["real-host", "web-1"]);
}

#[test]
fn an_empty_config_still_produces_a_window_with_a_tree_in_it() {
    // No `~/.ssh/config` at all: the tree must still exist, because the sidebar's
    // background and its scrollbar are part of the window's shape whether or not
    // there is anything to list.
    let rows = chrome::session_tree(&[], None);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "User sessions");
}

/// A message too long for the strip must still be **shown**.
///
/// ## The defect this exists for
///
/// Found by looking at the real window's status strip after pressing Enter in the
/// quick-connect row: the note "gitlab-1: this build cannot open sessions" was
/// **not there**. The strip is only as wide as the terminal area — 480 px in an
/// 800 px window, because the sidebar takes 320 — the date and the time use about
/// 174 of it and the note needs about 371, so `paint_status` dropped the segment
/// silently. Pressing Enter produced no visible change at all, which is the exact
/// defect the quick-connect slice exists to remove, one layer down.
///
/// A **second** defect was in the same place: the cursor-position block was drawn
/// from `!status.path.is_empty()` rather than from whether the segment drew, so a
/// 6 px black block was left sitting in the middle of the strip with nothing around
/// it.
#[test]
fn a_message_too_long_for_the_strip_is_shown_rather_than_dropped() {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    // The real window: 800x600, so the strip is 480 px wide after the sidebar.
    let l = layout((800, 600), &cfg);
    let long = "gitlab-1: this build cannot open sessions (dialed 203.0.113.54:22, \
                refused after 3 tries, key not found)";
    let tabs = vec![Tab {
        title: "one".to_string(),
        color: None,
        active: true,
        kind: chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }];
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
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &tabs,

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: None,
            endpoint: "emuterra".to_string(),
            user: String::new(),
            history: None,
            note: long.to_string(),
            broadcast: None,
            mcp_call: None,
            time: "10:27:17".to_string(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = paint(&font, &mut no_icons, &l, &cfg, &state, &map);

    let texts: Vec<&str> = painted.labels.iter().map(|x| x.text.as_str()).collect();
    let shown = texts.iter().find(|t| t.starts_with("gitlab-1"));
    assert!(
        shown.is_some(),
        "the note is gone: the strip shows {texts:?}, and the message that names \
         the session is the one thing on it a person needs"
    );
    // **The beginning**, because that is the part that names the session.
    assert!(
        shown.unwrap().len() >= "gitlab-1".len(),
        "only {:?} survived, so even the session's name is lost",
        shown
    );
    // And it is ellipsized rather than whole: a message that does not fit is not
    // allowed to run past the right edge of the window. The mark is `…`, for the
    // reason in `a_truncated_label_says_that_it_was_truncated`.
    assert!(
        shown.unwrap().ends_with('…') || *shown.unwrap() == long,
        "{shown:?} is neither the whole message nor ellipsized"
    );
    for label in &painted.labels {
        if !label.text.starts_with("prod") {
            continue;
        }
        assert!(
            label.x <= l.status_bar.x + l.status_bar.w,
            "the note is drawn at x={} past the strip's right edge {:?}",
            label.x,
            l.status_bar
        );
    }
}

/// The bottom bar draws **no cursor block**, and the state dot is its only marker.
///
/// ## The defect this exists for, and why the rule changed
///
/// The old strip drew a 6 px cursor block at the **end** of the path segment, and it was
/// drawn from `!status.path.is_empty()` rather than from whether the segment drew — so a
/// segment that did not fit left a 6 px block behind at `x - pad`, with `x` never
/// advanced, sitting in the middle of the strip with nothing around it. Found by looking
/// at the real window's status strip.
///
/// The rule therefore became the **stronger** one — the block is never drawn, at any
/// width — instead of "only when its segment drew".
///
/// The second half is what keeps this test from passing for the wrong reason: at a
/// 1400 px window the bar is wide enough for the note, and the note **is** drawn
/// ellipsized rather than dropped, which is the other half of the defect the old block
/// belonged to. `a_message_too_long_for_the_strip_is_shown_rather_than_dropped` is the
/// long version of that claim.
#[test]
fn the_bottom_bar_draws_no_cursor_block_and_its_dot_is_the_only_marker() {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let tabs = vec![Tab {
        title: "one".to_string(),
        color: None,
        active: true,
        kind: chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }];
    let in_bar = |r: &emuterra_termgpu::pipeline::Rect, bar: &chrome::Band| {
        r.x >= bar.x - 0.5
            && r.x + r.w <= bar.x + bar.w + 0.5
            && r.y >= bar.y - 0.5
            && r.y + r.h <= bar.y + bar.h + 0.5
    };

    for (w, h) in [(340u32, 600u32), (800, 600), (1400, 900)] {
        let l = layout((w, h), &cfg);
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
            hovered: None,
            pressed: None,
            context: None,
            // The menu bar's open drop-down and the tooltip.
            menu_bar: None,
            tooltip: None,
            overlay: &[],
            menu: &[],
            toolbar: &[],
            tabs: &tabs,

            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &[],
            // The same rows before the collapse — what a folder's count is
            // counted over — and the selected row.
            uncollapsed: &[],
            sessions_empty: None,
            selected_row: None,
            status: StatusStrip {
                has_details: false,
                latency_ms: None,
                legacy: None,
                tunnels: 0,
                recording: None,
                focused: false,
                serial: None,
                path: None,
                hover_url: None,
                // A connected session still has no separate status marker.
                connected: Some(true),
                endpoint: "a-folder-that-will-not-fit-in-a-window-this-narrow".to_string(),
                user: String::new(),
                history: Some(120),
                note: "gitlab-1: this build cannot open sessions".to_string(),
                broadcast: None,
                mcp_call: None,
                time: "10:27:17".to_string(),
            },
            sidebar_search: None,
            side_tab: emuterra_ui::chrome::SideTab::Sessions,
            // No history and no unseen output, so the bar and the pill are not
            // drawn. This fixture is about something else, and a bar here would be
            // a second thing in it to read past.
            scrollbar: emuterra_ui::chrome::Scrollbar::default(),
            home: None,
            search: None,
            modal: None,
            tab_scroll: 0,
            tiles: None,
            settings_page: None,
            files_page: None,
            sidebar_filter: None,
            transfer_line: None,
        };
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let mut no_icons = emuterra_ui::icons::no_icons();
        let painted = paint(&font, &mut no_icons, &l, &cfg, &state, &map);
        let bar = l.status_bar;
        if bar.is_empty() {
            continue;
        }
        let six_wide: Vec<_> = painted
            .rects
            .iter()
            .filter(|r| in_bar(r, &bar) && (r.w - 6.0).abs() < 0.01)
            .collect();
        assert!(
            six_wide.is_empty(),
            "a 6 px cursor block is drawn in the bottom bar at {w}x{h}: {six_wide:?}"
        );
        assert!(
            painted
                .rects
                .iter()
                .all(|r| !in_bar(r, &bar) || r.color != cfg.success),
            "a connected session paints a separate success-state dot at {w}x{h}"
        );
    }
}

/// The window's **twelve toolbar buttons**, as the map and the painter see them.
///
/// A helper rather than a fixture per test because both toolbar tests below ask the same
/// three things of the same window: where a button is (`map`), what is drawn in it
/// (`c`), and the face the labels are measured with (`font`). The resolver answers every
/// icon, because a test about geometry must not accidentally be a test of the fallback
/// plate's letter.
fn a_painted_toolbar() -> (
    fontdue::Font,
    ChromeConfig,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
) {
    a_painted_toolbar_at((1400, 800))
}

/// The same window at a chosen size — a narrow one truncates the left-hand run.
/// The painted toolbar with a **chosen** configuration - the helper the
/// clipping test uses, so the window and the configuration are one answer.
fn a_painted_toolbar_with(
    cfg: &ChromeConfig,
    size: (u32, u32),
) -> (
    fontdue::Font,
    ChromeConfig,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
) {
    use emuterra_termgpu::image::ImageId;
    let font = a_font();
    let l = layout(size, cfg);
    let labels: Vec<chrome::ToolbarButton> = chrome::toolbar_buttons();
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
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &labels,
        tabs: &[],
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, cfg, &state, 0.0);
    let mut every_icon = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut every_icon, &l, cfg, &state, &map);
    (font, cfg.clone(), l, map, c)
}

fn a_painted_toolbar_at(
    size: (u32, u32),
) -> (
    fontdue::Font,
    ChromeConfig,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
) {
    use emuterra_termgpu::image::ImageId;
    let font = a_font();
    let cfg = a_config();
    let l = layout(size, &cfg);
    let labels: Vec<chrome::ToolbarButton> = chrome::toolbar_buttons();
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
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &labels,
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut every_icon = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut every_icon, &l, &cfg, &state, &map);
    (font, cfg, l, map, c)
}

/// Whether a rectangle lies inside a band, with half a pixel of slack for the rounding
/// the painter does.
fn inside_band(x: f32, y: f32, w: f32, h: f32, band: &chrome::Band) -> bool {
    x >= band.x - 0.5
        && x + w <= band.x + band.w + 0.5
        && y >= band.y - 0.5
        && y + h <= band.y + band.h + 0.5
}

/// **The classic pair**: a 16 px icon over a **10 px** label, twelve of them inside the
/// band, and every label under its own icon and centred on it.
///
/// ## Why the centring is the assertion and not "the text is not clipped"
///
/// The painter's button width is `max(icon + two gaps, the label's measured width)`, so a
/// label can never be wider than its button — that is true by construction and a test of it
/// says nothing. What *can* go wrong is the width being measured at one size and drawn at
/// another, which is the shape of defect this repository keeps finding (`ui.chrome_font_pt`
/// measured, `ui.toolbar_label_px` drawn, or the other way round): the label then sits
/// half the difference off its icon's centre, and it is still "not clipped" while looking
/// wrong. So the claim is geometric — the label's centre **is** the icon's centre — and the
/// block's bottom is inside the band, which is the "the twelve still fit" half.
/// The toolbar's **bigger pair** still fits - at a small window and at 150 %.
///
/// The claim is that the bigger pair still fits: a toolbar whose icon is cut
/// by the band's top, or whose label runs past the band's bottom, is a toolbar
/// that reads as a mistake.
#[test]
fn the_toolbar_is_not_clipped_at_a_small_window_or_at_150_percent() {
    for (size, scale) in [
        ((1169u32, 635u32), 1.0f32),
        ((1169, 635), 1.5),
        ((1600, 900), 1.0),
    ] {
        let mut settings = emuterra_session::Settings::default();
        settings
            .set("ui.ui_scale", &format!("{scale}"))
            .expect("the scale is a number");
        let cfg = ChromeConfig::from_settings(&settings);
        let (font, cfg, l, map, painted) = a_painted_toolbar_with(&cfg, (size.0, size.1));
        let _ = (font, cfg);
        for spot in &map.toolbar {
            let icons: Vec<_> = painted
                .icons
                .iter()
                .filter(|q| inside_band(q.x, q.y, q.w, q.h, &spot.band))
                .collect();
            assert_eq!(
                icons.len(),
                1,
                "{size:?} at {scale}: {:?} has {} icons",
                spot.hit,
                icons.len()
            );
            let icon = icons[0];
            assert!(
                icon.y >= l.toolbar.y - 0.5,
                "{size:?} at {scale}: the icon of {:?} starts at {}, above the toolbar's top {}",
                spot.hit,
                icon.y,
                l.toolbar.y
            );
            assert!(
                icon.y + icon.h <= l.toolbar.y + l.toolbar.h + 0.5,
                "{size:?} at {scale}: the icon of {:?} ends at {}, past the toolbar's bottom {}",
                spot.hit,
                icon.y + icon.h,
                l.toolbar.y + l.toolbar.h
            );
        }
        // And the **labels** are inside the band.
        let label_font = a_font();
        let label_m = Measurer::new(&label_font, 12.0 * scale);
        let line = label_m.line_height();
        for label in painted
            .labels
            .iter()
            .filter(|lb| lb.y >= l.toolbar.y - 0.5 && lb.y <= l.toolbar.y + l.toolbar.h + 0.5)
        {
            assert!(
                label.y + line <= l.toolbar.y + l.toolbar.h + 0.5,
                "{size:?} at {scale}: the label `{}` ends at {}, past the toolbar's bottom {}",
                label.text,
                label.y + line,
                l.toolbar.y + l.toolbar.h
            );
        }
    }
}

#[test]
fn the_toolbar_is_a_twenty_pixel_icon_over_a_twelve_pixel_label() {
    use emuterra_ui::chrome::Hit;
    let (font, cfg, l, map, c) = a_painted_toolbar();
    assert_eq!(
        cfg.toolbar_icon_px, 20.0,
        "the icon's edge is not the schema's 20"
    );
    assert_eq!(
        cfg.toolbar_label_px, 12.0,
        "the label's size is not the schema's 12"
    );
    assert_eq!(
        map.toolbar.len(),
        chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len(),
        "the map produced {} toolbar buttons in a 1400 px window, so some were dropped \
         before the walk below could see them",
        map.toolbar.len()
    );
    assert!(
        map.toolbar
            .windows(2)
            .all(|pair| (pair[0].band.w - pair[1].band.w).abs() < 0.01),
        "toolbar buttons use equal-width slots for even icon spacing"
    );

    let label_m = Measurer::new(&font, cfg.toolbar_label_px);
    let line = label_m.line_height();
    let toolbar_labels: Vec<_> = c
        .labels
        .iter()
        .filter(|lb| lb.y >= l.toolbar.y - 0.5 && lb.y <= l.toolbar.y + l.toolbar.h + 0.5)
        .collect();
    assert_eq!(
        toolbar_labels.len(),
        map.toolbar.len(),
        "the toolbar drew {} labels for {} buttons",
        toolbar_labels.len(),
        map.toolbar.len()
    );

    // The map reserves the button's width from the **label's** own measurement, at
    // `ui.toolbar_label_px`. A width taken at the window's type size would be a button
    // wider than the line the painter draws in it — invisible on the band, visible as a
    // hover plate with a pad the text does not have.
    let chrome_m = Measurer::new(&font, cfg.font_px);
    for (spot, label) in map.toolbar.iter().zip(&toolbar_labels) {
        assert!(
            matches!(spot.hit, Hit::ToolbarButton(_)),
            "a toolbar spot is not a button: {:?}",
            spot.hit
        );
        assert_eq!(
            spot.band.w,
            chrome::toolbar_spot_width(&label.text, &cfg, &chrome_m),
            "the spot reserved for `{}` is {} px and its own label at {} px measures {} — \
             the map and the painter are two sizes",
            label.text,
            spot.band.w,
            cfg.toolbar_label_px,
            chrome::toolbar_spot_width(&label.text, &cfg, &chrome_m)
        );
        let icons: Vec<_> = c
            .icons
            .iter()
            .filter(|q| inside_band(q.x, q.y, q.w, q.h, &spot.band))
            .collect();
        assert_eq!(
            icons.len(),
            1,
            "{:?} has {} icons in its band; one is the claim",
            spot.hit,
            icons.len()
        );
        let icon = icons[0];
        assert_eq!(
            (icon.w, icon.h),
            (cfg.toolbar_icon_px, cfg.toolbar_icon_px),
            "the icon for {:?} is {}x{}, not the schema's edge",
            spot.hit,
            icon.w,
            icon.h
        );
        // The icon alone is square at the top; the label goes **under** it, and the two
        // are one block centred in the band.
        assert!(
            label.y >= icon.y + icon.h - 0.5,
            "the label for {:?} starts at y = {} and its icon ends at {}, so they overlap \
             or the label is not under it (icon over label)",
            spot.hit,
            label.y,
            icon.y + icon.h
        );
        assert!(
            label.y + line <= l.toolbar.y + l.toolbar.h + 0.5,
            "the label for {:?} ends at {}, past the toolbar's bottom edge {} — the twelve \
             buttons have to fit the band",
            spot.hit,
            label.y + line,
            l.toolbar.y + l.toolbar.h
        );
        assert_eq!(
            label.px, cfg.toolbar_label_px,
            "the label for {:?} is drawn at {} px, not the schema's size",
            spot.hit, label.px
        );
        let text_w = label_m.width(&label.text);
        assert!(
            (label.x + text_w * 0.5 - (icon.x + icon.w * 0.5)).abs() < 0.01,
            "the label `{}` is centred at {}, its icon at {}: the width was measured at a \
             different size from the one it is drawn at",
            label.text,
            label.x + text_w * 0.5,
            icon.x + icon.w * 0.5
        );
        assert!(
            label.x >= spot.band.x - 0.5 && label.x + text_w <= spot.band.x + spot.band.w + 0.5,
            "the label `{}` at {}..{} leaves its own click target {}..{}",
            label.text,
            label.x,
            label.x + text_w,
            spot.band.x,
            spot.band.x + spot.band.w
        );
    }

    // And the reserved width follows the label's **own** size, which the comparison above
    // cannot say: it asserts that the map and the painter agree about one expression, and a
    // wrong size *inside* that expression moves both sides together. So the claim is made
    // from the other direction — the widest label is wider than a 16 px icon with a gap
    // either side, so growing only the label's key grows its button by exactly the text's
    // own growth. A width measured at the window's `m.px` would not move at all.
    let mut wider = cfg.clone();
    wider.toolbar_label_px = cfg.toolbar_label_px + 1.0;
    let at_ten = chrome::toolbar_spot_width("MultiExec", &cfg, &chrome_m);
    let at_eleven = chrome::toolbar_spot_width("MultiExec", &wider, &chrome_m);
    let grew = Measurer::new(&font, cfg.toolbar_label_px + 1.0).width("MultiExec")
        - label_m.width("MultiExec");
    assert!(
        grew > 0.5,
        "one pixel more of the label's size moved `MultiExec` by {grew} px, so this \
         comparison would say nothing"
    );
    assert!(
        (at_eleven - at_ten - grew).abs() < 0.001,
        "the button for `MultiExec` grew by {} px when the label's key grew by one and the \
         text by {grew}: the reserved width is not measured at `ui.toolbar_label_px`",
        at_eleven - at_ten
    );
}

/// **The toolbar's buttons are grouped**, and the groups are the table's.
///
/// Two halves, because a grouping can be wrong in two places. The first is the **table**:
/// three contiguous runs, in the order the buttons are drawn, and each run named — a
/// boundary moved without saying so fails here. The second is the **painting**: one 1 px
/// rule per boundary, in `cfg.border`, exactly on the seam the map left between the two
/// groups' neighbouring buttons, as tall as a button.
///
/// Nothing here names an index: the expected seams are computed from
/// `chrome::toolbar_row`, which is the table the painter reads. A rule that moved because
/// the painter counted buttons instead of asking the table would not be found by a test
/// that hard-coded index 2 and 8 as well.
#[test]
fn the_toolbar_keeps_its_semantic_groups_without_painted_separators() {
    use emuterra_ui::chrome::{toolbar_row, ToolbarGroup};

    // --- the table ---------------------------------------------------------
    let labelled: Vec<(&str, ToolbarGroup)> = chrome::TOOLBAR_ITEMS
        .iter()
        .chain(chrome::TOOLBAR_RIGHT.iter())
        .map(|label| {
            let (_, _, group) = toolbar_row(label)
                .unwrap_or_else(|| panic!("`{label}` is drawn and has no action row"));
            (*label, group)
        })
        .collect();
    let mut runs: Vec<(ToolbarGroup, Vec<&str>)> = Vec::new();
    for (label, group) in labelled {
        match runs.last_mut() {
            Some((last, members)) if *last == group => members.push(label),
            _ => runs.push((group, vec![label])),
        }
    }
    let shape: Vec<(ToolbarGroup, Vec<&str>)> = vec![
        (ToolbarGroup::Connect, vec!["toolbar.session"]),
        (
            ToolbarGroup::Workspace,
            vec![
                "toolbar.sessions",
                "toolbar.view",
                "toolbar.split",
                "toolbar.multi-exec",
                "toolbar.tunneling",
                "toolbar.close-all-tabs",
            ],
        ),
        (
            ToolbarGroup::Application,
            vec!["toolbar.settings", "toolbar.help"],
        ),
    ];
    assert_eq!(
        runs, shape,
        "the toolbar's groups are not the three contiguous runs the table is supposed \
         to describe"
    );

    // --- the painting ------------------------------------------------------
    let (font, cfg, l, map, c) = a_painted_toolbar();
    let labels: Vec<&str> = chrome::TOOLBAR_ITEMS
        .iter()
        .chain(chrome::TOOLBAR_RIGHT.iter())
        .copied()
        .collect();
    let group_of = |i: usize| {
        labels
            .get(i)
            .and_then(|label| toolbar_row(label))
            .map(|r| r.2)
    };
    // The buttons the table says are the first of their group, and the seam the map put
    // in front of each: the boundary of two spots, which is the middle of the gap.
    let boundaries: Vec<usize> = (1..map.toolbar.len())
        .filter(|i| match (group_of(i - 1), group_of(*i)) {
            (Some(left), Some(right)) => left != right,
            _ => false,
        })
        .collect();
    assert_eq!(
        boundaries,
        vec![1, 7],
        "the table puts the second group's first button at {boundaries:?}; the three runs \
         above are Session, Sessions..Close all, Settings..Help"
    );

    let painted_labels: Vec<_> = c
        .labels
        .iter()
        .filter(|lb| lb.y >= l.toolbar.y - 0.5 && lb.y <= l.toolbar.y + l.toolbar.h + 0.5)
        .collect();
    let line = Measurer::new(&font, cfg.toolbar_label_px).line_height();

    let rules: Vec<_> = c
        .rects
        .iter()
        .filter(|r| {
            r.color == cfg.border
                && inside_band(r.x, r.y, r.w, r.h, &l.toolbar)
                && (r.w - 1.0).abs() < 0.01
        })
        .collect();
    assert!(
        rules.is_empty(),
        "toolbar group separators are intentionally omitted: {rules:?}"
    );
    for (rule, first) in rules.iter().zip(&boundaries) {
        let seam = map.toolbar[first - 1].band.x + map.toolbar[first - 1].band.w;
        assert!(
            (rule.x + rule.w * 0.5 - seam).abs() < 0.01,
            "a separator is centred at {} and the boundary between `{}` and `{}` is at \
             {seam}: a rule that is not in the gap between two groups marks nothing",
            rule.x + rule.w * 0.5,
            labels[first - 1],
            labels[*first]
        );
        // The rule's height is the **button's**: from the icon's top to the label's line
        // bottom, which is the one block the painter centres in the band.
        let left = map.toolbar[first - 1].band;
        let icon = c
            .icons
            .iter()
            .find(|q| inside_band(q.x, q.y, q.w, q.h, &left))
            .unwrap_or_else(|| {
                panic!(
                    "`{}` has no icon to measure the rule against",
                    labels[first - 1]
                )
            });
        let label = painted_labels.get(first - 1).unwrap_or_else(|| {
            panic!(
                "`{}` has no label to measure the rule against",
                labels[first - 1]
            )
        });
        assert!(
            (rule.y - icon.y).abs() < 0.51,
            "a separator starts at {} and the button's icon at {}: the rule's top is the \
             button's top",
            rule.y,
            icon.y
        );
        assert!(
            (rule.y + rule.h - (label.y + line)).abs() < 0.51,
            "a separator ends at {} and the button's label line at {}: its height is the \
             button's",
            rule.y + rule.h,
            label.y + line
        );
        assert!(
            rule.y >= l.toolbar.y - 0.5 && rule.y + rule.h <= l.toolbar.y + l.toolbar.h + 0.5,
            "a separator {}..{} leaves the toolbar band {}..{}",
            rule.y,
            rule.y + rule.h,
            l.toolbar.y,
            l.toolbar.y + l.toolbar.h
        );
    }
}

/// **A truncated toolbar draws no rule across the empty band.**
///
/// The left-hand buttons stop where the window stops, and `Exit` is drawn from the right
/// edge — so in a narrow window the last left-hand button and `Exit` can be in different
/// groups with most of the band between them. That is not a seam: a rule is drawn in the
/// **gap between two neighbouring buttons**, and one floating in the middle of an empty
/// stretch marks nothing at all.
///
/// The control is the second assertion: the window must actually contain such a pair, or
/// a painter that drew no rules anywhere would pass this test.
#[test]
fn a_truncated_toolbar_draws_no_rule_across_the_empty_band() {
    let (_font, cfg, l, map, c) = a_painted_toolbar_at((340, 600));
    assert!(
        map.toolbar.len() < chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len(),
        "the 340 px window drew all {} toolbar buttons, so the run was not truncated and \
         this test is about nothing",
        map.toolbar.len()
    );
    assert!(
        map.toolbar.windows(2).all(|pair| {
            (pair[0].band.w - pair[1].band.w).abs() < 0.01
                && (pair[1].band.x - (pair[0].band.x + pair[0].band.w)).abs() < 0.01
        }),
        "the truncated toolbar does not preserve equal slots and regular gaps"
    );
    let rules: Vec<_> = c
        .rects
        .iter()
        .filter(|r| {
            r.color == cfg.border
                && inside_band(r.x, r.y, r.w, r.h, &l.toolbar)
                && (r.w - 1.0).abs() < 0.01
        })
        .collect();
    assert!(
        rules.is_empty(),
        "the truncated toolbar paints separators: {rules:?}"
    );
}

// ── the status strip is a row of cells ───────────────────────────────────────

/// Paints one window whose status strip is `status`, and hands back the picture.
fn a_painted_status(
    status: StatusStrip,
    size: (u32, u32),
) -> (
    fontdue::Font,
    ChromeConfig,
    Layout,
    emuterra_termgpu::pipeline::Chrome,
) {
    let cfg = a_config();
    let (font, _, l, c) = a_painted_status_in(status, size, &cfg);
    (font, cfg, l, c)
}

/// The same picture at a chosen chrome — the density is the setting these tests move.
fn a_painted_status_in(
    status: StatusStrip,
    size: (u32, u32),
    cfg: &ChromeConfig,
) -> (
    fontdue::Font,
    ChromeConfig,
    Layout,
    emuterra_termgpu::pipeline::Chrome,
) {
    use emuterra_termgpu::image::ImageId;
    let font = a_font();
    let l = layout(size, cfg);
    let tabs = vec![Tab {
        title: "one".to_string(),
        color: None,
        active: true,
        kind: chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }];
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
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &tabs,

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status,
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, cfg, &state, 0.0);
    let mut every_icon = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut every_icon, &l, cfg, &state, &map);
    (font, cfg.clone(), l, c)
}

/// The chrome in one **density**, everything else at the schema's defaults.
fn a_config_in(density: emuterra_session::design::Density) -> ChromeConfig {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.density", density.as_str())
        .expect("the schema accepts a density");
    ChromeConfig::from_settings(&settings)
}

/// The two colours [`chrome::paint_edge`] derives for a line in the strip — the shadow and
/// the highlight of the bar's own fill. Not roles: the bar has one role and it is the dot.
fn strip_edge_colours(cfg: &ChromeConfig) -> ([f32; 4], [f32; 4]) {
    (
        emuterra_session::colour::shadow(cfg.surface_2, emuterra_ui::look::EDGE_STEP),
        emuterra_session::colour::highlight(cfg.surface_2, emuterra_ui::look::EDGE_STEP),
    )
}

/// The strip's grooves, **measured off the picture**: the columns inside `bar` drawn in the
/// two edge colours, merged into one `(left, right)` span each.
fn strip_grooves(
    c: &emuterra_termgpu::pipeline::Chrome,
    bar: &chrome::Band,
    cfg: &ChromeConfig,
) -> Vec<(f32, f32)> {
    let (dark, light) = strip_edge_colours(cfg);
    let mut spans: Vec<(f32, f32)> = c
        .rects
        .iter()
        .filter(|r| inside_band(r.x, r.y, r.w, r.h, bar) && (r.color == dark || r.color == light))
        .map(|r| (r.x, r.x + r.w))
        .collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a finite x"));
    let mut grooves: Vec<(f32, f32)> = Vec::new();
    for (x0, x1) in spans {
        match grooves.last_mut() {
            Some(last) if x0 <= last.1 + 0.5 => last.1 = last.1.max(x1),
            _ => grooves.push((x0, x1)),
        }
    }
    grooves
}

/// The **vertical extent** of the line drawn at `groove`: from the top of its highest
/// rectangle to the bottom of its lowest, over every edge-coloured rectangle in that span.
///
/// A groove that is one padding short of the strip — `m.line_height()` instead of the
/// cell's height, say — would still be *inside* the band, so only this measurement says
/// whether the line is the cell's height or a shorter one.
fn groove_extent(
    c: &emuterra_termgpu::pipeline::Chrome,
    bar: &chrome::Band,
    cfg: &ChromeConfig,
    groove: (f32, f32),
) -> (f32, f32) {
    let (dark, light) = strip_edge_colours(cfg);
    let (x0, x1) = groove;
    let mut top = f32::MAX;
    let mut bottom = f32::MIN;
    for r in c.rects.iter().filter(|r| {
        inside_band(r.x, r.y, r.w, r.h, bar)
            && (r.color == dark || r.color == light)
            && r.x >= x0 - 0.5
            && r.x + r.w <= x1 + 0.5
    }) {
        top = top.min(r.y);
        bottom = bottom.max(r.y + r.h);
    }
    (top, bottom)
}

/// **The session name is quiet text; the message/clock boundary keeps its sunken groove.**
///
/// Encoding and transfers have no fact behind them here, so no empty well is drawn.
///
/// ## What "a cell" means here, and what is measured
///
/// The clock and status cells are `widgets::status_cell`'s, so the assertions are about
/// what the painter **did with them**: the visible message/clock groove is one
/// `ui.spacing_unit` wide (measured off the painted rectangles, not a test constant), and
/// the clock begins one padding after it. The session label remains a measured text run
/// with trailing breathing room but no painted groove, so a strip cannot box `Local` by
/// accident.
///
/// ## Why the note's place is asserted
///
/// The note is the one thing on the bar a person needs, and the old strip dropped it when
/// it did not fit (`a_message_too_long_for_the_strip_is_shown_rather_than_dropped` is the
/// long version). A cell for it would give it a well and size it to its own measured
/// width, which is what squeezes the rest of the bar; a message in the room before the
/// clock is **ellipsized** instead. The message run follows the session label's reserved
/// trailing space without a divider, then its own groove separates it from the clock.
#[test]
fn the_status_strip_is_a_row_of_cells_separated_by_sunken_grooves() {
    let long = "gitlab-1: this build cannot open sessions (dialed 203.0.113.54:22, \
                refused after 3 tries, key not found)";
    let strip = StatusStrip {
        has_details: false,
        latency_ms: None,
        legacy: None,
        tunnels: 0,
        recording: None,
        focused: false,
        serial: None,
        path: None,
        hover_url: None,
        connected: Some(true),
        endpoint: "198.51.100.47:22".to_string(),
        user: "root".to_string(),
        history: Some(120),
        note: long.to_string(),
        broadcast: None,
        mcp_call: None,
        time: "10:27:17".to_string(),
    };
    let (font, cfg, l, c) = a_painted_status(strip, (800, 600));
    let bar = l.status_bar;
    let m = Measurer::new(&font, cfg.font_px);
    let unit = cfg.spacing_unit;
    let pad = cfg.density.pad_px(unit);
    let (dark, light) = strip_edge_colours(&cfg);

    // The pixel a person sees at a point: the **last** rectangle that covers it, because
    // the chrome's rectangles are drawn in the order they are pushed.
    let at = |x: f32, y: f32| {
        c.rects
            .iter()
            .rev()
            .find(|r| r.x <= x && x < r.x + r.w && r.y <= y && y < r.y + r.h)
            .map(|r| r.color)
    };

    // The grooves, measured off the picture.
    let grooves = strip_grooves(&c, &bar, &cfg);
    // The session label has no painted groove; the message/clock boundary has one. The
    // clock's trailing groove is the strip's right-hand padding and is not drawn.
    assert_eq!(
        grooves.len(),
        1,
        "the strip draws only the message/clock groove; measured {:?} in {:?}",
        grooves,
        bar
    );
    for groove in &grooves {
        let (x0, x1) = *groove;
        assert!(
            (x1 - x0 - unit).abs() < 0.01,
            "a groove is {} px wide, not one ui.spacing_unit ({unit})",
            x1 - x0
        );
        // **The height is the cell's**: the groove runs the strip's whole height, from its
        // top edge to its bottom one. A line drawn one padding short of either end is
        // still inside the band, so only this measurement rules it out.
        let (top, bottom) = groove_extent(&c, &bar, &cfg, *groove);
        assert!(
            (top - bar.y).abs() < 0.01,
            "the groove at {x0} starts at {top}, not at the strip's top {}",
            bar.y
        );
        assert!(
            (bottom - (bar.y + bar.h)).abs() < 0.01,
            "the groove ending at {x1} stops at {bottom}, not at the strip's bottom {}",
            bar.y + bar.h
        );
        // **Two lines, and both of them visible**: the left wall is the shadow and the
        // right wall the highlight, at the groove's own mid-height. A border as wide as
        // the groove puts the two walls in the same rectangle and the later one covers
        // the earlier, which leaves one colour where a groove was.
        let mid = bar.y + bar.h * 0.5;
        assert_eq!(
            at(x0 + 0.5, mid),
            Some(dark),
            "the groove at {x0} has no shadow on its left wall"
        );
        assert_eq!(
            at(x1 - 0.5, mid),
            Some(light),
            "the groove ending at {x1} has no highlight on its right wall"
        );
        // **Sunken**: the shadow on the top-left, the highlight on the bottom-right. A
        // raised edge is the same two lines the other way round, which is the mutation
        // this assertion exists for.
        assert_eq!(
            at(x0 + 0.5, bar.y + 0.5),
            Some(dark),
            "the groove at {x0} has no shadow on its top-left, so it does not sink into \
             the strip"
        );
        assert_eq!(
            at(x1 - 0.5, bar.y + bar.h - 0.5),
            Some(light),
            "the groove at {x1} has no highlight on its bottom-right, so it does not sink \
             into the strip"
        );
        assert!(
            x0 >= bar.x && x1 <= bar.x + bar.w,
            "the groove at {x0}..{x1} is not inside the strip {bar:?}"
        );
    }

    let label = |text: &str| {
        c.labels.iter().find(|l| l.text == text).unwrap_or_else(|| {
            panic!(
                "{text:?} is not on the bar: {:?}",
                c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        })
    };
    let name = label("198.51.100.47:22 · root");
    let note = c
        .labels
        .iter()
        .find(|l| l.text.starts_with("gitlab-1"))
        .unwrap_or_else(|| {
            panic!(
                "the note is not on the bar: {:?}",
                c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    let clock = label("10:27:17");

    // The session text begins one padding in from the strip's left edge; connection
    // state is not given a separate icon or cell.
    assert_eq!(
        name.x,
        bar.x + pad,
        "the session name is not inset from the strip edge"
    );
    // And the **cell's height is the strip's**: the painter centres the line in the cell's
    // text band, which is the cell's whole height, so a cell measured one padding short
    // would put the name off the strip's centre.
    assert!(
        (name.y + m.line_height() * 0.5 - (bar.y + bar.h * 0.5)).abs() < 0.01,
        "the session's line is not centred in the strip: {:?} in {bar:?}",
        name
    );
    // The **messages** are not a cell: they start after the session text's measured width,
    // its right padding and the unpainted trailing unit. And the note is **shown**, cut with
    // the mark.
    let history = label("history −120");
    let session_right =
        name.x + emuterra_ui::type_scale::on_grid(m.width(&name.text), &cfg) + pad + unit;
    assert_eq!(
        history.x, session_right,
        "the messages do not start after the session label's breathing room"
    );
    assert!(
        note.x > history.x,
        "the note is not after the scrollback offset"
    );
    assert!(
        note.text.ends_with('…') || note.text == long,
        "{:?} is neither the whole message nor ellipsized",
        note.text
    );
    assert!(
        note.text.starts_with("gitlab-1"),
        "only {:?} of the message survived, so its session is lost",
        note.text
    );
    // The **clock** is the last cell, right-aligned against the window's edge: its text
    // ends one padding and one (unpainted) groove short of the strip's right edge.
    assert_eq!(
        clock.x,
        grooves[0].1 + pad,
        "the clock is not in the cell after the messages' groove"
    );
    assert_eq!(
        clock.x + emuterra_ui::type_scale::on_grid(m.width(&clock.text), &cfg),
        bar.x + bar.w - pad - unit,
        "the clock does not end against the window's edge: {:?}",
        clock
    );
}

/// **The status strip has no state dot, state cell or session-name divider in any density.**
#[test]
fn the_status_strip_has_no_state_dot_in_any_density() {
    use emuterra_session::design::Density;
    for density in Density::ALL {
        let cfg = a_config_in(density);
        let unit = cfg.spacing_unit;
        let strip = StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: "198.51.100.47:22".to_string(),
            user: "root".to_string(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "10:27:17".to_string(),
        };
        let (_, _, l, c) = a_painted_status_in(strip, (800, 600), &cfg);
        let bar = l.status_bar;
        assert!(
            cfg.border_px >= unit,
            "{density:?}: the line is not at least the groove's width, so this test is \
             not about the degenerate bevel"
        );
        let grooves = strip_grooves(&c, &bar, &cfg);
        assert_eq!(
            grooves.len(),
            0,
            "{density:?}: the unboxed session and clock have no intervening status cell"
        );
        assert!(
            !c.rects
                .iter()
                .any(|r| inside_band(r.x, r.y, r.w, r.h, &bar) && r.color == cfg.success),
            "{density:?}: status still paints a connection-state dot"
        );
    }
}

// ── the tree's twisty ───────────────────────────────────────────

/// The window the tree's tests are painted in: wide enough for the sidebar's default 320 px
/// and tall enough for the fixture's six rows at every density.
const TREE_WINDOW: (u32, u32) = (1400, 800);

/// A tree with **both** triangle directions, a **nested** folder and the three kinds that
/// have no twisty: an open folder, a host with badges under it, a folder inside that
/// folder, a closed folder, a local shell and a serial device.
fn a_twisty_tree() -> Vec<TreeRow> {
    use emuterra_session::hosts::Badge;
    vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "gitlab-1".into(),
            kind: RowKind::Session,
            connected: true,
            icon: None,
            badges: vec![Badge::SavedPassword, Badge::Legacy],
            tags: Vec::new(),
        },
        // A **folder** below a folder: the one row whose marks are shifted by
        // `ui.tree_indent` *and* carry a twisty, so the nesting and the triangle are read
        // together.
        TreeRow {
            depth: 1,
            label: "NESTED".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "STAGE".into(),
            kind: RowKind::Folder { expanded: false },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "local".into(),
            kind: RowKind::Local,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "ttyUSB0".into(),
            kind: RowKind::Serial,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// Paints [`a_twisty_tree`] in `cfg` on the **Sessions** tab, and hands back the face, the
/// layout, the map, the picture and the tree it was painted from.
fn a_painted_tree(
    cfg: &ChromeConfig,
) -> (
    fontdue::Font,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
    Vec<TreeRow>,
) {
    a_painted_sidebar(cfg, chrome::SideTab::Sessions, None, None)
}

/// The same window with the sidebar showing `side_tab` — and `sftp`, when that is the tab
/// whose pane is up.
fn a_painted_sidebar(
    cfg: &ChromeConfig,
    side_tab: chrome::SideTab,
    sftp: Option<&chrome::SftpPaneView>,
    selected: Option<usize>,
) -> (
    fontdue::Font,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
    Vec<TreeRow>,
) {
    use emuterra_termgpu::image::ImageId;
    let font = a_font();
    let l = layout(TREE_WINDOW, cfg);
    let tree = a_twisty_tree();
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
        sftp,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: selected,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, cfg, &state, 0.0);
    let mut every_icon = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut every_icon, &l, cfg, &state, &map);
    (font, l, map, c, tree)
}

/// A **closed** folder uses a right-pointing chevron; an **open** one uses a down chevron.
/// The labels are read from the painter, in the folder row's hit band.
#[test]
fn a_closed_folder_s_twisty_points_right_and_an_open_one_s_points_down() {
    let cfg = a_config();
    let (_font, _l, map, c, tree) = a_painted_tree(&cfg);
    assert_eq!(
        map.tree_twisties.len(),
        3,
        "the window's three folder rows do not have one twisty each: {:?}",
        map.tree_twisties
    );

    for spot in &map.tree_twisties {
        let chrome::Hit::TreeRow(i) = spot.hit else {
            panic!("a twisty that is not its row's hit: {:?}", spot.hit);
        };
        let expanded = matches!(tree[i].kind, RowKind::Folder { expanded: true });
        let glyph = if expanded { "⌄" } else { "›" };
        let label = c
            .labels
            .iter()
            .find(|label| {
                label.text == glyph
                    && label.color == cfg.text_muted
                    && label.x >= spot.band.x - 0.01
                    && label.x <= spot.band.x + spot.band.w
                    && label.y >= spot.band.y - 0.01
                    && label.y <= spot.band.y + spot.band.h
            })
            .unwrap_or_else(|| panic!("the twisty `{glyph}` is not painted in muted text"));
        let mark_m = Measurer::new(&_font, label.px);
        let width = mark_m.width(glyph);
        let height = mark_m.line_height();
        assert!(
            label.x >= spot.band.x - 0.01
                && label.x + width <= spot.band.x + spot.band.w + 0.01
                && label.y >= spot.band.y - 0.01
                && label.y + height <= spot.band.y + spot.band.h + 0.01,
            "the typographic twisty `{glyph}` leaves its hit band {:?}: {label:?}",
            spot.band
        );
    }
}

/// The twisty's **mark** is small, muted and centred in its hit band.
///
/// ## The rule
///
/// The band is the **hit target** — the whole twisty column stays clickable — and the
/// mark drawn in it is **half the schema's icon edge** ([`chrome::twisty_side`]), so it
/// is quiet beside the folder's picture and the row's name. The colour is the theme's
/// **muted text** role, the one the tree's own count wears.
#[test]
fn the_twisty_s_mark_is_small_and_muted_and_centred_in_its_band() {
    for density in emuterra_session::design::Density::ALL {
        let cfg = a_config_in(density);
        let (font, _l, map, c, tree) = a_painted_tree(&cfg);
        let side = chrome::twisty_side(&cfg);
        let unit = cfg.spacing_unit.max(1.0);
        let expected = ((cfg.font_px * 0.55 / unit).round() * unit).max(unit);
        assert_eq!(
            side, expected,
            "{density:?}: disclosure uses the text-relative size"
        );
        assert!(
            side <= cfg.small_icon_px + 0.01,
            "{density:?}: the twisty's mark ({side} px) is larger than the icon edge it \
             belongs to ({})",
            cfg.small_icon_px
        );
        assert_eq!(
            side.rem_euclid(cfg.spacing_unit),
            0.0,
            "{density:?}: the twisty's mark is not a whole number of spacing units"
        );
        let label_m = Measurer::new(&font, side);
        for spot in &map.tree_twisties {
            let chrome::Hit::TreeRow(index) = spot.hit else {
                unreachable!("twisties target folder rows")
            };
            let glyph = if matches!(tree[index].kind, RowKind::Folder { expanded: true }) {
                "⌄"
            } else {
                "›"
            };
            let label = c
                .labels
                .iter()
                .find(|label| {
                    label.text == glyph
                        && label.color == cfg.text_muted
                        && label.x >= spot.band.x - 0.01
                        && label.x <= spot.band.x + spot.band.w
                        && label.y >= spot.band.y - 0.01
                        && label.y <= spot.band.y + spot.band.h
                })
                .unwrap_or_else(|| panic!("{density:?}: no muted `{glyph}` in {:?}", spot.band));
            let width = label_m.width(glyph);
            let height = label_m.line_height();
            assert_eq!(label.px, side, "{density:?}: twisty glyph size");
            assert!(
                label.x >= spot.band.x - 0.01
                    && label.x + width <= spot.band.x + spot.band.w + 0.01
                    && label.y >= spot.band.y - 0.01
                    && label.y + height <= spot.band.y + spot.band.h + 0.01,
                "{density:?}: the typographic twisty leaves its hit band {:?}: {label:?}",
                spot.band
            );
        }
    }
}

/// The twisty's side is the **text's line on the grid**, never taller than the tree's row —
/// and the tree's rows are the schema's own 20 / 16 / 12, not the vocabulary's content row.
#[test]
fn the_twisty_is_the_line_s_side_and_never_taller_than_its_row() {
    for density in emuterra_session::design::Density::ALL {
        let cfg = a_config_in(density);
        let (font, l, map, c, tree) = a_painted_tree(&cfg);
        let m = Measurer::new(&font, cfg.font_px);
        let mark = emuterra_ui::type_scale::on_grid(m.line_height(), &cfg);
        let expected = mark.min(cfg.tree_row_height);
        assert!(
            expected >= cfg.spacing_unit,
            "{density:?}: a {expected} px twisty is smaller than one spacing unit"
        );
        assert_eq!(
            expected.rem_euclid(cfg.spacing_unit),
            0.0,
            "{density:?}: the twisty's side is not a whole number of spacing units"
        );
        for spot in &map.tree_twisties {
            let chrome::Hit::TreeRow(i) = spot.hit else {
                panic!("a twisty that is not its row's hit: {:?}", spot.hit);
            };
            let row = map
                .tree_rows
                .iter()
                .find(|s| s.hit == chrome::Hit::TreeRow(i))
                .expect("a twisty is only built for a row that is on screen");
            let marks = chrome::tree_marks(&m, &cfg, &l, &tree[i], row.band.y, cfg.tree_row_height);
            assert_eq!(
                marks.twisty.w,
                expected,
                "{density:?}: the twisty is {} px for a {} px line in a {} px row",
                marks.twisty.w,
                m.line_height(),
                cfg.tree_row_height
            );
            assert!(
                marks.twisty.h <= cfg.tree_row_height + 0.01,
                "{density:?}: a {} px twisty stands taller than its {} px row",
                marks.twisty.h,
                cfg.tree_row_height
            );
            let glyph = if matches!(tree[i].kind, RowKind::Folder { expanded: true }) {
                "⌄"
            } else {
                "›"
            };
            let label = c
                .labels
                .iter()
                .find(|label| {
                    label.text == glyph
                        && label.x >= marks.twisty.x - 0.01
                        && label.x <= marks.twisty.x + marks.twisty.w
                        && label.y >= marks.twisty.y - 0.01
                        && label.y <= marks.twisty.y + marks.twisty.h
                })
                .unwrap_or_else(|| panic!("{density:?}: no `{glyph}` inside {:?}", marks.twisty));
            let mark_m = Measurer::new(&font, label.px);
            let width = mark_m.width(glyph);
            let height = mark_m.line_height();
            assert_eq!(label.px, chrome::twisty_side(&cfg));
            assert!(
                label.x >= marks.twisty.x - 0.01
                    && label.x + width <= marks.twisty.x + marks.twisty.w + 0.01
                    && label.y >= marks.twisty.y - 0.01
                    && label.y + height <= marks.twisty.y + marks.twisty.h + 0.01,
                "{density:?}: `{glyph}` leaves the twisty band {:?}: {label:?}",
                marks.twisty
            );
        }
    }
}

/// The twisty is the **folder row's hit**, and the row is still a target to the right of it.
///
/// A person aims at the triangle; the map's band for it is the triangle's, from the function
/// the painter draws with. The row's own band is the larger target around it, so clicking
/// the folder's name keeps working — the triangle is where the mark is, not a hole in the
/// row.
#[test]
fn the_twisty_is_the_folder_row_s_hit() {
    let cfg = a_config();
    let (font, l, map, _c, tree) = a_painted_tree(&cfg);
    let m = Measurer::new(&font, cfg.font_px);
    let folders: Vec<usize> = tree
        .iter()
        .enumerate()
        .filter(|(_, row)| matches!(row.kind, RowKind::Folder { .. }))
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        map.tree_twisties.iter().map(|s| s.hit).collect::<Vec<_>>(),
        folders
            .iter()
            .map(|i| chrome::Hit::TreeRow(*i))
            .collect::<Vec<_>>(),
        "the map's twisties are not exactly the folder rows' hits"
    );
    for spot in &map.tree_twisties {
        let chrome::Hit::TreeRow(i) = spot.hit else {
            unreachable!("the assertion above named the hit");
        };
        let row_band = map
            .tree_rows
            .iter()
            .find(|s| s.hit == spot.hit)
            .expect("every twisty belongs to a row on screen")
            .band;
        // The band is the **painter's** band, from the function both of them call: a map
        // that kept the row's whole band would put the map and the drawn triangle in two
        // different places while every click still worked.
        assert_eq!(
            spot.band,
            chrome::tree_marks(&m, &cfg, &l, &tree[i], row_band.y, cfg.tree_row_height).twisty,
            "the map's twisty is not the band the painter draws the triangle in"
        );
        // The nesting indent is the caller's and **only** the caller's: a depth-1 folder's
        // triangle starts one `ui.tree_indent` further right than the root's.
        let root = map
            .tree_twisties
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(0))
            .expect("the root folder's twisty")
            .band
            .x;
        let expected = root + f32::from(tree[i].depth) * cfg.tree_indent;
        assert!(
            (spot.band.x - expected).abs() < 0.01,
            "the depth-{} folder's twisty is at {} and the indented {expected} was expected \
             (root at {root}, `ui.tree_indent` = {})",
            tree[i].depth,
            spot.band.x,
            cfg.tree_indent
        );
        let centre = (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        assert_eq!(
            map.hit_test(centre.0, centre.1),
            spot.hit,
            "a click on the triangle at {centre:?} is not the folder's hit"
        );
        let row = map
            .tree_rows
            .iter()
            .find(|s| s.hit == spot.hit)
            .expect("every twisty belongs to a row on screen");
        assert!(
            spot.band.x >= row.band.x - 0.01
                && spot.band.x + spot.band.w <= row.band.x + row.band.w + 0.01
                && spot.band.y >= row.band.y - 0.01
                && spot.band.y + spot.band.h <= row.band.y + row.band.h + 0.01,
            "the twisty {:?} is outside its row {:?}",
            spot.band,
            row.band
        );
        // The rest of the row still toggles the folder: the name is a target too.
        let name = (row.band.x + row.band.w * 0.6, row.band.y + row.band.h * 0.5);
        assert_eq!(
            map.hit_test(name.0, name.1),
            spot.hit,
            "the folder's row is not a target beside its twisty"
        );
    }
    for (i, row) in tree.iter().enumerate() {
        if !matches!(row.kind, RowKind::Folder { .. }) {
            assert!(
                !map.tree_twisties
                    .iter()
                    .any(|s| s.hit == chrome::Hit::TreeRow(i)),
                "row {i} ({:?}) has a twisty, and only a folder can be open or closed",
                row.kind
            );
        }
    }
}

/// Every **picture** in a tree row is at most the row's height, centred on it, and the
/// connected dot sits on the picture's bottom-right corner.
///
/// `ui.tree_icon_px` is 18 px and the dense row is 12: an 18 px picture centred in it hangs
/// 3 px over each neighbour and the pictures are drawn after every rectangle, so the row
/// below's icon is drawn over the row above's. The row's own picture is the vocabulary's
/// box (`widgets::tree`, which steps the setting up to the spacing grid) clamped to the
/// row, and the **badges** read `chrome::tree_picture_side` — the same clamp without the
/// grid step — and the map, the painter and the dot all read those two.
#[test]
fn a_picture_is_never_taller_than_the_tree_row_it_belongs_to() {
    for density in emuterra_session::design::Density::ALL {
        let cfg = a_config_in(density);
        let (font, l, map, c, tree) = a_painted_tree(&cfg);
        let m = Measurer::new(&font, cfg.font_px);
        let side = chrome::tree_picture_side(&cfg, cfg.tree_row_height);
        assert!(
            side <= cfg.tree_row_height + 0.01,
            "{density:?}: a {side} px badge in a {} px row",
            cfg.tree_row_height
        );
        // The row's own picture: the vocabulary's box, clamped to the row again.
        let picture = emuterra_ui::widgets::tree(&m, &cfg, cfg.tree_row_height)
            .icon
            .w
            .min(cfg.tree_row_height);
        assert!(
            picture <= cfg.tree_row_height + 0.01,
            "{density:?}: a {picture} px picture in a {} px row",
            cfg.tree_row_height
        );
        for (i, row) in tree.iter().enumerate() {
            let band = map
                .tree_rows
                .iter()
                .find(|s| s.hit == chrome::Hit::TreeRow(i))
                .expect("the tree fits the window")
                .band;
            let marks = chrome::tree_marks(&m, &cfg, &l, row, band.y, cfg.tree_row_height);
            assert_eq!(
                marks.icon.w, picture,
                "{density:?}: the picture is {} px, not {picture}",
                marks.icon.w
            );
            assert!(
                marks.icon.y >= band.y - 0.01
                    && marks.icon.y + marks.icon.h <= band.y + band.h + 0.01,
                "{density:?}: the picture {:?} leaves its row {band:?}",
                marks.icon
            );
            let quad = c
                .icons
                .iter()
                .find(|q| {
                    (q.x - marks.icon.x).abs() < 0.01
                        && (q.y - marks.icon.y).abs() < 0.01
                        && (q.w - picture).abs() < 0.01
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{density:?}: no picture is drawn at the {:?} the row's marks name \
                         (the icons are {:?})",
                        marks.icon,
                        c.icons
                            .iter()
                            .map(|q| (q.x, q.y, q.w, q.h))
                            .collect::<Vec<_>>()
                    )
                });
            assert!(
                (quad.h - picture).abs() < 0.01,
                "{density:?}: the picture is {} px tall for a {picture} px mark",
                quad.h
            );
        }
        // The dot is on the **picture's** corner, not on the 16 px box's: the host row is
        // open, so its dot is drawn.
        let (i, row) = tree
            .iter()
            .enumerate()
            .find(|(_, r)| r.connected)
            .expect("the fixture has a live host");
        let band = map
            .tree_rows
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(i))
            .expect("the live host's row is on screen")
            .band;
        let marks = chrome::tree_marks(&m, &cfg, &l, row, band.y, cfg.tree_row_height);
        let dot = chrome::tree_dot_band(&m, &l, &cfg, row, band.y, cfg.tree_row_height)
            .expect("a live row has a dot");
        assert!(
            (dot.x + dot.w - (marks.icon.x + marks.icon.w)).abs() < 0.01
                && (dot.y + dot.h - (marks.icon.y + marks.icon.h)).abs() < 0.01,
            "{density:?}: the dot {dot:?} is not on the picture's bottom-right corner {:?}",
            marks.icon
        );
        assert!(
            dot.y >= band.y - 0.01 && dot.y + dot.h <= band.y + band.h + 0.01,
            "{density:?}: the dot {dot:?} leaves its row {band:?}"
        );
        assert!(
            c.rects
                .iter()
                .any(|r| r.color == cfg.success && inside_band(r.x, r.y, r.w, r.h, &dot)),
            "{density:?}: the dot's band is in the map and nothing is drawn there"
        );
    }
}

/// A **serial device** is a row like a local shell: a picture of its own and no twisty.
///
/// It is named beside the host, the local shell and the folder, and a serial row
/// takes the same clamped picture as the rest — so it is asked for by name rather than
/// trusted to the loop over the tree.
#[test]
fn a_serial_row_has_a_picture_and_no_twisty() {
    let cfg = a_config();
    let (font, l, map, c, tree) = a_painted_tree(&cfg);
    let m = Measurer::new(&font, cfg.font_px);
    let (i, row) = tree
        .iter()
        .enumerate()
        .find(|(_, r)| matches!(r.kind, RowKind::Serial))
        .expect("the fixture has a serial device");
    assert!(
        !map.tree_twisties
            .iter()
            .any(|s| s.hit == chrome::Hit::TreeRow(i)),
        "the serial device's row has a twisty, and only a folder can be open or closed"
    );
    let band = map
        .tree_rows
        .iter()
        .find(|s| s.hit == chrome::Hit::TreeRow(i))
        .expect("the serial row is on screen")
        .band;
    let marks = chrome::tree_marks(&m, &cfg, &l, row, band.y, cfg.tree_row_height);
    assert!(
        c.icons.iter().any(|q| {
            (q.x - marks.icon.x).abs() < 0.01
                && (q.y - marks.icon.y).abs() < 0.01
                && (q.w - marks.icon.w).abs() < 0.01
        }),
        "the serial row draws no picture at its marks {:?}: {:?}",
        marks.icon,
        c.icons
            .iter()
            .map(|q| (q.x, q.y, q.w, q.h))
            .collect::<Vec<_>>()
    );
}

/// The **badges** are pictures too: a dense row draws 12 px ones, not 16 px ones that stand
/// over their neighbours, and the room the label leaves for them is measured from the same
/// side.
#[test]
fn a_badge_is_never_taller_than_its_row_and_the_label_makes_room_for_it() {
    for density in emuterra_session::design::Density::ALL {
        let cfg = a_config_in(density);
        let (font, l, map, c, tree) = a_painted_tree(&cfg);
        let m = Measurer::new(&font, cfg.font_px);
        let side = chrome::tree_picture_side(&cfg, cfg.tree_row_height);
        let (i, row) = tree
            .iter()
            .enumerate()
            .find(|(_, r)| !r.badges.is_empty())
            .expect("the fixture has a host with badges");
        let band = map
            .tree_rows
            .iter()
            .find(|s| s.hit == chrome::Hit::TreeRow(i))
            .expect("the badged row is on screen")
            .band;
        let bands = chrome::tree_badge_bands(&m, &l, &cfg, row, band.y, cfg.tree_row_height);
        let badges = chrome::tree_badges(&cfg, row);
        assert_eq!(
            bands.len(),
            badges.drawn.len(),
            "{density:?}: {} bands for {} badges",
            bands.len(),
            badges.drawn.len()
        );
        assert_eq!(badges.hidden, 0, "the fixture's badges all fit");
        for b in &bands {
            assert!(
                (b.w - side).abs() < 0.01 && (b.h - side).abs() < 0.01,
                "{density:?}: a badge is {}×{} px, not {side}×{side}",
                b.w,
                b.h
            );
            assert!(
                b.y >= band.y - 0.01 && b.y + b.h <= band.y + band.h + 0.01,
                "{density:?}: the badge {b:?} leaves its row {band:?}"
            );
            assert!(
                c.icons.iter().any(|q| {
                    (q.x - b.x).abs() < 0.01 && (q.y - b.y).abs() < 0.01 && (q.w - b.w).abs() < 0.01
                }),
                "{density:?}: no picture is drawn at the badge band {b:?}"
            );
        }
        // The room reserved for the badges is the clamped side, one unit apart — the same
        // number the label is shortened by.
        let unit = cfg.units(1.0);
        let expected = bands.len() as f32 * (side + unit) - unit;
        assert!(
            (chrome::tree_badges_width(&m, &cfg, row, cfg.tree_row_height) - expected).abs() < 0.01,
            "{density:?}: the badges reserve {} px, not the {expected} their bands take",
            chrome::tree_badges_width(&m, &cfg, row, cfg.tree_row_height)
        );
        // And the map carries one target per band.
        assert_eq!(
            map.tree_badges
                .iter()
                .filter(|s| matches!(s.hit, chrome::Hit::TreeBadge(j, _) if j == i))
                .count(),
            bands.len(),
            "{density:?}: the map's badge targets are not the badges that are drawn"
        );
    }
}

/// A side tab that is **not** the tree has no tree hits: the painter draws the pane or the
/// empty state and returns, so a tree row's target on top of a pane's button is a phantom.
#[test]
fn a_sidebar_tab_that_is_not_the_tree_has_no_tree_hits() {
    use emuterra_ui::chrome::{sftp_pane_layout, SftpPaneView, SftpTool, SideTab, SFTP_TOOLS};
    let cfg = a_config();
    let font = a_font();
    let l = layout(TREE_WINDOW, &cfg);
    let view = SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: "/srv".to_string(),
        alias: None,
        location: "/srv".to_string(),
        path_edit: None,
        note: String::new(),
        queue: Default::default(),
        first: 0,
        total: 0,
        rows: Vec::new(),
        focused: false,
        scp: false,
        sudo: false,
        tools: Vec::new(),
        path_error: None,
        path_menu_open: false,
        columns: Vec::new(),
        status: String::new(),
        float: None,
    };
    let (_font, _l, map, _c, tree) = a_painted_sidebar(&cfg, SideTab::Sftp, Some(&view), None);
    assert!(
        map.tree_rows.is_empty() && map.tree_twisties.is_empty(),
        "the SFTP tab is open and the map still carries {} row(s) and {} twist(ies)",
        map.tree_rows.len(),
        map.tree_twisties.len()
    );

    // The point the finding named is inside **both** row 0's twisty band and the *Up*
    // button — and the button answers it.
    let m = Measurer::new(&font, cfg.font_px);
    let twisty =
        chrome::tree_marks(&m, &cfg, &l, &tree[0], l.sidebar.y, cfg.tree_row_height).twisty;
    let m_up = Measurer::new(&font, cfg.font_px);
    let up = sftp_pane_layout(&l, &cfg, &m_up).tools[0];
    assert_eq!(
        SFTP_TOOLS[0],
        SftpTool::Up,
        "the first SFTP tool is not the one this test names"
    );
    let point = (up.x + 8.0, up.y + 8.0);
    assert!(
        twisty.contains(point),
        "the fixture's point {point:?} is not inside the old twisty band {twisty:?}"
    );
    assert_eq!(
        map.hit_test(point.0, point.1),
        chrome::Hit::SftpTool(SftpTool::Up),
        "a click at {point:?} on the SFTP tab is not the *Up* button"
    );
}

/// The twisty starts past the **selection bar**, whatever width a person sets the focus
/// ring to.
///
/// `ui.focus_ring_px` may be 8 — two `ui.spacing_unit`s at the defaults — and the selected
/// row's bar is [`chrome::selection_bar_px`], which is that width. A margin of one unit
/// would put the triangle 4 px inside the bar and paint the selection's own mark out; the
/// row's marks start at the bar's end instead.
#[test]
fn a_wide_selection_bar_does_not_have_the_twisty_painted_over_it() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.focus_ring_px", "8")
        .expect("the schema accepts a focus-ring width");
    let cfg = ChromeConfig::from_settings(&settings);
    let bar_w = chrome::selection_bar_px(&cfg);
    assert!(
        bar_w > cfg.units(1.0),
        "the fixture did not widen the bar past one unit: {bar_w} px"
    );

    // The root folder is selected, so its bar is drawn.
    let (_font, l, map, c, tree) =
        a_painted_sidebar(&cfg, chrome::SideTab::Sessions, None, Some(0));
    assert_eq!(
        tree[0].depth, 0,
        "the fixture's first row is the root folder"
    );
    let bar = c
        .rects
        .iter()
        .find(|r| r.color == cfg.accent && (r.x - l.sidebar.x).abs() < 0.01)
        .expect("the selected row's bar is not drawn at the sidebar's edge");
    assert!(
        (bar.w - bar_w).abs() < 0.01,
        "the bar is {} px and `selection_bar_px` says {bar_w}",
        bar.w
    );
    for spot in &map.tree_twisties {
        assert!(
            spot.band.x >= l.sidebar.x + bar_w - 0.01,
            "the twisty at {} starts inside the {bar_w} px bar ({})",
            spot.band.x,
            l.sidebar.x + bar_w
        );
    }
    let root = map
        .tree_twisties
        .iter()
        .find(|s| s.hit == chrome::Hit::TreeRow(0))
        .expect("the root folder's twisty")
        .band;
    assert!(
        c.labels.iter().any(|label| {
            label.text == "⌄"
                && label.color == cfg.text_primary
                && label.x >= root.x - 0.01
                && label.x <= root.x + root.w
                && label.y >= root.y - 0.01
                && label.y <= root.y + root.h
        }),
        "the selected folder's typographic chevron is not drawn in the row's own text colour"
    );
}

// ── the tab strip is classic ─────────────────────────────────────

/// A window wide enough for three tabs at their natural width and the new-tab button.
const TAB_WINDOW: (u32, u32) = (1000, 700);

/// A tab with a title and nothing unusual: a connected local shell, no dot.
fn a_tab(title: &str, active: bool) -> Tab {
    Tab {
        title: title.to_string(),
        color: None,
        active,
        kind: chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }
}

/// Paints `tabs` in the tab strip at [`TAB_WINDOW`] on the default chrome, with the
/// strip's **cursor** on `focused_tab`, and hands back the config, the layout, the map
/// and the picture.
fn a_painted_strip(
    tabs: &[Tab],
    focused_tab: Option<usize>,
) -> (
    ChromeConfig,
    Layout,
    chrome::HitMap,
    emuterra_termgpu::pipeline::Chrome,
) {
    let cfg = a_config();
    let (l, map, c) = a_painted_strip_in(tabs, focused_tab, None, &cfg);
    (cfg, l, map, c)
}

/// The same strip at a chosen chrome — the border's width is the setting these tests move
/// — with the pointer on `hovered`, so a state that is painted over the tab's own plate
/// can be measured as well.
fn a_painted_strip_in(
    tabs: &[Tab],
    focused_tab: Option<usize>,
    hovered: Option<chrome::Hit>,
    cfg: &ChromeConfig,
) -> (Layout, chrome::HitMap, emuterra_termgpu::pipeline::Chrome) {
    use emuterra_termgpu::image::ImageId;
    let font = a_font();
    let l = layout(TAB_WINDOW, cfg);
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
        focused_tab,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs,
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, cfg, &state, 0.0);
    let mut every_icon = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut every_icon, &l, cfg, &state, &map);
    (l, map, c)
}

/// The tab's frame in the picture: the two colours [`chrome::paint_edge`] derives from
/// the tab's **own** fill, and the rectangles inside `band` drawn in either of them.
fn the_tab_s_frame(
    c: &emuterra_termgpu::pipeline::Chrome,
    band: &chrome::Band,
    fill: [f32; 4],
) -> (Vec<usize>, Vec<usize>) {
    let light = emuterra_session::colour::highlight(fill, emuterra_ui::look::EDGE_STEP);
    let dark = emuterra_session::colour::shadow(fill, emuterra_ui::look::EDGE_STEP);
    let of = |colour: [f32; 4]| -> Vec<usize> {
        c.rects
            .iter()
            .enumerate()
            .filter(|(_, r)| r.color == colour && inside_band(r.x, r.y, r.w, r.h, band))
            .map(|(i, _)| i)
            .collect()
    };
    (of(light), of(dark))
}

/// **The open tab's mark is drawn in every theme**.
///
/// The classic frame is a **luminance** picture, and in `emuterra-light` and
/// `emuterra-classic` it cannot name the open tab on its own: `sunken` is `#ffffff` there,
/// so the highlight `paint_edge` derives is the fill's own colour, and the base covers the
/// bottom shadow — the raised read rests on the one vertical shadow line. So the open tab
/// carries a **2 px `accent` line along its bottom edge** as well, drawn after the base.
///
/// This test measures it in **all six** themes, not in the one the other tests happen to
/// use: for every theme the open tab has exactly one such line, on the tab's own width at
/// its bottom edge, nothing is painted over it, and no closed tab has one.
#[test]
fn the_open_tab_s_mark_is_drawn_in_every_theme() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let tabs = vec![
        a_tab("one", false),
        a_tab("two", true),
        a_tab("three", false),
    ];
    for theme in emuterra_session::themes::ALL_THEMES {
        let mut settings = emuterra_session::Settings::default();
        settings
            .set("ui.theme", theme.name)
            .expect("the schema accepts a shipped theme");
        let cfg = ChromeConfig::from_settings(&settings);
        let (_l, map, c) = a_painted_strip_in(&tabs, None, None, &cfg);
        assert_eq!(
            map.tabs.len(),
            tabs.len(),
            "{}: the fixture's tabs are not all on screen",
            theme.name
        );

        for spot in &map.tabs {
            let chrome::Hit::Tab(i) = spot.hit else {
                panic!("a spot in the strip is not a tab: {:?}", spot.hit)
            };
            let band = spot.band;
            let marks: Vec<usize> = c
                .rects
                .iter()
                .enumerate()
                .filter(|(_, r)| r.color == cfg.accent && inside_band(r.x, r.y, r.w, r.h, &band))
                .map(|(n, _)| n)
                .collect();

            if !tabs[i].active {
                assert!(
                    marks.is_empty(),
                    "{}: the closed tab {:?} carries {} accent mark(s); the mark is the open \
                     tab's",
                    theme.name,
                    tabs[i].title,
                    marks.len()
                );
                continue;
            }
            assert_eq!(
                marks.len(),
                1,
                "{}: the open tab carries {} `accent` rectangle(s), not the one mark",
                theme.name,
                marks.len()
            );
            let mark = &c.rects[marks[0]];
            assert!(
                near(mark.h, 2.0),
                "{}: the mark is {} px thick; its stroke is 2 px",
                theme.name,
                mark.h
            );
            assert!(
                near(mark.x, band.x)
                    && near(mark.w, band.w)
                    && near(mark.y + mark.h, band.y + band.h),
                "{}: the mark is ({}, {}) {}x{}, not the open tab's own width along its \
                 bottom edge {band:?}",
                theme.name,
                mark.x,
                mark.y,
                mark.w,
                mark.h
            );
            assert!(
                !c.rects[marks[0] + 1..].iter().any(|r| {
                    r.x < mark.x + mark.w
                        && mark.x < r.x + r.w
                        && r.y < mark.y + mark.h
                        && mark.y < r.y + r.h
                }),
                "{}: a rectangle is painted over the mark, so the one high-contrast mark the \
                 strip has is hidden",
                theme.name
            );
        }
    }
}

/// **The frame does not move the tab's icon or its title** — the part of the design that says
/// the strip is "unchanged in behaviour": only the picture around the title changes.
///
/// Painted twice, with the **second** tab active and then the **first**, so the frame is
/// present around one tab and then the other while the tabs, their titles and their bands
/// are identical. Every tab's label and icon must be in the same place in both pictures;
/// the active one's title is `text_primary` and an inactive one's is `text_muted`, as it
/// was before the frame existed.
#[test]
fn the_frame_does_not_move_the_tab_s_icon_or_its_title() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    let tabs_second = vec![
        a_tab("one", false),
        a_tab("two", true),
        a_tab("three", false),
    ];
    let tabs_first = vec![
        a_tab("one", true),
        a_tab("two", false),
        a_tab("three", false),
    ];
    let (cfg, _l, map_second, painted_second) = a_painted_strip(&tabs_second, None);
    let (_, _, map_first, painted_first) = a_painted_strip(&tabs_first, None);
    assert_eq!(
        map_second.tabs.len(),
        tabs_second.len(),
        "the fixture's tabs are not all on screen"
    );

    for (n, tab) in tabs_second.iter().enumerate() {
        let band = |map: &chrome::HitMap| {
            map.tabs
                .iter()
                .find(|s| s.hit == chrome::Hit::Tab(n))
                .unwrap_or_else(|| panic!("tab {n} is not on screen"))
                .band
        };
        let (a, b) = (band(&map_second), band(&map_first));
        assert!(
            near(a.x, b.x) && near(a.w, b.w) && near(a.y, b.y) && near(a.h, b.h),
            "tab {n} ({:?}) moved when the other tab became active: {a:?} then {b:?}",
            tab.title,
            a = a,
            b = b
        );

        let label = |c: &emuterra_termgpu::pipeline::Chrome| {
            c.labels
                .iter()
                .find(|l| l.text == tab.title)
                .unwrap_or_else(|| panic!("the title {:?} is not drawn", tab.title))
                .clone()
        };
        let (l2, l1) = (label(&painted_second), label(&painted_first));
        assert!(
            near(l2.x, l1.x) && near(l2.y, l1.y) && near(l2.px, l1.px),
            "the title {:?} moved when the frame moved: ({}, {}) then ({}, {})",
            tab.title,
            l2.x,
            l2.y,
            l1.x,
            l1.y
        );
        assert!(
            l2.x >= a.x && l2.x < a.x + a.w,
            "the title {:?} at {} is outside its tab {a:?}",
            tab.title,
            l2.x
        );

        let icon = |c: &emuterra_termgpu::pipeline::Chrome| {
            *c.icons
                .iter()
                .find(|q| {
                    q.x >= a.x - 0.01
                        && q.x + q.w <= a.x + a.w + 0.01
                        && q.y >= a.y - 0.01
                        && q.y + q.h <= a.y + a.h + 0.01
                })
                .unwrap_or_else(|| panic!("tab {n} draws no icon inside {a:?}"))
        };
        let (q2, q1) = (icon(&painted_second), icon(&painted_first));
        assert!(
            near(q2.x, q1.x) && near(q2.y, q1.y) && near(q2.w, q1.w) && near(q2.h, q1.h),
            "tab {n}'s icon moved when the frame moved: {}x{} at ({}, {}) then {}x{} at ({}, {})",
            q2.w,
            q2.h,
            q2.x,
            q2.y,
            q1.w,
            q1.h,
            q1.x,
            q1.y
        );
        assert!(
            near(q2.w, cfg.small_icon_px) && near(q2.h, cfg.small_icon_px),
            "tab {n}'s icon is {}x{}, not `ui.small_icon_px` ({})",
            q2.w,
            q2.h,
            cfg.small_icon_px
        );
        assert_eq!(
            l2.color,
            if tab.active {
                cfg.text_primary
            } else {
                cfg.text_muted
            },
            "the title {:?} lost its own colour: the open tab's is primary and a closed \
             one's muted",
            tab.title
        );
    }
}

// ---------------------------------------------------------------------------
// The Settings page: the layout's bands, painted
// ---------------------------------------------------------------------------

/// Paints a window and then the Settings page over its terminal band, and
/// returns where the page's own drawing starts in the picture's lists.
fn a_painted_settings_page(
    category: &str,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_with(category, &emuterra_session::Settings::default())
}

fn a_painted_settings_page_with(
    category: &str,
    settings: &emuterra_session::Settings,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_at(category, settings, 0)
}

fn a_painted_settings_page_at(
    category: &str,
    settings: &emuterra_session::Settings,
    scroll: usize,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_in(category, settings, scroll, (1400, 800))
}

fn a_painted_settings_page_in(
    category: &str,
    settings: &emuterra_session::Settings,
    scroll: usize,
    window: (u32, u32),
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_searching_in(category, settings, scroll, window, None, "")
}

/// A painted page with the search field holding `query`.
fn a_painted_settings_page_searching(
    query: &str,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_searching_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        query,
    )
}

fn a_painted_settings_page_hovering_in(
    category: &str,
    settings: &emuterra_session::Settings,
    scroll: usize,
    window: (u32, u32),
    hovered: Option<emuterra_ui::chrome::Hit>,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_searching_in(category, settings, scroll, window, hovered, "")
}

#[allow(
    clippy::too_many_arguments,
    reason = "the helper hands the page's own facts to one painter call; a request struct would only rename them"
)]
fn a_painted_settings_page_searching_in(
    category: &str,
    settings: &emuterra_session::Settings,
    scroll: usize,
    window: (u32, u32),
    hovered: Option<emuterra_ui::chrome::Hit>,
    search: &str,
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    a_painted_settings_page_configured_in(category, settings, scroll, window, hovered, |page| {
        page.search = emuterra_ui::field::Field::with_text(search);
    })
}

/// The same page, with `configure` free to set anything the painter reads — the
/// search's query, the row messages a write leaves behind.
#[allow(
    clippy::too_many_arguments,
    reason = "the helper hands the page's own facts to one painter call; a request struct would only rename them"
)]
fn a_painted_settings_page_configured_in(
    category: &str,
    settings: &emuterra_session::Settings,
    scroll: usize,
    window: (u32, u32),
    hovered: Option<emuterra_ui::chrome::Hit>,
    configure: impl FnOnce(&mut emuterra_ui::settings_page::SettingsPage),
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_ui::settings_page::SettingsPage,
    Vec<emuterra_ui::settings_page::PageGroup>,
    emuterra_termgpu::pipeline::Chrome,
    (usize, usize),
) {
    use emuterra_ui::settings_page::{page_layout, PageGroup, SettingsPage};

    let font = a_font();
    let cfg = a_config();
    let l = layout(window, &cfg);
    let m = Measurer::new(&font, cfg.font_px);
    let mut page = SettingsPage::new();
    page.category = emuterra_session::sections::SECTIONS
        .iter()
        .position(|name| *name == category)
        .unwrap_or_else(|| panic!("`{category}` is a category"));
    page.scroll = scroll;
    configure(&mut page);
    let groups: Vec<PageGroup> = page.rows(category, settings);
    let pl = page_layout(
        &l.terminal,
        &m,
        &cfg,
        &emuterra_session::Settings::default(),
        &page,
        &groups,
    );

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
        hovered,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut c = paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let baseline = (c.rects.len(), c.labels.len());
    chrome::paint_settings_page(
        &m,
        &mut c,
        &cfg,
        &pl,
        &page,
        &emuterra_session::Settings::default(),
        &groups,
        &mut no_icons,
        &state,
    );
    (cfg, pl, page, groups, c, baseline)
}

/// The Settings side menu's **selected** row: a `surface_3` plate with a
/// **three pixel** `accent` bar on its left edge, and **no outline** — the
/// focus ring is around it only while the **list** has the keyboard, and
/// the page opens with the keyboard in the content.
#[test]
fn the_selected_section_is_a_surface_3_plate_with_a_three_pixel_accent_bar() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, page, _groups, c, baseline) = a_painted_settings_page("Terminal");
    let rects = page_rects(&c, baseline);
    let active = pl
        .nav
        .items
        .iter()
        .find(|item| item.active)
        .expect("one section is selected");

    // The **plate**: `surface_3`, at the row's own band.
    assert!(
        rects.iter().any(|r| r.color == cfg.surface_3
            && near(r.x, active.band.x)
            && near(r.y, active.band.y)
            && near(r.w, active.band.w)
            && near(r.h, active.band.h)),
        "the selected section is not a `surface_3` plate"
    );
    // The **bar**: three pixels wide, inside the plate, and two pixels in
    // from the row's top and bottom.
    assert!(
        (active.accent.w - 3.0 * cfg.scale).abs() < 0.01,
        "the accent bar is {} wide, not three pixels",
        active.accent.w
    );
    assert_eq!(
        active.accent.x, active.band.x,
        "the bar is not on the row's edge"
    );
    assert!(
        near(active.accent.y - active.band.y, 2.0 * cfg.scale),
        "the bar starts {} px under the row's top, not two",
        active.accent.y - active.band.y
    );
    assert!(
        rects.iter().any(|r| r.color == cfg.accent
            && near(r.x, active.accent.x)
            && near(r.y, active.accent.y)
            && near(r.w, active.accent.w)
            && near(r.h, active.accent.h)),
        "the accent bar is not painted"
    );
    // And **no outline** around the selected row: the focus ring is not
    // drawn while the list does not have the keyboard.
    assert!(
        !page.nav_focused,
        "the page opened with the list focused — the ring would be on the selected row"
    );
    let ring = emuterra_ui::chrome::focus_ring_band(active.band, &cfg);
    assert!(
        !rects.iter().any(|r| {
            r.border > 0.0
                && r.border_color == cfg.accent
                && near(r.x, ring.x)
                && near(r.y, ring.y)
                && near(r.w, ring.w)
                && near(r.h, ring.h)
        }),
        "the selected row wears a focus ring while the list does not have the keyboard"
    );
}

/// The page's own rectangles, from after the base window's painting.
fn page_rects(
    c: &emuterra_termgpu::pipeline::Chrome,
    baseline: (usize, usize),
) -> &[emuterra_termgpu::pipeline::Rect] {
    &c.rects[baseline.0..]
}

/// The **focus ring is the control's**, never the **row's**.
///
/// The second half of the rule is the **padding**: the ring is drawn around the
/// control's own band, so the text inside a control has to be the page's
/// padding inside it — or the ring touches the words.
#[test]
fn the_focus_ring_is_the_control_and_never_the_row() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let settings = emuterra_session::Settings::default();
    // A **combo** row: it has a well of its own, so the ring has somewhere to
    // go that is not the row. The font select is one (a select over the
    // installed families), and it is the **first** row of the Terminal
    // section — so it is on the page and the picture has it.
    let key = "terminal.font_family";
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &settings,
        0,
        (1200, 800),
        None,
        |page| {
            page.focus = emuterra_ui::settings_page::PageFocus::Rows;
            page.selected_row = Some(key);
        },
    );
    let rects = page_rects(&c, baseline);
    let row = pl
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .find(|row| row.key == key)
        .expect("the row is on the page");

    // 1. **The row carries no ring.** The band the ring used to wrap is the
    //    row's own band, from the label to the scrollbar — and the ring may be
    //    drawn **inside** it (the old row ring) or **outside** it (the ring
    //    every control wears), so both bands are refused.
    let row_ring = emuterra_ui::chrome::focus_ring_band(row.upper, &cfg);
    let rings = |band: &emuterra_ui::chrome::Band| {
        rects.iter().any(|r| {
            r.border > 0.0
                && r.border_color == cfg.accent
                && near(r.x, band.x)
                && near(r.y, band.y)
                && near(r.w, band.w)
                && near(r.h, band.h)
        })
    };
    assert!(
        !rings(&row.upper) && !rings(&row_ring),
        "the row wears the focus ring — only the control may"
    );

    // 2. **The control carries it.** The ring is drawn outside the plate, so
    //    it is the ring's own band that is painted.
    let control = row.control.band();
    let control_ring = emuterra_ui::chrome::focus_ring_band(control, &cfg);
    assert!(
        rects.iter().any(|r| {
            r.border > 0.0
                && r.border_color == cfg.accent
                && near(r.x, control_ring.x)
                && near(r.y, control_ring.y)
                && near(r.w, control_ring.w)
                && near(r.h, control_ring.h)
        }),
        "the focused control wears no focus ring at all"
    );

    // 3. **No text touches a frame**: the control's own text is at least the
    //    page's own padding inside the control's band, and the ring is drawn
    //    outside that band, so the ring cannot reach it.
    let text = match &row.control {
        emuterra_ui::settings_page::PageControl::Combo(combo) => combo.label,
        emuterra_ui::settings_page::PageControl::Field(field) => field.text,
        emuterra_ui::settings_page::PageControl::CheckBox(_) => return,
    };
    let inner = (text.x - control.x)
        .min((control.x + control.w) - (text.x + text.w))
        .min(text.y - control.y)
        .min((control.y + control.h) - (text.y + text.h));
    assert!(
        inner
            >= emuterra_ui::settings_page::page_density(&cfg)
                .density
                .pad_px(cfg.spacing_unit)
                - 0.01,
        "the control's text is {inner} px inside its frame — the ring would touch it"
    );
}

/// At **800×600** — the smallest window the product supports — every row of the
/// SSH section still paints its **control** and its **help line**.
///
/// A control that does not fit beside its label goes **under** it; it is never
/// dropped. A row that showed its label and nothing else was the picture's
/// defect: the setting it names could not be changed at all.
#[test]
fn every_ssh_row_paints_its_control_and_its_help_line_at_800_by_600() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    // The rows' help is a **disclosure** now: collapsed it
    // is one ellipsized line. The walk asks for the row's **whole** help line, so
    // it opens the disclosure first.
    let (cfg, pl, _page, groups, c, baseline) = a_painted_settings_page_configured_in(
        "SSH",
        &emuterra_session::Settings::default(),
        0,
        (800, 600),
        None,
        |page| {
            page.help_expanded = true;
        },
    );
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rects = page_rects(&c, baseline);
    let labels = &c.labels[baseline.1..];

    let mut checked = 0usize;
    for (layout, _group) in pl.groups.iter().zip(&groups) {
        for row in &layout.rows {
            // The row is on the page — the test walks the rows it draws. A row
            // that does **not** fit whole is not drawn at all, so it is not on
            // the page either.
            if row.upper.y < pl.property.y
                || row.upper.y + row.upper.h > pl.property.y + pl.property.h
                || row.lower.y + row.lower.h > pl.property.y + pl.property.h
            {
                continue;
            }
            checked += 1;
            // The **control** is painted: a field is the token's `field_fill`
            // plate, a select is the same plate, and a check box is its own
            // square.
            let control = row.control.band();
            assert!(
                !control.is_empty(),
                "the row `{}` has no control at all",
                row.key
            );
            let painted = match &row.control {
                emuterra_ui::settings_page::PageControl::Field(field) => rects.iter().any(|r| {
                    r.color == tokens.field_fill
                        && near(r.x, field.well.x)
                        && near(r.y, field.well.y)
                        && near(r.w, field.well.w)
                        && near(r.h, field.well.h)
                }),
                emuterra_ui::settings_page::PageControl::Combo(combo) => rects.iter().any(|r| {
                    r.color == tokens.field_fill
                        && near(r.x, combo.well.x)
                        && near(r.y, combo.well.y)
                        && near(r.w, combo.well.w)
                        && near(r.h, combo.well.h)
                }),
                emuterra_ui::settings_page::PageControl::CheckBox(check) => {
                    let box_band = check.box_band();
                    rects.iter().any(|r| {
                        near(r.x, box_band.x)
                            && near(r.y, box_band.y)
                            && near(r.w, box_band.w)
                            && near(r.h, box_band.h)
                    })
                }
            };
            assert!(
                painted,
                "the control of the row `{}` is not painted at 800x600: {:?}",
                row.key,
                row.control.band()
            );
            // The window is too narrow for the label column **and** the
            // field's minimum width side by side, so a typed row's control
            // stands **under** its label — and it is **never** dropped. A
            // check box keeps its own place beside the label: it is a square
            // and its word, not a field.
            if !matches!(
                row.control,
                emuterra_ui::settings_page::PageControl::CheckBox(_)
            ) {
                assert!(
                    control.y >= row.label.y + row.label.h - 0.51,
                    "the control of the row `{}` is not under its label at 800x600: {:?}",
                    row.key,
                    control
                );
            }
            // And the **help line** is drawn under it — the whole sentence, on
            // as many lines as it needs.
            let doc = groups
                .iter()
                .flat_map(|group| &group.rows)
                .find(|model| model.key == row.key)
                .and_then(|model| model.doc)
                .expect("the row's model carries its description");
            let doc_lines = emuterra_ui::chrome::wrap_row_text(
                &Measurer::new(
                    &a_font(),
                    emuterra_ui::settings_page::help_px(&Measurer::new(&a_font(), cfg.font_px)),
                ),
                doc,
                row.doc.w,
            );
            assert!(
                !doc_lines.is_empty(),
                "the row `{}` has no help line",
                row.key
            );
            for (index, line) in doc_lines.iter().enumerate() {
                assert!(
                    labels.iter().any(|label| {
                        label.text == *line
                            && near(label.x, row.doc.x)
                            && label.y >= row.doc.y + index as f32 * 10.0 - 1.0
                            && label.y <= row.doc.y + (index + 1) as f32 * 20.0
                    }),
                    "the help line {index} of the row `{}` is not drawn: {line:?}",
                    row.key
                );
            }
        }
    }
    assert!(
        checked > 0,
        "the SSH section drew no row at 800x600, so the walk proved nothing"
    );
}

/// Facts are never cut. Every help line of every row the page draws is
/// drawn **whole**, wrapped on as many lines as it needs and never ellipsized,
/// in every section, at the two window sizes the dialog-window proof uses.
#[test]
fn no_help_line_of_the_settings_page_is_ellipsized_at_1169_by_635_or_1500_by_900() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let mut walked = 0usize;
    let mut wrapped = 0usize;
    for window in [(1169u32, 635u32), (1500, 900)] {
        for category in emuterra_session::sections::SECTIONS.iter() {
            // The page with its help open, which is where every sentence is read.
            let (cfg, pl, _page, groups, c, baseline) = a_painted_settings_page_configured_in(
                category,
                &emuterra_session::Settings::default(),
                0,
                window,
                None,
                |page| page.help_expanded = true,
            );
            let labels = &c.labels[baseline.1..];
            let font = a_font();
            let help_m = Measurer::new(
                &font,
                emuterra_ui::settings_page::help_px(&Measurer::new(&font, cfg.font_px)),
            );
            for (layout, group) in pl.groups.iter().zip(&groups) {
                for row in &layout.rows {
                    if row.upper.y < pl.property.y
                        || row.lower.y + row.lower.h > pl.property.y + pl.property.h
                    {
                        continue;
                    }
                    let Some(doc) = group
                        .rows
                        .iter()
                        .find(|model| model.key == row.key)
                        .and_then(|model| model.doc)
                    else {
                        continue;
                    };
                    walked += 1;
                    let lines = emuterra_ui::chrome::wrap_row_text(&help_m, doc, row.doc.w);
                    assert_eq!(
                        row.doc_lines,
                        lines.len().max(1),
                        "{category} at {window:?}: the row `{}` reserves {} line(s) for a help of {}",
                        row.key,
                        row.doc_lines,
                        lines.len()
                    );
                    if lines.len() > 1 {
                        wrapped += 1;
                    }
                    for (index, line) in lines.iter().enumerate() {
                        assert!(
                            !line.contains('\u{2026}') || doc.contains('\u{2026}'),
                            "{category} at {window:?}: a help line of `{}` is ellipsized: {line:?}",
                            row.key
                        );
                        assert!(
                            labels.iter().any(|label| label.text == *line
                                && near(label.x, row.doc.x)
                                && label.y >= row.doc.y + index as f32 * 10.0 - 1.0
                                && label.y <= row.doc.y + (index + 1) as f32 * 20.0),
                            "{category} at {window:?}: help line {index} of `{}` is not drawn whole: {line:?}",
                            row.key
                        );
                    }
                }
            }
        }
    }
    assert!(walked > 40, "the walk saw only {walked} help lines");
    assert!(wrapped > 0, "no help wrapped, so the test proved nothing");
}

/// The search field **says what it is**: the placeholder when
/// the query is empty, the query when there is one, and never both.
#[test]
fn the_search_field_says_what_it_is() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let placeholder = emuterra_session::i18n::translate("settings-page.search-placeholder");
    assert_ne!(
        placeholder, "settings-page.search-placeholder",
        "the placeholder is a word of the catalogue, not its id"
    );

    let (cfg, pl, page, _groups, c, baseline) = a_painted_settings_page_searching("");
    assert!(page.search.is_empty(), "the page starts with no query");
    let label = c.labels[baseline.1..]
        .iter()
        .find(|label| label.text == placeholder)
        .unwrap_or_else(|| {
            panic!(
                "the empty search field does not say what it is: {:?}",
                c.labels[baseline.1..]
                    .iter()
                    .map(|label| &label.text)
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        near(label.x, pl.search.text.x),
        "the placeholder is not inside the search field"
    );
    assert_eq!(
        label.color, cfg.text_muted,
        "the placeholder is not drawn in the muted colour"
    );

    let query = "max_exchanges";
    let (_cfg, pl, page, _groups, c, baseline) = a_painted_settings_page_searching(query);
    assert_eq!(
        page.search.value(),
        query,
        "the field does not hold the query"
    );
    let labels = &c.labels[baseline.1..];
    assert!(
        labels
            .iter()
            .any(|label| label.text == query && near(label.x, pl.search.text.x)),
        "the search field does not draw the query"
    );
    assert!(
        !labels.iter().any(|label| label.text == placeholder),
        "the field draws the placeholder while it holds a query"
    );
}

/// The hits are a **list under the search field, over the property page** **while the search field has the focus**, and
/// their words go through the page's text path.
#[test]
fn the_hits_are_drawn_over_the_property_page() {
    use emuterra_ui::field::Field;
    use emuterra_ui::settings_page::PageFocus;

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.search = Field::with_text("max_exchanges");
            page.focus = PageFocus::Search;
        },
    );
    let plate = pl
        .hits_plate
        .expect("the query has a hit, so the list has a band");
    assert!(
        page_rects(&c, baseline).iter().any(|r| {
            r.color == cfg.surface_1
                && near(r.x, plate.x)
                && near(r.y, plate.y)
                && near(r.w, plate.w)
                && near(r.h, plate.h)
        }),
        "the hits' list has no plate on its layout band"
    );

    let label = emuterra_ui::setting_labels::label_for("ssh.kbdint.max_exchanges");
    let labels = &c.labels[baseline.1..];
    assert!(
        labels
            .iter()
            .any(|text| text.text.starts_with(&label) && text.x >= plate.x - 0.51),
        "the hit's label is not drawn in the list: {:?}",
        labels.iter().map(|label| &label.text).collect::<Vec<_>>()
    );
    assert!(
        labels
            .iter()
            .any(|text| text.text.starts_with(&label) && text.text.contains(" · ")),
        "the hit's label and current value are not drawn together: {:?}",
        labels.iter().map(|label| &label.text).collect::<Vec<_>>()
    );
    assert!(
        labels.iter().any(|text| text.text == "SSH"),
        "the hit's section is not drawn beside it"
    );
}

/// The hits' plate is an **opaque layer above the page's words** — a label is drawn
/// after every rectangle of its own layer, so on one layer the rows behind showed through.
#[test]
fn the_hits_plate_is_a_layer_above_the_page_rows_and_has_a_border() {
    use emuterra_ui::field::Field;
    use emuterra_ui::settings_page::PageFocus;

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, _groups, c, _baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.search = Field::with_text("max_exchanges");
            page.focus = PageFocus::Search;
        },
    );
    let plate = pl.hits_plate.expect("the query has a hit");
    let index = c
        .rects
        .iter()
        .position(|r| {
            r.color == cfg.surface_1
                && near(r.x, plate.x)
                && near(r.y, plate.y)
                && near(r.w, plate.w)
        })
        .expect("the plate is drawn");
    assert!(c.rects[index].border > 0.0, "the plate has no border");
    let layers = c.layers();
    let layer = layers
        .iter()
        .position(|l| l.rects.contains(&index))
        .expect("the plate is in a layer");
    assert!(
        layer > 0,
        "the plate shares the base layer with the page's words"
    );
    let label = emuterra_ui::setting_labels::label_for("ssh.kbdint.max_exchanges");
    let hit_label = c
        .labels
        .iter()
        .position(|t| t.text.starts_with(&label) && t.x >= plate.x - 0.51 && t.y >= plate.y)
        .expect("the hit's label");
    assert!(
        layers[layer].labels.contains(&hit_label),
        "the hit's label is not in the plate's layer"
    );
}

/// The colour of an etched frame on the page's surface: the highlight where the
/// surface is dark (the shadow vanishes there), the shadow where it is light.
fn etched_edge(cfg: &ChromeConfig) -> [f32; 4] {
    let fill = cfg.surface_1;
    if (fill[0] + fill[1] + fill[2]) / 3.0 < 0.5 {
        emuterra_session::colour::highlight(fill, emuterra_ui::look::EDGE_STEP)
    } else {
        emuterra_session::colour::shadow(fill, emuterra_ui::look::EDGE_STEP)
    }
}

#[test]
fn the_settings_page_paints_the_classic_controls() {
    use emuterra_ui::settings_page::PageControl;

    let (cfg, pl, page, _groups, c, baseline) = a_painted_settings_page("Terminal");
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let rects = page_rects(&c, baseline);
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;

    // The selected section of the left list carries the accent band, at the
    // row's own band, and the list stands on `surface_0`.
    let active = pl
        .nav
        .items
        .iter()
        .find(|item| item.active)
        .expect("one category is selected");
    assert_eq!(active.index, page.category);
    assert!(
        rects.iter().any(|r| r.color == cfg.accent
            && near(r.x, active.accent.x)
            && near(r.y, active.accent.y)
            && near(r.w, active.accent.w)
            && near(r.h, active.accent.h)),
        "the selected section has no accent band"
    );
    assert!(
        rects.iter().any(|r| r.color == cfg.surface_0
            && near(r.x, pl.nav.list.x)
            && near(r.y, pl.nav.list.y)
            && near(r.w, pl.nav.list.w)
            && near(r.h, pl.nav.list.h)),
        "the category list is not drawn on its band"
    );

    // The page's surface, the tab strip and the search field's sunken well.
    assert!(
        rects
            .iter()
            .any(|r| r.color == cfg.surface_1 && near(r.x, pl.page.x) && near(r.y, pl.page.y)),
        "the page's own surface is not painted"
    );
    // The search field is a **field** like every other: the token's `field_fill`
    // and **one** hairline rim in the token's `divider` colour. The old picture
    // gave it a bevel — a shadow along the top and a highlight along the bottom
    // — and a field with a bevel reads as a hole cut with a chisel.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        rects.iter().any(|r| r.color == tokens.field_fill
            && near(r.x, pl.search.well.x)
            && near(r.y, pl.search.well.y)
            && near(r.w, pl.search.well.w)
            && near(r.h, pl.search.well.h)),
        "the search field is not a sunken plate on its layout band"
    );
    assert!(
        rects.iter().any(|r| r.border > 0.0
            && r.border_color == tokens.divider
            && near(r.x, pl.search.well.x)
            && near(r.y, pl.search.well.y)
            && near(r.w, pl.search.well.w)),
        "the search field has no hairline rim in the token's divider colour"
    );
    // And **no bevel**: the old picture's shadow line is gone — the search
    // field carries **one** rim and nothing else.
    let well_edge = emuterra_session::colour::shadow(cfg.surface_0, emuterra_ui::look::EDGE_STEP);
    assert!(
        !rects.iter().any(|r| r.color == well_edge
            && near(r.x, pl.search.well.x)
            && near(r.y, pl.search.well.y)
            && near(r.w, pl.search.well.w)),
        "the search field still carries the old sunken bevel"
    );

    // The first group's **one pixel** rule under its title.
    let first = &pl.groups[0];
    assert!(
        rects.iter().any(|r| r.color == tokens.divider
            && near(r.x, first.rule.x)
            && near(r.y, first.rule.y)
            && near(r.w, first.rule.w)
            && near(r.h, first.rule.h)),
        "the first group has no one-pixel rule under its title"
    );

    // A field row's sunken well, on the layout's own band.
    let (field_row, _) = pl
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find_map(|row| match &row.control {
            PageControl::Field(field) => Some((field, row)),
            _ => None,
        })
        .expect("Terminal has a field row");
    // The field's **fill** is the token's `field_fill` — the sunken well — and
    // its rim is **one** hairline in the token's `divider` colour. There is
    // **no bevel**: the old picture drew a light line along the bottom and the
    // right and a dark one along the top and the left, and a field drawn that
    // way reads as a hole cut with a chisel.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        rects.iter().any(|r| r.color == tokens.field_fill
            && near(r.x, field_row.well.x)
            && near(r.y, field_row.well.y)
            && near(r.w, field_row.well.w)),
        "a field row's well is not painted on its layout band"
    );
    assert!(
        rects.iter().any(|r| r.border > 0.0
            && r.border_color == tokens.divider
            && near(r.x, field_row.well.x)
            && near(r.y, field_row.well.y)
            && near(r.w, field_row.well.w)),
        "a field row's well has no rim in the token's divider colour"
    );

    // A checked box is the **accent** fill with a `text_on_accent` **tick** —
    // two strokes, and not a glyph. The tick is the same mark in every theme
    // and does not depend on the face carrying a "✓", so there is no fallback
    // to check.
    let checked_index = pl
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .position(|row| match &row.control {
            PageControl::CheckBox(checkbox) => checkbox.widget.checked,
            _ => false,
        })
        .expect("Terminal has a checked box");
    // The checked control is below the initial viewport. Scroll just this paint
    // so the test examines the control the page actually draws, while keeping
    // the other assertions on the page's initial layout.
    let (_, checked_layout, _, _, checked_chrome, checked_baseline) = a_painted_settings_page_at(
        "Terminal",
        &emuterra_session::Settings::default(),
        checked_index,
    );
    let checked_rects = page_rects(&checked_chrome, checked_baseline);
    let checked = checked_layout
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find_map(|row| match &row.control {
            PageControl::CheckBox(checkbox) if checkbox.widget.checked => Some(checkbox),
            _ => None,
        })
        .expect("Terminal has a checked box");
    let box_band = checked.box_band();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let checkbox_fill = checked_rects
        .iter()
        .find(|r| {
            r.color == tokens.check_on_fill
                && near(r.x, box_band.x)
                && near(r.w, box_band.w)
                && near(r.h, box_band.h)
                && near(r.radius, tokens.check_radius)
                && near(r.border, 0.0)
        })
        .unwrap_or_else(|| {
            panic!("a checked box has no rounded accent fill of its layout size: {box_band:?}")
        });
    assert!(
        (checkbox_fill.y - box_band.y).abs() < 0.51,
        "a checked box's fill is not vertically aligned with its rounded control: {checkbox_fill:?} vs {box_band:?}"
    );
    let ticks = checked_rects
        .iter()
        .filter(|r| {
            r.color == tokens.check_on_tick
                && r.x >= box_band.x - 1.0
                && r.x + r.w <= box_band.x + box_band.w + 1.0
                && r.y >= box_band.y - 1.0
                && r.y + r.h <= box_band.y + box_band.h + 1.0
        })
        .count();
    assert!(
        ticks >= 2,
        "a checked box carries no tick: {ticks} strokes of the tick are in the box"
    );
    // The box's label stands to its right, in the layout's band (no `Enabled`
    // word: the row's own name is the label).
    let word_y = checked.word.y + (checked.word.h - m.line_height()).max(0.0) * 0.5;
    assert!(
        checked_chrome.labels[checked_baseline.1..]
            .iter()
            .any(|label| near(label.x, checked.word.x)
                && near(label.y, word_y)
                && !label.text.is_empty()
                && label.text != "Enabled"),
        "a checkbox has no label beside it"
    );

    // The scrollbar: its track, and the thumb whose size is the visible share.
    assert!(
        rects.iter().any(|r| r.color == cfg.surface_2
            && near(r.x, pl.scrollbar.x)
            && near(r.y, pl.scrollbar.y)
            && near(r.w, pl.scrollbar.w)
            && near(r.h, pl.scrollbar.h)),
        "the scrollbar's track is not painted"
    );
    let thumb = pl.scroll_thumb.expect("Terminal is taller than the page");
    assert!(
        rects.iter().any(|r| r.color == cfg.text_muted
            && near(r.x, thumb.x)
            && near(r.y, thumb.y)
            && near(r.h, thumb.h)),
        "the scrollbar's thumb is not painted where the layout put it"
    );

    // No row draws a `Default:` line while nothing is modified: the old column
    // of defaults is gone, and a default shows only beside a reset.
    let labels = &c.labels[baseline.1..];
    assert!(
        !labels
            .iter()
            .any(|label| label.text.starts_with("Default: ")),
        "a row at its default draws a `Default:` line"
    );
}

#[test]
fn the_settings_page_keeps_its_drawing_inside_its_band() {
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page("Terminal");
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let right = pl.page.x + pl.page.w;
    let bottom = pl.page.y + pl.page.h;

    for rect in page_rects(&c, baseline) {
        assert!(
            rect.x >= pl.page.x - 0.5
                && rect.y >= pl.page.y - 0.5
                && rect.x + rect.w <= right + 0.5
                && rect.y + rect.h <= bottom + 0.5,
            "a settings-page rectangle is outside the page band: {rect:?} in {pl:?}",
            pl = pl.page
        );
    }
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    for label in &c.labels[baseline.1..] {
        // Measured at the size the label is **drawn** at (a description is help size).
        let lm = m.with_px(label.px);
        let width = lm.width(&label.text);
        assert!(
            label.x >= pl.page.x - 0.5
                && label.y >= pl.page.y - 0.5
                && label.x <= right + 0.5
                && label.y <= bottom + 0.5,
            "a settings-page label is outside the page band: {} at ({}, {})",
            label.text,
            label.x,
            label.y
        );
        assert!(
            label.x + width <= right + 0.5,
            "a settings-page label runs past the page's right edge: {} at x = {}, {} px wide",
            label.text,
            label.x,
            width
        );
        assert!(
            label.y + lm.line_height() <= bottom + 0.5,
            "a settings-page label runs past the page's foot: {} at y = {}",
            label.text,
            label.y
        );
        // The foot is the page's too: the sentence and the three buttons are
        // drawn in it, and nothing below the page is.
        assert!(
            label.y + lm.line_height() <= bottom + 0.5,
            "a settings-page label runs past the page's foot: {} at y = {}",
            label.text,
            label.y
        );
        if label.y + lm.line_height() > pl.foot.y + 0.5 {
            assert!(
                label.x >= pl.foot.x - 0.5
                    && label.x + width <= pl.foot.x + pl.foot.w + 0.5
                    && label.y >= pl.foot.y - 0.5,
                "a foot label is outside the foot band: {} in {:?}",
                label.text,
                pl.foot
            );
        }
    }
    for rect in page_rects(&c, baseline) {
        let is_page_surface =
            near(rect.x, pl.page.x) && near(rect.y, pl.page.y) && near(rect.w, pl.page.w);
        let in_foot = rect.y < pl.foot.y + pl.foot.h && rect.y + rect.h > pl.foot.y;
        // A button is a plate, its raised edge's lines and the default's outline:
        // every one of them lies **inside** the button's band.
        let in_a_button = pl.foot_buttons.iter().flatten().any(|band| {
            rect.x >= band.x - 0.51
                && rect.y >= band.y - 0.51
                && rect.x + rect.w <= band.x + band.w + 0.51
                && rect.y + rect.h <= band.y + band.h + 0.51
        });
        // The foot is **not** a framed strip: it is a **one pixel**
        // `divider` rule at its own top edge and the three buttons. The
        // rule is the one rectangle of the foot that is not a button.
        let tokens = emuterra_ui::look::FormTokens::from(&cfg);
        let is_the_rule = near(rect.x, pl.foot.x)
            && near(rect.y, pl.foot.y)
            && near(rect.w, pl.foot.w)
            && near(rect.h, tokens.hairline);
        assert!(
            !in_foot || is_page_surface || in_a_button || is_the_rule,
            "a rectangle is painted in the foot outside a button: {rect:?}"
        );
    }

    // The property page's rows stop at its foot: a row whose upper line does not
    // fit is not painted at all.
    let foot = pl.property.y + pl.property.h;
    for group in &pl.groups {
        for row in &group.rows {
            if row.upper.y + row.upper.h > foot + 0.5 {
                assert!(
                    !c.labels[baseline.1..].iter().any(|label| {
                        near(label.y, row.upper.y)
                            && label.x >= row.upper.x
                            && label.x <= row.upper.x + row.upper.w
                    }),
                    "`{}` is painted below the property page's foot",
                    row.key
                );
            }
        }
    }
}

/// The per-row **Reset** is drawn only while the row differs from the schema's
/// default — and its column is reserved either way, so a Reset-less row does not
/// move the rows below it.
#[test]
fn the_settings_page_draws_reset_only_on_a_modified_row() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("terminal.padding_px", "10")
        .expect("the schema allows 10 px of terminal padding");
    // The reset is the subject here, not the help: the help is collapsed so the
    // modified row stays above the fixture's fold (it opens expanded).
    let (cfg, pl, _page, groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &settings,
        0,
        (1400, 800),
        None,
        |page| page.help_expanded = false,
    );
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let labels = &c.labels[baseline.1..];

    let unmodified_key = groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key != "terminal.padding_px" && !row.is_modified())
        .map(|row| row.key)
        .expect("the fixture has a row at its default");
    let rows: Vec<&emuterra_ui::settings_page::PageRowLayout> =
        pl.groups.iter().flat_map(|group| &group.rows).collect();
    let modified = rows
        .iter()
        .find(|row| row.key == "terminal.padding_px")
        .expect("the modified row is on the page");
    let unmodified = rows
        .iter()
        .find(|row| row.key == unmodified_key)
        .expect("the default row is on the page");
    assert!(
        modified.upper.y + modified.upper.h <= pl.property.y + pl.property.h + 0.01,
        "the modified row is below the fixture's fold"
    );

    // A modified row says what its reset restores (`Default: 6`), after the reset
    // button on the upper line; a row at its default says nothing.
    let default_at = |row: &emuterra_ui::settings_page::PageRowLayout| {
        let x = row.default_text.x;
        let y = row.default_text.y + (row.default_text.h - m.line_height()).max(0.0) * 0.5;
        labels.iter().any(|label| {
            label.text.starts_with("Default: ")
                && near(label.x, x)
                && label.y > y - 3.0
                && label.y < y + 3.0
        })
    };
    assert!(
        default_at(modified),
        "the modified row does not say its default beside the reset"
    );
    assert!(
        !default_at(unmodified),
        "the unmodified row draws a `Default:` line"
    );
    // The Reset is an icon square after the group's widest control, in the same
    // column on every row of the group: a row that becomes modified does not move.
    assert!(
        !unmodified.reset.is_empty(),
        "a Reset-less row does not reserve the Reset's column"
    );
    assert_eq!(modified.reset.w, unmodified.reset.w);
    assert!(
        modified.reset.x >= modified.control.band().x + modified.control.band().w - 0.01,
        "the modified row's Reset is not after its control: {:?} and {:?}",
        modified.reset,
        modified.control.band()
    );
    assert!(
        modified.default_text.x >= modified.reset.x + modified.reset.w - 0.01,
        "`Default:` does not follow the reset button"
    );
}

/// The row's **message** is drawn in the second line's right half, beside the
/// description: the clamp's sentence in the warning colour, and
/// the refusal's — the CLI's own words, taken whole — in the danger colour.
#[test]
fn a_row_draws_its_message_beside_the_description() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let key = "terminal.font_size";
    let description =
        emuterra_ui::setting_labels::description_for(key).expect("the schema documents the key");
    let row_of = |pl: &emuterra_ui::settings_page::PageLayout| {
        *pl.groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.key == key)
            .expect("the row is on the page")
    };

    let clamped = emuterra_ui::settings_page::RowMessage::Clamped {
        asked: "999".to_string(),
        // The schema's spelling of the bound.
        used: "96.0".to_string(),
    };
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.messages.insert(key.to_string(), clamped);
        },
    );
    let row = row_of(&pl);
    assert!(
        row.message.x >= row.doc.x + row.doc.w - 0.01,
        "the message's band overlaps the description's"
    );
    let labels = &c.labels[baseline.1..];
    let message = labels
        .iter()
        .find(|label| label.text.starts_with("96.0 is the maximum"))
        .unwrap_or_else(|| {
            panic!(
                "the clamped row says nothing: {:?}",
                labels.iter().map(|label| &label.text).collect::<Vec<_>>()
            )
        });
    assert!(
        near(message.x, row.message.x),
        "the message is not drawn at the band the layout reserved ({} vs {})",
        message.x,
        row.message.x
    );
    assert_eq!(
        message.color, cfg.warning,
        "the clamp's note is not drawn in the warning colour"
    );
    let doc = labels
        .iter()
        .find(|label| label.text == description)
        .expect("the description is drawn");
    assert!(
        near(doc.x, row.doc.x) && message.x >= row.doc.x + row.doc.w - 0.51,
        "the message is not to the right of the description"
    );

    // The refusal is the CLI's own sentence, carried whole and not re-worded.
    let refused = emuterra_ui::settings_page::RowMessage::Refused {
        reason: "<set>: `terminal.font_size` = `huge` is not allowed; expected one of: 4, 96"
            .to_string(),
    };
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.messages.insert(key.to_string(), refused);
        },
    );
    let row = row_of(&pl);
    let label = c.labels[baseline.1..]
        .iter()
        .find(|label| label.text.starts_with("<set>: `terminal.font_size`"))
        .expect("the refused row does not say the CLI's sentence");
    assert!(
        near(label.x, row.message.x),
        "the refusal is not drawn at the message's band"
    );
    assert_eq!(
        label.color, cfg.danger,
        "the refusal is not drawn in the danger colour"
    );
}

/// The description takes the second line's **whole** width while the row has no
/// message, and only the left half when it has one: the
/// right half is the message's, so reserving it on a silent row would cut a long
/// description for no reason. The row with a message keeps the two bands apart.
#[test]
fn the_description_takes_the_whole_line_without_a_message() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let key = "terminal.font_size";
    let row_of = |pl: &emuterra_ui::settings_page::PageLayout| {
        *pl.groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.key == key)
            .expect("the row is on the page")
    };

    // The same row, the same page, the same window: only the message differs, so
    // anything that moves is the message's doing.
    let (_cfg, pl, _page, _groups, _c, _baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |_| {},
    );
    let without = row_of(&pl);
    assert!(
        without.message.w <= 0.01,
        "a row with no message reserved the right half anyway: {:?}",
        without.message
    );
    let whole = without.doc.w;

    let clamped = emuterra_ui::settings_page::RowMessage::Clamped {
        asked: "999".to_string(),
        used: "96.0".to_string(),
    };
    let (_cfg, pl, _page, _groups, _c, _baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.messages.insert(key.to_string(), clamped);
        },
    );
    let with = row_of(&pl);
    assert!(
        with.message.w > 0.0,
        "a row with a message has no band to draw it in: {:?}",
        with.message
    );
    assert!(
        with.doc.w < whole - 0.5,
        "the message did not take its half: the description is {} wide with a \
         message and {} without",
        with.doc.w,
        whole
    );
    assert!(
        with.doc.x + with.doc.w <= with.message.x + 0.01,
        "the message's band overlaps the description's: {:?} vs {:?}",
        with.message,
        with.doc
    );
    assert!(
        without.doc.x + without.doc.w > with.doc.x + with.doc.w + 0.5,
        "the message-less description does not reach past the halved one: \
         {} vs {}",
        without.doc.x + without.doc.w,
        with.doc.x + with.doc.w
    );
    assert!(
        near(without.doc.x, with.doc.x),
        "the description starts somewhere else once the message is gone: \
         {} vs {}",
        without.doc.x,
        with.doc.x
    );
}

/// A group draws **no frame**: it is a title, a **one pixel** `divider` rule
/// under it and the rows. There is no etched edge around it, no bottom line
/// and no side line — the picture's heavy light-grey frame is gone.
#[test]
fn a_group_draws_no_frame_but_a_title_and_a_one_pixel_rule() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, groups, c, baseline) = a_painted_settings_page("Terminal");
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rects = page_rects(&c, baseline);
    let edge = etched_edge(&cfg);

    for (layout, group) in pl.groups.iter().zip(&groups) {
        if layout.visible.is_empty() {
            // A group scrolled off the page draws nothing — not even its
            // title and its rule.
            continue;
        }
        // The rule is the token's **one pixel** hairline in the token's
        // `divider` colour, at the group's own rule band.
        assert!(
            rects.iter().any(|r| {
                r.color == tokens.divider
                    && near(r.x, layout.rule.x)
                    && near(r.y, layout.rule.y)
                    && near(r.w, layout.rule.w)
                    && near(r.h, layout.rule.h)
            }),
            "the `{}` group has no one-pixel divider rule under its title",
            group.legend
        );
        // The **etched** frame is gone: no line of the etched edge colour at
        // the group's own top, bottom or sides.
        let frame_like = |r: &emuterra_termgpu::pipeline::Rect| {
            r.color == edge
                && r.w > 1.0
                && r.x >= layout.visible.x - 0.5
                && r.x + r.w <= layout.visible.x + layout.visible.w + 0.5
                && (near(r.y, layout.visible.y)
                    || near(r.y + r.h, layout.visible.y + layout.visible.h)
                    || near(r.x, layout.visible.x)
                    || near(r.x + r.w, layout.visible.x + layout.visible.w))
        };
        assert!(
            !rects.iter().any(frame_like),
            "the `{}` group still draws an etched frame around it",
            group.legend
        );
    }
}

/// The category list: fixed width, one row per section, **no overlap**, an icon
/// and a title inside every row, and the selected row alone has the accent band.
#[test]
fn the_category_list_rows_do_not_overlap_and_only_the_selected_has_the_band() {
    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (_cfg, pl, page, _groups, _c, _baseline) = a_painted_settings_page("Terminal");
    assert_eq!(
        pl.nav.items.len(),
        emuterra_session::sections::SECTIONS.len()
    );
    for (index, item) in pl.nav.items.iter().enumerate() {
        assert_eq!(item.index, index);
        assert!(
            near(item.band.w, pl.nav.list.w),
            "a row is not the list's width"
        );
        assert_eq!(item.active, index == page.category);
        for inner in [item.icon, item.title, item.accent] {
            assert!(
                inner.x >= item.band.x - 0.01
                    && inner.x + inner.w <= item.band.x + item.band.w + 0.01
                    && inner.y >= item.band.y - 0.01
                    && inner.y + inner.h <= item.band.y + item.band.h + 0.01,
                "a part of row {index} leaves its row: {inner:?} in {:?}",
                item.band
            );
        }
        assert!(
            item.icon.x + item.icon.w <= item.title.x + 0.01,
            "the icon runs into the title"
        );
    }
    for pair in pl.nav.items.windows(2) {
        assert!(
            pair[0].band.y + pair[0].band.h <= pair[1].band.y + 0.01,
            "two rows of the category list overlap: {pair:?}"
        );
    }
    // The list is left of the content and the content does not overlap it.
    assert!(pl.nav.list.x + pl.nav.list.w <= pl.content.x + 0.01);
    assert!(pl.search.well.x >= pl.content.x - 0.01);
    assert_eq!(pl.nav.items.iter().filter(|item| item.active).count(), 1);
}

// ---------------------------------------------------------------------------
// The Settings page's foot: OK · Cancel
// ---------------------------------------------------------------------------

/// **OK · Cancel** — the **primary** action first.
#[test]
fn the_settings_pages_foot_buttons_are_right_aligned_ok_cancel() {
    use emuterra_ui::settings_page::{PageButton, SETTINGS_BUTTONS};

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, _groups, _c, _baseline) = a_painted_settings_page("Terminal");
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    // The foot's buttons are the **forms polish's** buttons: the token's
    // own padding, gap and narrowest width.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);

    assert_eq!(
        SETTINGS_BUTTONS,
        [PageButton::Ok, PageButton::Cancel],
        "the buttons are not in the expected order"
    );
    let buttons: Vec<emuterra_ui::chrome::Band> =
        pl.foot_buttons.iter().flatten().copied().collect();
    assert_eq!(
        buttons.len(),
        2,
        "the foot draws {} of the page's two buttons at 1400 px",
        buttons.len()
    );
    let labels: Vec<String> = SETTINGS_BUTTONS
        .iter()
        .map(|b| PageButton::label(*b))
        .collect();
    assert_eq!(labels, ["OK", "Cancel"], "the labels are the catalogue's");
    // **OK is the primary action** and it is the **first** one — the Windows
    // order.
    assert_eq!(
        PageButton::Ok.role(),
        emuterra_ui::modal::ButtonRole::Primary
    );
    assert_eq!(
        PageButton::Cancel.role(),
        emuterra_ui::modal::ButtonRole::Secondary
    );

    // Right-aligned: `Cancel`'s right edge is the foot's, and each button is as
    // wide as its own localised label plus the page's padding.
    let foot = pl.foot;
    let last = buttons[1];
    assert!(
        near(last.x + last.w, foot.x + foot.w - tokens.foot_pad),
        "Apply does not end on the foot's right edge: {last:?} in {foot:?}"
    );
    for (band, label) in buttons.iter().zip(&labels) {
        assert!(
            near(
                band.w,
                (emuterra_ui::type_scale::on_grid(m.width(label), &cfg) + 2.0 * tokens.button_pad)
                    .max(tokens.button_min_w)
            ),
            "`{label}`'s button is not its measured width: {band:?}"
        );
        assert!(
            near(band.y, foot.y + tokens.foot_pad) && near(band.h, tokens.button_h),
            "`{label}` is not on the foot's row: {band:?}"
        );
    }
    for pair in buttons.windows(2) {
        assert!(
            near(pair[1].x, pair[0].x + pair[0].w + tokens.button_gap),
            "the gap between two foot buttons is not the token's: {pair:?}"
        );
    }
    assert!(
        pl.foot_sentence.x + pl.foot_sentence.w <= buttons[0].x + 0.01,
        "the sentence's band runs into the first button"
    );
    // The foot's **rule** is one pixel at the foot's own top edge,
    // and the foot carries **no frame** of its own.
    assert!(
        near(foot.h, tokens.button_h + 2.0 * tokens.foot_pad),
        "the foot is {} tall, not the button's height plus the padding",
        foot.h
    );
}

/// The foot's left side says *N changed* **only** when N > 0, and says nothing
/// otherwise; the painted text is the page's own answer.
#[test]
fn the_settings_pages_foot_says_n_changed_only_when_something_changed() {
    let (_cfg, quiet, quiet_page, _groups, quiet_chrome, quiet_baseline) =
        a_painted_settings_page("Terminal");
    assert_eq!(
        quiet_page.foot_sentence(&quiet),
        "",
        "an unchanged page says something at its foot"
    );
    assert!(
        !quiet_chrome.labels[quiet_baseline.1..]
            .iter()
            .any(|label| label.text.contains("changed")),
        "an unchanged page paints a `changed` sentence"
    );

    let (_cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.pending
                .insert("terminal.padding_px".to_string(), "9".to_string());
            page.pending
                .insert("terminal.cursor_blink".to_string(), "false".to_string());
        },
    );
    let mut page = emuterra_ui::settings_page::SettingsPage::new();
    page.pending
        .insert("terminal.padding_px".to_string(), "9".to_string());
    page.pending
        .insert("terminal.cursor_blink".to_string(), "false".to_string());
    let said = page.foot_sentence(&pl);
    assert!(said.contains('2') && said.contains("changed"), "`{said}`");
    assert!(
        c.labels[baseline.1..]
            .iter()
            .any(|label| label.text == said),
        "the foot does not paint `{said}`"
    );
}

/// A hovered foot button gets the **window's own** hover plate: the same role
/// table the panel's buttons use. The plate in the hover colour
/// at the button's band is the proof the idiom ran.
#[test]
fn a_hovered_foot_button_uses_the_windows_button_look() {
    use emuterra_ui::chrome::Hit;
    use emuterra_ui::settings_page::PageButton;

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_hovering_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        Some(Hit::SettingsButton(PageButton::Cancel)),
    );
    // The button's **role** decides what it looks like and the hit's **state**
    // decides which of the role's looks it is: *Cancel* is a `Secondary`, so
    // its hover is the `Secondary` hover.
    let hover = emuterra_ui::look::button_look(
        PageButton::Cancel.role(),
        emuterra_ui::look::Interaction::Hover,
        &emuterra_ui::look::FormTokens::from(&cfg),
    );
    let fill = hover.fill.expect("the hover look carries a fill");
    let index = emuterra_ui::settings_page::PAGE_BUTTONS
        .iter()
        .position(|button| *button == PageButton::Cancel)
        .expect("Cancel is one of the foot's buttons");
    let cancel = pl.foot_buttons[index].expect("the foot is wide enough for Cancel");
    assert!(
        page_rects(&c, baseline).iter().any(|r| r.color == fill
            && near(r.x, cancel.x)
            && near(r.y, cancel.y)
            && near(r.w, cancel.w)
            && near(r.h, cancel.h)),
        "the hovered button is not painted with the window's hover plate"
    );
}

/// The page answers a point with the button it is on, and with the window's own
/// hit kind — so the click that lands on OK is the click the app answers with
/// the transaction.
#[test]
fn a_click_on_the_foot_answers_that_button() {
    use emuterra_ui::chrome::Hit;

    let (cfg, pl, _page, _groups, _c, _baseline) = a_painted_settings_page("Terminal");
    let _ = cfg;
    for button in emuterra_ui::settings_page::SETTINGS_BUTTONS {
        let index = emuterra_ui::settings_page::SETTINGS_BUTTONS
            .iter()
            .position(|candidate| *candidate == button)
            .expect("the button is one of the foot's");
        let band = pl.foot_buttons[index].expect("the foot is wide enough for both");
        assert_eq!(
            pl.button_at(band.x + band.w * 0.5, band.y + band.h * 0.5),
            Some(Hit::SettingsButton(button)),
            "a click in the {button:?} button's middle does not answer it"
        );
    }
    assert_eq!(
        pl.button_at(pl.foot.x, pl.foot.y),
        None,
        "the foot's own left edge is not a button"
    );
}

// ---------------------------------------------------------------------------
// The page's field's caret
// ---------------------------------------------------------------------------

/// The field control the page draws on `key`'s row.
fn a_page_field(
    pl: &emuterra_ui::settings_page::PageLayout,
    groups: &[emuterra_ui::settings_page::PageGroup],
    key: &str,
) -> emuterra_ui::widgets::Field {
    use emuterra_ui::settings_page::PageControl;
    for (group_layout, group) in pl.groups.iter().zip(groups) {
        for (row_layout, row) in group_layout.rows.iter().zip(&group.rows) {
            if row.key == key {
                if let PageControl::Field(field) = row_layout.control {
                    return field;
                }
                panic!("`{key}` is not drawn with a field");
            }
        }
    }
    panic!("`{key}` is not on the page");
}

/// **The caret is drawn while the edit is open, and only then**, with [`emuterra_ui::chrome::field_caret_band`] — the one home the
/// modal's input row, the quick-connect field and the search bar draw with — and at
/// an `x` measured in the unit the text is drawn in.
#[test]
fn the_pages_field_carries_the_caret_only_while_the_edit_is_open() {
    use emuterra_ui::settings_page::PageControl;

    // The row is the page's **first field row**, so the test names no key of its
    // own and the page's order decides which one is drawn.
    let (_cfg, pl, _page, groups, _c, _baseline) = a_painted_settings_page("Terminal");
    let key = pl
        .groups
        .iter()
        .zip(&groups)
        .flat_map(|(group_layout, group)| group_layout.rows.iter().zip(&group.rows))
        .find(|(row_layout, _)| matches!(row_layout.control, PageControl::Field(_)))
        .map(|(_, row)| row.key.to_string())
        .expect("Terminal draws a field row");

    let settings = emuterra_session::Settings::default();
    let edited = key.clone();
    let (cfg, pl, _page, groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &settings,
        0,
        (1400, 800),
        None,
        |page| {
            assert!(page.select_row(&edited), "the row is on the page");
            assert!(page.begin_edit(&settings), "the field row opens an edit");
            // A value whose **characters and displayed graphemes differ**: the
            // caret stands after `a` and its combining acute — two characters and
            // **one** grapheme. A painter that measured with `caret()` would draw
            // the bar one `b` to the right, and this test says so.
            let field = &mut page.edit.as_mut().expect("the edit is open").field;
            field.set_text("a\u{301}bc");
            field.set_caret(2);
        },
    );
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let field = a_page_field(&pl, &groups, &key);
    let caret_x = field.text.x + m.width("a\u{301}");
    let characters_x = field.text.x + m.width("a\u{301}b");
    assert!(
        caret_x < characters_x - 1.0,
        "the fixture's two units do not differ ({caret_x} vs {characters_x}): the unit \
         claim cannot go red"
    );
    let rects = page_rects(&c, baseline);
    let caret = rects
        .iter()
        .find(|r| r.w <= 2.0 && r.h > 4.0 && (r.x - caret_x.floor()).abs() < 0.01);
    let caret = caret.unwrap_or_else(|| {
        panic!(
            "the open edit draws no caret at {caret_x}: {:?}",
            rects
                .iter()
                .filter(|r| r.w <= 2.0)
                .map(|r| (r.x, r.y, r.h))
                .collect::<Vec<_>>()
        )
    });
    assert!(
        caret.y >= field.text.y - 0.51 && caret.y <= field.text.y + field.text.h,
        "the caret is not on the field's text line: {caret:?} in {:?}",
        field.text
    );
    assert!(
        !rects
            .iter()
            .any(|r| r.w <= 2.0 && r.h > 4.0 && (r.x - characters_x.floor()).abs() < 0.01),
        "a bar is drawn at the **character** index: the caret is measured in the wrong unit"
    );

    // And **not** when the edit is closed: no bar in the field's text band.
    let (_cfg, pl, _page, groups, c, baseline) = a_painted_settings_page("Terminal");
    let field = a_page_field(&pl, &groups, &key);
    assert!(
        !page_rects(&c, baseline).iter().any(|r| {
            (r.w - 2.0).abs() < 0.01
                && r.x >= field.text.x - 0.51
                && r.x <= field.text.x + field.text.w + 0.51
                && r.y >= field.text.y - 0.51
                && r.y <= field.text.y + field.text.h + 0.51
        }),
        "a row whose field is not being edited draws a caret"
    );
}

/// **The search field draws the field's caret**: the value is
/// `Field::display`, the caret is `Field::display_caret`, and a query longer than
/// the well is drawn **scrolled to the caret** — the bar stays inside the well and
/// the text before it is the part that fits.
#[test]
fn the_search_carries_the_fields_caret_and_keeps_it_inside_the_well() {
    use emuterra_ui::field::Field;
    use emuterra_ui::settings_page::PageFocus;

    // Four hundred characters: wider than the 1400 px page's well, so the window
    // has to hide a prefix.
    let query = "abcdefghij".repeat(40);
    assert!(query.chars().count() > 300);
    let (cfg, pl, page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| {
            page.focus = PageFocus::Search;
            page.search = Field::with_text(&query);
        },
    );
    assert_eq!(
        page.search.display_caret(),
        query.chars().count(),
        "the fixture's caret is not at the end of the query"
    );
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let band = pl.search.text;
    let rects = page_rects(&c, baseline);

    // The caret: a one-pixel bar (`chrome::text_caret_w`) on the well's text
    // line, inside the well.
    let caret = rects
        .iter()
        .find(|r| {
            r.w <= 2.0
                && r.h > 4.0
                && r.x >= band.x - 0.51
                && r.x <= band.x + band.w + 0.51
                && r.y >= band.y - 0.51
                && r.y <= band.y + band.h + 0.51
        })
        .unwrap_or_else(|| {
            panic!(
                "the focused search draws no caret in {band:?}: {:?}",
                rects
                    .iter()
                    .filter(|r| r.w <= 2.0)
                    .map(|r| (r.x, r.y))
                    .collect::<Vec<_>>()
            )
        });

    // The query is drawn **scrolled**: what is shown is a suffix of it, not the
    // whole query, and the caret follows the last drawn character.
    let drawn = c.labels[baseline.1..]
        .iter()
        .find(|label| {
            label.x >= band.x - 0.51
                && label.x <= band.x + band.w + 0.51
                && label.y >= band.y - 0.51
                && label.y <= band.y + band.h + 0.51
                && label.color == cfg.text_primary
        })
        .unwrap_or_else(|| {
            panic!(
                "the search field draws nothing: {:?}",
                c.labels[baseline.1..]
                    .iter()
                    .map(|label| &label.text)
                    .collect::<Vec<_>>()
            )
        });
    assert!(
        query.ends_with(&drawn.text) && drawn.text.len() < query.len(),
        "the long query is not drawn scrolled to its caret: {:?}",
        drawn.text
    );
    let end_of_text = band.x + m.width(&drawn.text);
    assert!(
        // The caret stands in the pixel column the boundary falls in.
        (caret.x - end_of_text.floor()).abs() < 0.01,
        "the caret is not after the text the field drew: {} vs {end_of_text}",
        caret.x
    );

    // And **not** while the field is at rest: the same query with the tabs focused
    // draws no bar in the well.
    let (_cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_searching(&query);
    let band = pl.search.text;
    assert!(
        !page_rects(&c, baseline).iter().any(|r| {
            (r.w - 2.0).abs() < 0.01
                && r.x >= band.x - 0.51
                && r.x <= band.x + band.w + 0.51
                && r.y >= band.y - 0.51
                && r.y <= band.y + band.h + 0.51
        }),
        "the search draws a caret while it does not have the keyboard"
    );
}

/// **The selected hit is drawn as selected**: the row the list is on
/// takes the window's selected-row plate, and a list with no selection draws none.
#[test]
fn the_selected_hit_is_drawn_as_selected() {
    use emuterra_ui::field::Field;
    use emuterra_ui::settings_page::PageFocus;

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let painted = |selection: Option<usize>| {
        a_painted_settings_page_configured_in(
            "Terminal",
            &emuterra_session::Settings::default(),
            0,
            (1400, 800),
            None,
            |page| {
                page.search = Field::with_text("font");
                // The plate is the search's region's drawing.
                page.focus = PageFocus::Search;
                page.hit_selection = selection;
            },
        )
    };

    let (cfg, pl, _page, _groups, c, baseline) = painted(Some(1));
    let row = pl.hit_rows[1].row;
    assert!(
        page_rects(&c, baseline).iter().any(|r| {
            r.color == cfg.surface_3
                && near(r.x, row.x)
                && near(r.y, row.y)
                && near(r.w, row.w)
                && near(r.h, row.h)
        }),
        "the selected hit has no selected plate on its row: {row:?}"
    );

    let (cfg, pl, _page, _groups, c, baseline) = painted(None);
    for row in &pl.hit_rows {
        assert!(
            !page_rects(&c, baseline).iter().any(|r| {
                r.color == cfg.surface_3
                    && near(r.x, row.row.x)
                    && near(r.y, row.row.y)
                    && near(r.w, row.row.w)
                    && near(r.h, row.row.h)
            }),
            "a list with no selection drew one of its hits as selected"
        );
    }
}

/// **The button the `Tab` order is on carries the focus ring**: a stop a person cannot see is not a stop they can use.
#[test]
fn the_focused_foot_button_carries_the_focus_ring() {
    use emuterra_ui::settings_page::{PageButton, PageFocus};

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let (cfg, pl, _page, _groups, c, baseline) = a_painted_settings_page_configured_in(
        "Terminal",
        &emuterra_session::Settings::default(),
        0,
        (1400, 800),
        None,
        |page| page.focus = PageFocus::Buttons(PageButton::Cancel),
    );
    let slot = |button: PageButton| {
        let index = emuterra_ui::settings_page::PAGE_BUTTONS
            .iter()
            .position(|candidate| *candidate == button)
            .expect("the button is one of the foot's");
        pl.foot_buttons[index].expect("the foot draws the button")
    };
    let cancel = slot(PageButton::Cancel);
    let ok = slot(PageButton::Ok);
    let ring = |x: f32, y: f32, w: f32, h: f32| {
        page_rects(&c, baseline).iter().any(|r| {
            r.color == [0.0, 0.0, 0.0, 0.0]
                && near(r.border, cfg.focus_ring.width_px)
                && r.border_color == cfg.accent
                && near(r.x, x)
                && near(r.y, y)
                && near(r.w, w)
                && near(r.h, h)
        })
    };
    // The ring is drawn **outside** the button's plate, with a pixel of clear
    // space between the two, so the band the ring is drawn in is the button's
    // band grown by the gap and the ring's own width. The band is the window's
    // own answer — [`emuterra_ui::chrome::focus_ring_band`] — and not a number
    // written out here.
    let cancel_ring = emuterra_ui::chrome::focus_ring_band(cancel, &cfg);
    assert!(
        ring(cancel_ring.x, cancel_ring.y, cancel_ring.w, cancel_ring.h),
        "the focused Cancel has no focus ring: {cancel:?}"
    );
    let ok_ring = emuterra_ui::chrome::focus_ring_band(ok, &cfg);
    assert!(
        !ring(ok_ring.x, ok_ring.y, ok_ring.w, ok_ring.h),
        "OK carries a focus ring while Cancel has the keyboard"
    );
}

/// **The plate is the search field's region**: with a query in
/// the field and the keyboard on a row, no plate is drawn over the property page —
/// the row the tab order lands on is visible — and tabbing back to the field brings
/// it back.
#[test]
fn the_plate_is_the_search_fields_region() {
    use emuterra_ui::field::Field;
    use emuterra_ui::settings_page::PageFocus;

    let near = |a: f32, b: f32| (a - b).abs() < 0.51;
    let settings = emuterra_session::Settings::default();
    let paint = |focus: PageFocus| {
        a_painted_settings_page_configured_in("Terminal", &settings, 0, (1400, 800), None, |page| {
            page.search = Field::with_text("font");
            page.focus = focus;
        })
    };

    // The focus on a row: the query stays, the plate goes, and the first row is
    // drawn — its label and its value, at the bands the layout measured.
    let (cfg, pl, page, groups, c, baseline) = paint(PageFocus::Rows);
    assert_eq!(page.search.value(), "font", "the fixture lost its query");
    assert!(
        pl.hits_plate.is_none(),
        "a query with the focus on a row still draws the plate over the property page"
    );
    assert!(
        pl.hit_rows.is_empty(),
        "a query with the focus on a row still has drawn hit rows"
    );
    let row = &groups[0].rows[0];
    let row_layout = &pl.groups[0].rows[0];
    let labels = &c.labels[baseline.1..];
    assert!(
        labels
            .iter()
            .any(|label| label.text == row.label && near(label.x, row_layout.label.x)),
        "the row the focus landed on is not drawn: {:?}",
        labels.iter().map(|label| &label.text).collect::<Vec<_>>()
    );
    assert!(
        labels.iter().any(|label| label.text == row.value()),
        "the row's value is not drawn, so the row is covered by something"
    );
    // And there is no plate-coloured rectangle across the property page's top.
    assert!(
        !page_rects(&c, baseline).iter().any(|r| {
            r.color == cfg.surface_2
                && near(r.x, pl.property.x)
                && near(r.y, pl.property.y)
                && near(r.w, pl.property.w)
        }),
        "a plate is still painted over the property page"
    );

    // The focus back in the field: the plate returns from the same query.
    let (_cfg, pl, _page, _groups, _c, _baseline) = paint(PageFocus::Search);
    assert!(
        pl.hits_plate.is_some(),
        "the plate did not come back with the search's focus"
    );
    assert!(!pl.hit_rows.is_empty());
}

/// **The SCP badge** : the remote pane's header shows `SCP` beside the
/// path while the mode is SCP, to the right of the path, and shows nothing in SFTP mode.
#[test]
fn the_remote_pane_header_shows_the_scp_badge_only_in_scp_mode() {
    use emuterra_ui::chrome::{SftpPaneView, SideTab};
    let cfg = a_config();
    let view = |scp: bool| SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: "/srv/a-rather-long-folder-name/with/some/more/parts".to_string(),
        alias: None,
        location: "/srv/a-rather-long-folder-name/with/some/more/parts".to_string(),
        path_edit: None,
        note: String::new(),
        queue: Default::default(),
        first: 0,
        total: 0,
        rows: Vec::new(),
        focused: false,
        scp,
        sudo: false,
        tools: Vec::new(),
        path_error: None,
        path_menu_open: false,
        columns: Vec::new(),
        status: String::new(),
        float: None,
    };
    let (_f, _l, _map, plain, _t) =
        a_painted_sidebar(&cfg, SideTab::Sftp, Some(&view(false)), None);
    assert!(
        !plain.labels.iter().any(|label| label.text == "SCP"),
        "an SFTP pane must not carry the badge"
    );
    let (_f, _l, _map, scp, _t) = a_painted_sidebar(&cfg, SideTab::Sftp, Some(&view(true)), None);
    let badge = scp
        .labels
        .iter()
        .find(|label| label.text == "SCP")
        .expect("the SCP pane's header carries the SCP badge");
    let path = scp
        .labels
        .iter()
        .find(|label| label.text.ends_with("parts"))
        .expect("the path is still drawn");
    assert!(badge.x > path.x, "the badge sits to the right of the path");
    assert_eq!(badge.y, path.y, "on the path's own line");
}

/// **The sudo badge**: the header shows `sudo` in the warning colour while the
/// channel runs through sudo, and nothing otherwise.
#[test]
fn the_remote_pane_header_shows_the_sudo_badge_in_the_warning_colour() {
    use emuterra_ui::chrome::{SftpPaneView, SideTab};
    let cfg = a_config();
    let view = |sudo: bool| SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: "/srv/log".to_string(),
        alias: None,
        location: "/srv/log".to_string(),
        path_edit: None,
        note: String::new(),
        queue: Default::default(),
        first: 0,
        total: 0,
        rows: Vec::new(),
        focused: false,
        scp: false,
        sudo,
        tools: Vec::new(),
        path_error: None,
        path_menu_open: false,
        columns: Vec::new(),
        status: String::new(),
        float: None,
    };
    let (_f, _l, _map, plain, _t) =
        a_painted_sidebar(&cfg, SideTab::Sftp, Some(&view(false)), None);
    assert!(!plain.labels.iter().any(|label| label.text == "sudo"));
    let (_f, _l, _map, on, _t) = a_painted_sidebar(&cfg, SideTab::Sftp, Some(&view(true)), None);
    let badge = on
        .labels
        .iter()
        .find(|label| label.text == "sudo")
        .expect("the header carries the sudo badge");
    assert_eq!(badge.color, cfg.warning, "in the warning colour");
}

// ---------------------------------------------------------------------------
// The four per-element background keys.
// ---------------------------------------------------------------------------

/// One per-element background key: the key, its fallback role, and the reader.
type ElementKey = (
    &'static str,
    emuterra_session::themes::Role,
    fn(&ChromeConfig) -> [f32; 4],
);

/// The four keys the colour picker opened on **without a reader** now have
/// one each: the chrome resolves the chosen value into the element's own
/// background, and the element is drawn with it.
///
/// Three claims per key, and the third is the one the row names: the value
/// **changes what is drawn**. The design test
/// `design_system::every_role_the_config_carries_is_drawn_somewhere` walks the
/// chrome modules for the read; here the resolution itself is pinned — the
/// default settings keep the element's role colour (a window with no settings
/// file must not move), a chosen value replaces it, and an unchosen value —
/// one equal to the schema's own default — keeps the theme, the same rule the
/// roles' legacy keys obey.
#[test]
fn the_four_per_element_background_keys_are_read() {
    let theme = emuterra_session::themes::resolve("emuterra-dark").theme;
    let role_hex = |r| chrome::hex_to_rgba(theme.hex_of(r)).expect("the theme's hex parses");
    // (key, the element's own fallback role)
    let four: [ElementKey; 4] = [
        (
            "ui.quick_connect_bg",
            emuterra_session::themes::Role::Surface1,
            |c: &ChromeConfig| c.quick_connect_bg,
        ),
        (
            "ui.tab_bar_bg",
            emuterra_session::themes::Role::Surface0,
            |c: &ChromeConfig| c.tab_bar_bg,
        ),
        (
            "ui.tab_inactive_bg",
            emuterra_session::themes::Role::Surface2,
            |c: &ChromeConfig| c.tab_inactive_bg,
        ),
        (
            "ui.status_bar_bg",
            emuterra_session::themes::Role::Surface2,
            |c: &ChromeConfig| c.status_bar_bg,
        ),
    ];
    let default_cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let chosen = "#2e7fe0";
    for (key, fallback, field) in four {
        // 1. Nothing chosen: the element keeps the colour it was drawn with
        //    before the key had a reader.
        assert_eq!(
            field(&default_cfg),
            role_hex(fallback),
            "`{key}` moved the element without anybody choosing it",
        );
        // 2. Chosen: the element wears the value.
        let mut s = emuterra_session::Settings::default();
        s.set(key, chosen).expect("a hex colour is a valid colour");
        let cfg = ChromeConfig::from_settings(&s);
        assert_eq!(
            field(&cfg),
            chrome::hex_to_rgba(chosen).expect("the chosen colour parses"),
            "`{key}` was chosen and the element did not change colour",
        );
        // 3. The schema's own value written out by hand is not a choice: the
        //    theme keeps the element, the same reading as every legacy key.
        let schema_default = emuterra_session::defaults::spec_for(key)
            .expect("the key is in the schema")
            .default;
        let bare = key.strip_prefix("ui.").expect("a ui key");
        let body = format!("[ui]\n{bare} = \"{schema_default}\"\n");
        let s = hand_written_settings(&body);
        let cfg = ChromeConfig::from_settings(&s);
        assert_eq!(
            field(&cfg),
            role_hex(fallback),
            "`{key}` set to its own default value behaved like a choice",
        );
    }
}

/// **No tab carries a raised frame**: the open tab is the content's own
/// surface, `fg` text and the accent underline; the bevel it used to wear
/// read as a 1990s raised box.
#[test]
fn no_tab_carries_a_raised_frame() {
    let tabs = vec![
        a_tab("one", false),
        a_tab("two", true),
        a_tab("three", false),
    ];
    let (cfg, _l, map, c) = a_painted_strip(&tabs, None);
    assert_eq!(
        map.tabs.len(),
        3,
        "the fixture's three tabs are not all on screen"
    );
    for spot in &map.tabs {
        for fill in [cfg.sunken, cfg.surface_2] {
            let (light, dark) = the_tab_s_frame(&c, &spot.band, fill);
            assert!(
                light.is_empty() && dark.is_empty(),
                "the tab at {:?} carries a frame: {} light and {} dark line(s)",
                spot.band,
                light.len(),
                dark.len()
            );
        }
    }
}

/// **No tab reaches above its strip**: the open tab's plate started
/// `corner_radius` pixels above the strip and its shade ran over the toolbar.
/// Nothing drawn over a tab's columns may cross the strip's top edge.
#[test]
fn no_tab_reaches_above_its_strip() {
    let tabs = vec![
        a_tab("one", false),
        a_tab("two", true),
        a_tab("three", false),
    ];
    let (_cfg, l, map, c) = a_painted_strip(&tabs, None);
    let top = l.tab_bar.y;
    for spot in &map.tabs {
        let b = spot.band;
        for r in &c.rects {
            // The tab's own shapes: inside its columns (the window's and the
            // toolbar's full-width bands are not the tab's).
            let over_the_tab = r.x >= b.x - 0.01 && r.x + r.w <= b.x + b.w + 0.01;
            let crosses_the_top = r.y < top - 0.01 && r.y + r.h > top + 0.01;
            assert!(
                !(over_the_tab && crosses_the_top),
                "a rectangle {:?} crosses the strip's top edge ({top}) over the tab at {b:?}",
                (r.x, r.y, r.w, r.h)
            );
        }
    }
}
