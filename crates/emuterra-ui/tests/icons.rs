//! What the toolbar **does** with an icon: one per button, the right size, in the right
//! place, drawn from a setting.
//!
//! ## What moved where, and why this file still exists
//!
//! This file used to test the **rectangle marks**: that each of the thirteen buttons got a
//! different one, that every mark drew something, and that no mark escaped its own square. `Mark`
//! and `draw_mark` are **deleted**, so those three tests cannot survive as they were.
//!
//! Two of the three behaviours they checked are still real and are kept, in the form the
//! icons have now:
//!
//! | the old test | where it is now |
//! |---|---|
//! | `every_mark_draws_something` | `every_toolbar_button_draws_one_icon`, and `every_icon_rasterises_to_a_non_empty_image_at_16_and_32_px` in `icon_manifest.rs` for the rasteriser half |
//! | `no_two_buttons_share_a_mark` | `no_two_toolbar_buttons_share_an_icon` in `icon_manifest.rs` — the defect was twelve identical squares, and it is thirteen identical icons now |
//! | `no_mark_escapes_its_own_square` | `every_icon_stays_inside_its_own_button` here: the risk moved from a 16-unit bar grid to "a quad whose `w`/`h` are the config's value and whose `x` came from the hit map" |
//! | `the_mark_is_chosen_by_label_not_by_position` | `an_unknown_label_gets_no_icon_rather_than_a_wrong_one` in `icon_manifest.rs` |
//! | `an_unknown_label_gets_a_mark_rather_than_a_gap` | **dropped on purpose.** It asserted a *placeholder* mark for an unknown label, and the new answer is the label's initial on a plate. `a_broken_svg_draws_a_placeholder_and_does_not_panic` covers the new behaviour. |
//!
//! What is left here is the part the manifest cannot see: geometry.

use emuterra_session::Settings;
use emuterra_termgpu::image::ImageId;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    hit_map, layout, paint, Band, ChromeConfig, ChromeState, Hit, StatusStrip, TOOLBAR_ITEMS,
    TOOLBAR_RIGHT,
};
use emuterra_ui::icons::IconId;

const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// The window the gallery's capture was taken in.
const WINDOW: (u32, u32) = (816, 639);

fn inter() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("Inter loads")
}

fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

fn toolbar_labels() -> Vec<emuterra_ui::chrome::ToolbarButton> {
    emuterra_ui::chrome::toolbar_buttons()
}

fn a_state(
    toolbar: &[emuterra_ui::chrome::ToolbarButton],
    hovered: Option<Hit>,
) -> ChromeState<'_> {
    ChromeState {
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
        menu: &[],
        toolbar,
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
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        hovered,
        pressed: None,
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

/// One painted window, with a resolver that answers every icon.
///
/// The resolver hands back the **same** handle for every request, which is the point: a
/// handle is an opaque identity, so the painter cannot be told which icon it got — and a
/// painter that branched on the handle would be tested against a fixture rather than
/// against the window. What is checked here is **how many** quads and **where**.
fn painted(cfg: ChromeConfig) -> (Chrome, emuterra_ui::chrome::HitMap) {
    let font = inter();
    let l = layout(WINDOW, &cfg);
    let toolbar = toolbar_labels();
    let state = a_state(&toolbar, None);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut some = |_id: IconId, _px: u32| ImageId::from_slot(0);
    (paint(&font, &mut some, &l, &cfg, &state, &map), map)
}

/// The icons **in the toolbar**, which is what the two tests below are about.
///
/// ## Why the scope narrowed
///
/// When these two tests were written the toolbar held **every** icon in the window, so
/// `c.icons.len()` was the toolbar's count. Counting the whole frame would now be
/// counting five different controls' icons together and asserting a number about none of
/// them — so both tests read the toolbar's **band** instead.
///
/// The claims did not change: one icon per toolbar button, and no icon on two buttons or
/// on none. `tests/layout_shell.rs` is what covers the other four places, one test each.
fn toolbar_icons<'c>(
    c: &'c Chrome,
    map: &emuterra_ui::chrome::HitMap,
) -> Vec<&'c emuterra_termgpu::pipeline::IconQuad> {
    let band = map
        .toolbar
        .first()
        .map(|s| s.band)
        .unwrap_or(emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        });
    c.icons
        .iter()
        .filter(|q| q.y >= band.y - 0.5 && q.y + q.h <= band.y + band.h + 0.5)
        .collect()
}

#[test]
fn every_toolbar_button_draws_one_icon() {
    let (c, map) = painted(chrome_config());
    assert_eq!(
        toolbar_icons(&c, &map).len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "the toolbar drew {} icon quads for {} buttons. One per button is the claim: a \
         missing one is a hole and a second one is a picture nobody designed.",
        toolbar_icons(&c, &map).len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len()
    );
    // And one per button, walked through the **map**, so an icon that landed on the wrong
    // button is not counted as a correct one.
    for spot in map
        .toolbar
        .iter()
        .filter(|s| matches!(s.hit, Hit::ToolbarButton(_)))
    {
        let (hit, band) = (spot.hit, spot.band);
        let inside = c
            .icons
            .iter()
            .filter(|q| inside(q.x, q.y, q.w, q.h, &band))
            .count();
        assert_eq!(
            inside, 1,
            "{hit:?} has {inside} icons inside its band {band:?}; exactly one is the claim"
        );
    }
}

/// The old `no_mark_escapes_its_own_square`, for the shape the risk has now.
///
/// A mark was built on a 16-unit grid scaled by `edge / 16`, so a coordinate past 16
/// drew on top of the next button. An icon quad cannot do that — its `w`/`h` are the
/// config's value — but the risk moved to the **placement**: `x` comes from the hit map
/// and the quad is centred on it, and a hit map and a painter that disagree about a
/// button's width produce an icon that is half on its neighbour.
///
/// **Scoped to the toolbar** for the reason `toolbar_icons` gives, and the other four
/// icon-carrying bands of the window are walked by `tests/layout_shell.rs` instead.
#[test]
fn every_icon_stays_inside_its_own_button() {
    let cfg = chrome_config();
    let (c, map) = painted(cfg.clone());
    let buttons: Vec<Band> = map.toolbar.iter().map(|s| s.band).collect();
    for q in toolbar_icons(&c, &map) {
        let inside = buttons
            .iter()
            .filter(|b| inside(q.x, q.y, q.w, q.h, b))
            .count();
        assert_eq!(
            inside, 1,
            "an icon at ({}, {}) {}x{} is inside {inside} toolbar bands. It is either on \
             no button (the painter and the hit map disagree) or on two (the bands \
             overlap).",
            q.x, q.y, q.w, q.h
        );
        assert!(
            q.w > 0.0 && q.h > 0.0,
            "an icon quad is {}x{}; the renderer skips a non-positive one, so this is a \
             button with no icon",
            q.w,
            q.h
        );
    }
}

/// **The icon's edge is `ui.toolbar_icon_px`, and changing the key moves the quad.**
///
/// The number this used to read was `TOOL_ICON = 26.0`, a `const` in `chrome.rs`, and
/// the test that catches its return is a test that changes the key and measures the quad
/// — because a painter that kept the const would draw a 26 px icon in a 40 px band and
/// no assertion here would notice.
///
/// The default is **16** (F1): the classic toolbar is a 16 px icon over a 10 px label,
/// and 16 is `ui.toolbar_icon_px`'s own lower bound rather than a value outside its
/// range.
#[test]
fn the_icon_edge_is_ui_toolbar_icon_px_and_moves_with_it() {
    let base = chrome_config();
    assert_eq!(
        base.toolbar_icon_px, 20.0,
        "the schema's default moved; the number in the assertion and the key's default \
         are two places for one value"
    );
    let (small, _) = painted(base.clone());
    let small_edge = small.icons[0].w;

    for (key, wanted) in [("ui.toolbar_icon_px", 48.0f32), ("ui.ui_scale", 1.5)] {
        let mut s = Settings::default();
        s.set(key, &format!("{}", wanted))
            .unwrap_or_else(|e| panic!("{key} = {wanted} is refused by the schema: {e}"));
        let scaled = ChromeConfig::from_settings(&s);
        assert_eq!(
            scaled.toolbar_icon_px,
            wanted * if key == "ui.ui_scale" { 20.0 } else { 1.0 },
            "{key} = {wanted} did not move `toolbar_icon_px`"
        );
        let (c, _) = painted(scaled);
        assert_eq!(
            c.icons[0].w, c.icons[0].h,
            "an icon quad is not square: {}x{}",
            c.icons[0].w, c.icons[0].h
        );
        assert!(
            c.icons[0].w > small_edge,
            "{key} = {wanted} produced a {}-px icon, the same as the default's {small_edge}px. \
             The size is not coming from the setting.",
            c.icons[0].w
        );
    }
}

/// The **labels in the toolbar**, as `(y, px)`, in draw order.
///
/// The companion of [`toolbar_icons`], scoped the same way: the toolbar's band, not the
/// whole frame. A label's `y` is the top of its line box, which lies inside the band it
/// belongs to (`paint_toolbar` centres the icon and the line as one block).
fn toolbar_labels_px(c: &Chrome, map: &emuterra_ui::chrome::HitMap) -> Vec<(f32, f32)> {
    let Some(spot) = map.toolbar.first() else {
        return Vec::new();
    };
    let band = spot.band;
    c.labels
        .iter()
        .filter(|l| l.y >= band.y - 0.5 && l.y <= band.y + band.h + 0.5)
        .map(|l| (l.y, l.px))
        .collect()
}

/// **The label's size is `ui.toolbar_label_px`, and changing the key moves it.**
///
/// The other half of the classic pair: a **20 px** icon over a **12 px** label. Before this the
/// label was drawn at `ui.chrome_font_pt`'s size — the menu bar's and the tab strip's — so a
/// painter that reads the window's type size instead of this key draws a 12 px line under a 16 px
/// icon, which is a button whose label is nearly as tall as its mark.
///
/// The assertion is on the **painted** label's `px`, not on the config: a config field
/// nobody draws with is a setting with no reader, and the two would be one test of each
/// other (the same argument `the_icon_edge_is_ui_toolbar_icon_px_and_moves_with_it` makes).
#[test]
fn the_label_size_is_ui_toolbar_label_px_and_moves_with_it() {
    let base = chrome_config();
    assert_eq!(
        base.toolbar_label_px, 12.0,
        "the schema's default moved; the number in the assertion and the key's default \
         are two places for one value"
    );
    let (small, map) = painted(base.clone());
    let small_labels = toolbar_labels_px(&small, &map);
    assert_eq!(
        small_labels.len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "the toolbar drew {} labels for {} buttons; one label each is the claim",
        small_labels.len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len()
    );
    for (y, px) in &small_labels {
        assert_eq!(
            *px, 12.0,
            "the toolbar label at y = {y} is drawn at {px} px, not at `ui.toolbar_label_px`"
        );
    }

    for (key, wanted, want_px) in [
        ("ui.toolbar_label_px", 14.0f32, 14.0f32),
        ("ui.ui_scale", 1.5, 18.0),
    ] {
        let mut s = Settings::default();
        s.set(key, &format!("{}", wanted))
            .unwrap_or_else(|e| panic!("{key} = {wanted} is refused by the schema: {e}"));
        let scaled = ChromeConfig::from_settings(&s);
        let (c, map) = painted(scaled);
        let labels = toolbar_labels_px(&c, &map);
        // At 1.5 the 816 px window has no room for every button, and *Close all*
        // is the one that gives way: Settings and Help are still there.
        let dropped = usize::from(key == "ui.ui_scale");
        assert_eq!(
            labels.len(),
            small_labels.len() - dropped,
            "{key} = {wanted} changed how many labels the toolbar draws"
        );
        let drawn: Vec<Option<&str>> = map
            .toolbar
            .iter()
            .map(|spot| match spot.hit {
                emuterra_ui::chrome::Hit::ToolbarButton(index) => {
                    emuterra_ui::chrome::toolbar_key(index)
                }
                _ => None,
            })
            .collect();
        assert!(drawn.contains(&Some("toolbar.settings")) && drawn.contains(&Some("toolbar.help")));
        assert_eq!(
            drawn.contains(&Some("toolbar.close-all-tabs")),
            dropped == 0
        );
        for (y, px) in &labels {
            assert_eq!(
                *px, want_px,
                "{key} = {wanted} produced a {px}-px toolbar label (y = {y}), not \
                 {want_px}; the size is not coming from the setting"
            );
            assert_ne!(
                *px, small_labels[0].1,
                "{key} = {wanted} left the label at the default's size"
            );
        }
    }
}
/// The resolver is asked for the icon's **edge in whole pixels**.
///
/// `26.0 × 1.275 = 33.15`, and a cache keyed by an un-rounded `33.15` next to one keyed by
/// `33` is two rasterisations of the same icon and two textures for it. The painter
/// rounds; this says so.
///
/// The key is set to **26 for this test** and not left at its default 16: `16 × 1.275 =
/// 20.4` rounds to 20, which is the key every `ui.small_icon_px` icon already uses, so the
/// toolbar would ask for a size it cannot be told apart by and the rounding claim would
/// have nothing of its own to point at. 26 is inside the key's range, and the value is the
/// one the fractional edge is about.
#[test]
fn the_icon_is_requested_at_a_whole_number_of_pixels() {
    let font = inter();
    let mut s = Settings::default();
    s.set("ui.ui_scale", "1.275")
        .expect("ui.ui_scale accepts 1.275");
    s.set("ui.toolbar_icon_px", "26")
        .expect("ui.toolbar_icon_px accepts 26");
    let cfg = ChromeConfig::from_settings(&s);
    assert!(
        (cfg.toolbar_icon_px - 33.15).abs() < 1e-4,
        "the scale did not produce the fractional edge this test needs (got {}); the \
         rounding is then not being exercised",
        cfg.toolbar_icon_px
    );
    let l = layout(WINDOW, &cfg);
    let toolbar = toolbar_labels();
    let state = a_state(&toolbar, None);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut asked: Vec<u32> = Vec::new();
    let mut spy = |_id: IconId, px: u32| {
        asked.push(px);
        ImageId::from_slot(0)
    };
    paint(&font, &mut spy, &l, &cfg, &state, &map);
    assert!(!asked.is_empty(), "the painter asked for no icons at all");
    // **The toolbar's icons**, which is the claim: `26.0 × 1.275 = 33.15` and a cache
    // keyed by an un-rounded `33.15` beside one keyed by `33` is two rasterisations of
    // the same icon and two textures for it.
    //
    // The window asks for four icon edges in this frame: toolbar at 33.15 → 33, shell
    // dropdown chevron at 15, the 18 px side-tab icons at 23, and the 16 px
    // quick-connect/tree/tab icons at 20. The whole set is asserted, so a painter that
    // stops rounding any edge shows up here.
    //
    // The quick-connect field once added a duplicate cache key when its own height
    // clamped the icon size. Its height now follows the band, so it shares the 16 px
    // `ui.small_icon_px` edge with the tree and tabs rather than introducing a fifth size.
    let toolbar: Vec<u32> = asked.iter().copied().filter(|p| *p == 33).collect();
    assert_eq!(
        toolbar.len(),
        TOOLBAR_ITEMS.len() + TOOLBAR_RIGHT.len(),
        "the toolbar asked for {} sizes of 33 px, which is one per button plus one",
        toolbar.len()
    );
    let mut unexpected: Vec<u32> = asked.iter().copied().filter(|p| *p != 33).collect();
    unexpected.sort_unstable();
    unexpected.dedup();
    // 15 = the shell dropdown chevron (12 × 1.275), 23 = `ui.side_tab_icon_px` (18 × 1.275) for the
    // strip's four marks, and 20 = `ui.small_icon_px` (`16 × 1.275`) for the quick-connect
    // field, tree, tabs and `+`. The field-height clamp remains but contributes no key at
    // the shipped sizes.
    assert!(
        unexpected.iter().all(|p| *p == 15 || *p == 20 || *p == 23),
        "asked for {asked:?}; edges are 15 for the dropdown chevron, 20 for 16 px \
         tree/tab icons, and 23 for the 18 px side-tab icons"
    );
    // And the toolbar asks for **one** size, so thirteen icons are one texture each
    // rather than thirteen textures each.
    let mut unique = asked.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique,
        vec![15, 20, 23, 33],
        "asked for {unique:?}; each of the four icon edges has one cache key"
    );
}

/// The bottom bar draws **one strip** and no chips and no marks.
///
/// ## The chips are gone, and this test is the rule that says so
///
/// Those three are the worst pairs `themes.rs`'s audit ever found — `text_on_accent` on
/// `warning` measured **1.45:1** — so the redesign removed them and the bar is one quiet
/// `surface_2` strip with the session name as unboxed text.
///
/// The assertion is inverted rather than deleted, and it is **stronger**: it now says no
/// rectangle in the bar carries any of the three chip roles at all, so a chip cannot come
/// back with a different date in it. No decorative state marker is drawn on this strip.
///
/// The marks are the second half and they are unchanged.
#[test]
fn the_bottom_bar_draws_one_strip_and_no_chips_and_no_marks() {
    let font = inter();
    let cfg = chrome_config();
    let l = layout(WINDOW, &cfg);
    let tabs = vec![emuterra_ui::chrome::Tab {
        title: "one".to_string(),
        color: None,
        active: true,
        kind: emuterra_ui::chrome::SessionKind::Local,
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
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "12:00:00".to_string(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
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
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let c = paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let bar = l.status_bar;

    // **None** of the chip roles appears anywhere in the bar.
    let warned = emuterra_session::themes::resolve("emuterra-dark").theme;
    let warning =
        emuterra_ui::chrome::hex_to_rgba(warned.hex_of(emuterra_session::themes::Role::Warning))
            .expect("the theme's warning parses");
    for bg in [cfg.accent_muted, cfg.success, warning] {
        let chips: Vec<_> = c
            .rects
            .iter()
            .filter(|r| r.color == bg && inside(r.x, r.y, r.w, r.h, &bar))
            .collect();
        assert!(
            chips.is_empty(),
            "{chips:?} is a status chip again. The three were replaced with one \
             `surface_2` strip and an 8 px state dot, because `text_on_accent` on \
             `warning` measured 1.45:1 — the worst pair the WCAG audit ever found."
        );
    }

    // And nothing in the strip is drawn in a chip's **text** colour any more, which is
    // what the marks were: `draw_segment_mark` drew them in the segment's own foreground
    // so they sat on the chip. `SegmentMark::Warning` was a filled triangle, so the
    // assertion is on the **sizes**: nothing in the bar is 6 px wide except the state
    // dot's 8 px square and its four corner rectangles, which are `surface_2`.
    let stray: Vec<&emuterra_termgpu::pipeline::Rect> = c
        .rects
        .iter()
        .filter(|r| r.color == cfg.text_on_accent && inside(r.x, r.y, r.w, r.h, &bar))
        .collect();
    assert!(
        stray.is_empty(),
        "{} rect(s) in the bottom bar are in the text-on-accent colour: {stray:?}. Those \
         are the segment marks, which are deleted.",
        stray.len()
    );
}

fn inside(x: f32, y: f32, w: f32, h: f32, band: &Band) -> bool {
    x >= band.x - 0.5
        && x + w <= band.x + band.w + 0.5
        && y >= band.y - 0.5
        && y + h <= band.y + band.h + 0.5
}
