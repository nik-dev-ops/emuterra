//! WCAG 2.5.8 target size over the painter's hit bands.
//!
//! ## The rule, and where it applies
//!
//! SC 2.5.8: a pointer target is at least **24 by 24 CSS pixels**, unless the
//! **spacing exception** applies — a 24-pixel circle centred on the target's
//! bounding box misses every other target. For the window's stacked row lists the
//! rule the ledger wrote down is its measurable form: **a row band is at least 24
//! px tall, or it leaves at least 4 px between itself and the next row band**.
//! That is exactly the circle rule at the shipped row height: two 20 px bands
//! 4 px apart put their 24 px circles one pixel short of each other, and touching
//! bands put them through each other.
//!
//! Meeting 2.5.8 by moving those numbers would break the parity every capture is gated on.
//!
//! * **`comfortable` — the default, the accessible choice** — pays the density's
//!   own row gap (`Density::gap_px`, one spacing unit) as the *pitch*: the bands
//!   stay `ui.tree_row_height` tall and the lists leave 4 px between them, so
//!   every stacked row meets the spacing exception. This is what the first test
//!   asserts, for the session tree and for the Files listing (the sidebar's SFTP
//!   pane — the two lists GAP-27 named).
//! * The guide's accessibility page says which density a person who needs 2.5.8 must
//!   choose.
//! * **The status strip's cells are exempted with the same dated note**: the
//!   strip is the parity reference's own 20 px band, and every cell in it has a
//!   keyboard or panel equivalent (the ledger's "equivalent control" clause).
//! * A target **wholly inside** a taller interactive band (the live dot, the
//!   badges, the twisties, the tag chips, the tab's close cross) is measured as
//!   part of that band's row — the outer target is what the spacing rule is
//!   about, and it is the row that is checked.
//!
//! The numbers are read from **the hit map** — the one geometry the painter draws
//! from and the click handler answers — never from a second copy of the layout.

use emuterra_session::Settings;
use emuterra_ui::chrome::{
    ChromeConfig, ChromeState, HitMap, RowKind, Scrollbar, SftpPaneView, SideTab, StatusStrip, Tab,
    TreeRow,
};

/// The schema's default settings with one key changed **through `set`**.
fn with(key: &str, value: &str) -> Settings {
    let mut s = Settings::default();
    s.set(key, value)
        .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
    s
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The gallery window, so the numbers describe the captured picture's band.
const WINDOW: (u32, u32) = (816, 639);

fn some_tree() -> Vec<TreeRow> {
    (0..6)
        .map(|i| TreeRow {
            depth: 0,
            label: format!("host-{i}"),
            kind: RowKind::Session,
            connected: i % 2 == 0,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect()
}

fn a_state<'a>(
    tree: &'a [TreeRow],
    side_tab: SideTab,
    sftp: Option<&'a SftpPaneView>,
    menu: &'a [String],
    toolbar: &'a [emuterra_ui::chrome::ToolbarButton],
    tabs: &'a [Tab],
) -> ChromeState<'a> {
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
        sftp,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: None,
        tooltip: None,
        menu,
        toolbar,
        tabs,
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree,
        uncollapsed: tree,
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
            connected: Some(true),
            endpoint: "emuterra".into(),
            user: "root".into(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "12:00:00".into(),
        },
        sidebar_search: None,
        side_tab,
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

/// The map of a real window at one density.
fn map_at(density: &str, side_tab: SideTab, sftp: Option<&SftpPaneView>) -> (ChromeConfig, HitMap) {
    let settings = with("ui.density", density);
    let cfg = ChromeConfig::from_settings(&settings);
    let font = a_font();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let tree = some_tree();
    let menu: Vec<String> = emuterra_ui::chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let toolbar = emuterra_ui::chrome::toolbar_buttons();
    let tabs = vec![Tab {
        title: "local shell".into(),
        color: None,
        active: true,
        kind: emuterra_ui::chrome::SessionKind::Local,
        connected: true,
        home: false,
        broadcast: false,
        agent: false,
    }];
    let state = a_state(&tree, side_tab, sftp, &menu, &toolbar, &tabs);
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    (cfg, map)
}

fn pane_view() -> SftpPaneView {
    use emuterra_ui::file_pane::EntryKind;
    let rows = (0..6)
        .map(|i| emuterra_ui::sftp_pane::PaneRow {
            name: format!("file-{i}.txt"),
            kind: EntryKind::File,
            size: 120,
            modified: Some(1_700_000_000),
            owner: None,
            permissions: None,
            target: None,
            faded: false,
            selected: false,
        })
        .collect();
    SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: "/srv/example".into(),
        alias: None,
        location: "/srv/example".into(),
        path_edit: None,
        note: String::new(),
        queue: Default::default(),
        rows,
        first: 0,
        total: 6,
        focused: false,
        scp: false,
        sudo: false,
        tools: Vec::new(),
        path_error: None,
        path_menu_open: false,
        columns: Vec::new(),
        status: String::new(),
        float: None,
    }
}

/// Every pair of neighbouring bands, and the rule: **height ≥ 24 or gap ≥ 4**.
///
/// The gap is measured between the **bands the map itself produced** — the ones
/// the painter fills and the click handler answers — and a negative distance
/// (bands that overlap) is the worst value the rule can see, so it is checked
/// rather than assumed away.
fn assert_rows_meet_2_5_8(name: &str, bands: &[f32], heights: &[f32]) {
    assert_eq!(bands.len(), heights.len(), "{name}: the walk lost a band");
    for (i, h) in heights.iter().enumerate() {
        if *h >= 24.0 {
            continue;
        }
        let mut gaps: Vec<f32> = Vec::new();
        if i > 0 {
            gaps.push(bands[i] - (bands[i - 1] + heights[i - 1]));
        }
        if i + 1 < bands.len() {
            gaps.push(bands[i + 1] - (bands[i] + *h));
        }
        let worst = gaps
            .into_iter()
            .fold(f32::INFINITY, f32::min)
            .min(f32::INFINITY);
        assert!(
            worst >= 4.0 - 1e-3,
            "{name}: row {i} is {h:.1} px tall and leaves {worst:.1} px to its \
             neighbour — under WCAG 2.5.8's 24 px without the 4 px spacing exception \
             (all tops {bands:?}, all heights {heights:?})"
        );
    }
}

fn tops_and_heights(map: &HitMap) -> (Vec<f32>, Vec<f32>) {
    let tops: Vec<f32> = map.tree_rows.iter().map(|s| s.band.y).collect();
    let heights: Vec<f32> = map.tree_rows.iter().map(|s| s.band.h).collect();
    (tops, heights)
}

/// **The comfortable density's stacked rows meet WCAG 2.5.8**.
///
/// The session tree first — the list GAP-27 named, and the one the owner opens
/// every day — and the Files listing's sidebar pane with it. Every band is the
/// row's own height, and the pitch leaves the density's gap: a row that is not
/// 24 px tall is 4 px away from its neighbours, which is the spacing exception
/// in its measurable form.
#[test]
fn the_comfortable_rows_meet_wcag_2_5_8_by_spacing() {
    // 1. the session tree.
    let (cfg, map) = map_at("comfortable", SideTab::Sessions, None);
    let (tops, heights) = tops_and_heights(&map);
    assert!(tops.len() >= 5, "the walk lost the tree's rows: {tops:?}");
    assert_rows_meet_2_5_8("session tree", &tops, &heights);
    let gap = cfg.tree_row_pitch - cfg.tree_row_height;
    assert!(
        gap >= 4.0 - 1e-3,
        "comfortable must step its rows by the density's gap (pitch {} for a row of \
         {}): the tree's bands are {:?} apart",
        cfg.tree_row_pitch,
        cfg.tree_row_height,
        tops.iter()
            .skip(1)
            .zip(&tops)
            .map(|(a, b)| a - b)
            .collect::<Vec<f32>>(),
    );

    // 2. the Files listing in the sidebar's pane.
    let view = pane_view();
    let (_cfg2, map2) = map_at("comfortable", SideTab::Sftp, Some(&view));
    let tops: Vec<f32> = map2.sftp_rows.iter().map(|s| s.band.y).collect();
    let heights: Vec<f32> = map2.sftp_rows.iter().map(|s| s.band.h).collect();
    assert!(
        tops.len() >= 5,
        "the pane drew no rows to measure: {tops:?}"
    );
    assert_rows_meet_2_5_8("files listing", &tops, &heights);
}

/// **`compact` and `dense` keep other clients-measured packed pitch** — the dated owner
/// exclusion.
///
/// The two packings are the parity reference's own geometry, and the parity tests
/// measure against them; a person who needs the spacing rule picks `comfortable`,
/// which is the default and what the guide's accessibility page says. This test
/// exists so the exclusion is **recorded**: it pins that these densities do *not*
/// add the gap, and it fails the day somebody changes one of the two answers.
#[test]
fn the_packed_densities_keep_the_parity_pitch_and_are_the_recorded_exclusion() {
    for density in ["compact", "dense"] {
        let (cfg, map) = map_at(density, SideTab::Sessions, None);
        assert_eq!(
            cfg.tree_row_pitch, cfg.tree_row_height,
            "{density} steps its rows by {0} for a band of {1}: the packed pitch is \
             the packed pitch is a parity metric and the exclusion says it does not \
             take the comfortable density's gap",
            cfg.tree_row_pitch, cfg.tree_row_height
        );
        let tops: Vec<f32> = map.tree_rows.iter().map(|s| s.band.y).collect();
        let steps: Vec<f32> = tops.iter().skip(1).zip(&tops).map(|(a, b)| a - b).collect();
        assert!(
            steps.iter().all(|s| (s - cfg.tree_row_height).abs() < 1e-3),
            "{density}: the tree's rows do not step by the row's own height ({steps:?})"
        );
    }
}
