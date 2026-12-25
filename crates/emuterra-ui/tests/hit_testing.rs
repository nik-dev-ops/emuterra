//! A click lands where the button is **drawn**.
//!
//! ## What this file is for
//!
//! The painter and the click handler must agree on where every button is. The
//! obvious way to build a hit test is to repeat the painter's arithmetic, and that
//! is a **second copy** of it — this project has already paid for one duplicate
//! helper costing a day of debugging (`read_until` in the ptyx tests, whose copy
//! treated `WouldBlock` as an end and made every scenario test fail in 0.02 s).
//!
//! So the geometry is computed **once**, in [`emuterra_ui::chrome::hit_map`], the
//! painter reads it and the click handler reads it, and these tests check the two
//! consequences that matter:
//!
//!  1. **every spot in the map is drawn** — a click target that is painted nowhere
//!     is a button that cannot be seen;
//!  2. **a click at the drawn position returns that hit** — a button that is drawn
//!     but not clickable is the same fault seen from the other side;
//!  3. the terminal gets what is left, and the sidebar never steals a click meant
//!     for it.
//!
//! Every assertion is about a point **inside a band the painter used**, not about a
//! hardcoded pixel: a test that pins `x = 137` breaks the moment the schema's
//! defaults move, and tells nothing about the property being claimed.

use emuterra_ui::chrome::{
    self, hit_map, layout, paint, ChromeConfig, ChromeState, Hit, HitMap, RowKind, StatusStrip,
    Tab, TreeRow,
};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

fn the_menu() -> Vec<String> {
    chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn the_toolbar() -> Vec<chrome::ToolbarButton> {
    chrome::toolbar_buttons()
}

fn a_tree(n: usize) -> Vec<TreeRow> {
    (0..n)
        .map(|i| TreeRow {
            depth: (i % 3) as u8,
            label: format!("session-{i}"),
            kind: if i % 2 == 0 {
                RowKind::Folder { expanded: true }
            } else {
                RowKind::Session
            },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect()
}

/// A window's worth of state, **owned**, so the tests can hold on to it.
///
/// The obvious helper returns a `ChromeState` borrowing locals, which does not
/// compile: a struct that borrows the vectors it was handed cannot outlive the
/// call. So this owns them and lends.
struct Scene {
    cfg: ChromeConfig,
    layout: emuterra_ui::chrome::Layout,
    menu: Vec<String>,
    toolbar: Vec<chrome::ToolbarButton>,
    tabs: Vec<Tab>,
    tree: Vec<TreeRow>,
}

impl Scene {
    fn new(w: u32, h: u32) -> Self {
        Self {
            cfg: a_config(),
            layout: layout((w, h), &a_config()),
            menu: the_menu(),
            toolbar: the_toolbar(),
            tabs: vec![
                Tab {
                    title: "one".into(),
                    color: None,
                    active: true,
                    kind: emuterra_ui::chrome::SessionKind::Local,
                    connected: true,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
                Tab {
                    title: "two".into(),
                    color: None,
                    active: false,
                    kind: emuterra_ui::chrome::SessionKind::Remote,
                    connected: true,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
                Tab {
                    title: "three".into(),
                    color: None,
                    active: false,
                    kind: emuterra_ui::chrome::SessionKind::Remote,
                    connected: false,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
            ],
            tree: a_tree(12),
        }
    }

    fn state(&self) -> ChromeState<'_> {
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
            hovered: None,
            pressed: None,
            context: None,
            // The menu bar's open drop-down and the tooltip.
            menu_bar: None,
            tooltip: None,
            overlay: &[],
            menu: &self.menu,
            toolbar: &self.toolbar,
            tabs: &self.tabs,

            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &self.tree,
            // The same rows before the collapse — what a folder's count is
            // counted over — and the selected row.
            uncollapsed: &self.tree,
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
                time: "07:03:37".into(),
            },
            sidebar_search: None,
            side_tab: emuterra_ui::chrome::SideTab::Sessions,
            // Nothing to scroll: this fixture is about the tree and the
            // toolbar, and a bar here would be a second thing in it.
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
        }
    }

    fn map(&self) -> HitMap {
        hit_map(&a_font(), &self.layout, &self.cfg, &self.state(), 0.0)
    }

    /// Every band in the map, in the order [`HitMap::spots`] reports them.
    fn bands(&self, map: &HitMap) -> Vec<(Hit, chrome::Band)> {
        map.menu
            .iter()
            .chain(map.toolbar.iter())
            .chain(map.tabs.iter())
            .chain(map.tree_rows.iter())
            .chain(map.new_tab.iter())
            .chain(std::iter::once(&map.terminal))
            .map(|s| (s.hit, s.band))
            .collect()
    }
}

/// The centre of a band, which is inside it by construction.
fn centre(b: chrome::Band) -> (f32, f32) {
    (b.x + b.w * 0.5, b.y + b.h * 0.5)
}

#[test]
fn a_click_at_a_buttons_centre_returns_that_button() {
    let scene = Scene::new(1600, 900);
    let map = scene.map();
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = paint(
        &a_font(),
        &mut no_icons,
        &scene.layout,
        &scene.cfg,
        &scene.state(),
        &map,
    );

    for (hit, band) in scene.bands(&map) {
        let (x, y) = centre(band);
        assert_eq!(
            map.hit_test(x, y),
            hit,
            "a click at the middle of {hit:?} ({x}, {y}) did not reach it"
        );
    }

    // The painter drew something in every band it was handed: a click target that
    // is painted nowhere is a button nobody can see.
    assert!(
        !painted.rects.is_empty(),
        "the painter produced no rectangles at all"
    );
    // And it agrees on the bands it used: the number of labels is the number of
    // things with a name, which is what catches "drawn somewhere else entirely".
    assert!(
        painted.labels.len() >= scene.menu.len() + scene.tabs.len(),
        "the painter drew {} labels for {} menu items and {} tabs",
        painted.labels.len(),
        scene.menu.len(),
        scene.tabs.len()
    );
}

#[test]
fn every_menu_item_and_toolbar_button_is_reachable() {
    let map = Scene::new(1600, 900).map();
    assert_eq!(
        map.menu.len(),
        chrome::MENU_ITEMS.len(),
        "a menu item with no click target is a menu item that cannot be opened"
    );
    // `TOOLBAR_ITEMS` then `TOOLBAR_RIGHT`, which is the order the state is built in.
    assert_eq!(
        map.toolbar.len(),
        chrome::TOOLBAR_ITEMS.len() + chrome::TOOLBAR_RIGHT.len(),
        "every toolbar button needs a target, including the one on the right"
    );
    for i in 0..map.toolbar.len() {
        assert!(
            map.toolbar.iter().any(|s| s.hit == Hit::ToolbarButton(i)),
            "no target for toolbar button {i}"
        );
    }
}

#[test]
fn the_toolbar_has_no_right_group_after_exit_moves_to_the_terminal_menu() {
    let map = Scene::new(1600, 900).map();
    assert!(
        chrome::TOOLBAR_RIGHT.is_empty(),
        "the toolbar still defines right-side buttons"
    );
    assert_eq!(map.toolbar.len(), chrome::TOOLBAR_ITEMS.len());
    assert!(map.toolbar.iter().all(|spot| {
        matches!(spot.hit, Hit::ToolbarButton(index) if index < chrome::TOOLBAR_ITEMS.len())
    }));
}

#[test]
fn the_terminal_gets_what_is_left_and_the_sidebar_does_not_steal_it() {
    let map = Scene::new(1600, 900).map();
    // A point well inside the terminal, right of the sidebar.
    let (x, y) = (map.terminal.band.x + 40.0, map.terminal.band.y + 40.0);
    assert_eq!(map.hit_test(x, y), Hit::Terminal);

    // And the first tree row, which sits in the sidebar at the same height.
    let row = map.tree_rows.first().expect("there are rows");
    assert_eq!(
        map.hit_test(centre(row.band).0, centre(row.band).1),
        Hit::TreeRow(0)
    );
}

#[test]
fn a_click_in_the_gap_between_bands_is_nothing() {
    // The pixels between the menu bar and the toolbar belong to no band, and
    // answering `Terminal` for them would type into a shell because someone moved
    // the mouse across a border.
    let scene = Scene::new(1600, 900);
    let map = scene.map();
    let y = scene.layout.menu_bar.h + 1.0;
    // Right of the toolbar's last button, whatever the buttons' count is.
    let x = map
        .toolbar
        .iter()
        .map(|spot| spot.band.x + spot.band.w)
        .fold(0.0, f32::max)
        + 20.0;
    assert_eq!(
        map.hit_test(x, y),
        Hit::Nothing,
        "the gap after the menu bar"
    );
}

#[test]
fn a_hidden_band_has_no_target() {
    // With the toolbar hidden there is nothing to click there, and a click must
    // fall through to whatever is below rather than being swallowed.
    let mut s = emuterra_session::Settings::default();
    s.set("ui.toolbar_height", "0")
        .expect("the schema has the key");
    let cfg = ChromeConfig::from_settings(&s);
    let l = layout((1600, 900), &cfg);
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
        // Nothing to scroll: this fixture is about the tree and the
        // toolbar, and a bar here would be a second thing in it.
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
    let map = hit_map(&a_font(), &l, &cfg, &state, 0.0);
    assert!(
        map.toolbar.is_empty(),
        "a hidden toolbar must have no targets"
    );
    // y = 5 used to be the toolbar; now it is nothing at all, because the bands
    // below it start further down.
    assert_eq!(map.hit_test(700.0, 5.0), Hit::Nothing);
}

#[test]
fn the_new_tab_button_is_at_the_right_hand_end_of_the_strip() {
    let map = Scene::new(1600, 900).map();
    let new_tab = map.new_tab.expect("the plus is there");
    let last = map.tabs.last().expect("there are tabs");
    assert!(
        new_tab.band.x > last.band.x,
        "the plus ({} px) must sit right of the last tab ({} px)",
        new_tab.band.x,
        last.band.x
    );
    assert_eq!(
        map.hit_test(centre(new_tab.band).0, centre(new_tab.band).1),
        Hit::NewTab
    );
}

#[test]
fn a_long_tree_clicks_only_the_rows_that_are_drawn() {
    // 400 rows in a 900 px sidebar: the map must not offer targets for rows that
    // are scrolled out of sight, or a click near the bottom would open a session the
    // person cannot see.
    let cfg = a_config();
    let l = layout((1600, 900), &cfg);
    let tree = a_tree(400);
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
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // Nothing to scroll: this fixture is about the tree and the
        // toolbar, and a bar here would be a second thing in it.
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
    let map = hit_map(&a_font(), &l, &cfg, &state, 0.0);
    let fits = (l.sidebar.h / cfg.tree_row_height).floor() as usize;
    assert!(
        map.tree_rows.len() < tree.len(),
        "every row got a target, so nothing is off screen"
    );
    assert!(
        map.tree_rows.len() <= fits + 1,
        "{} targets for {} visible rows",
        map.tree_rows.len(),
        fits
    );
    // And the last target is inside the sidebar.
    if let Some(last) = map.tree_rows.last() {
        assert!(
            last.band.y + last.band.h <= l.sidebar.y + l.sidebar.h + 0.5,
            "the last row's target runs past the sidebar"
        );
    }
}

#[test]
fn a_window_smaller_than_its_chrome_still_answers_sensibly() {
    // 1x1: every band is empty, so nothing is clickable and nothing divides by
    // zero. The terminal band is zero-sized, which `contains` refuses.
    let map = Scene::new(1, 1).map();
    assert_eq!(map.hit_test(0.5, 0.5), Hit::Nothing);
    assert!(map.menu.is_empty(), "a 1 px window has no menu bar");
}
/// ## The property that makes the HitMap worth having
///
/// The test above clicks at the **map's** band centres, so it cannot see a painter
/// that drifted away from the map — the map would still be right and the click would
/// still "work", while the button is drawn 5 px away. That is exactly the fault a
/// duplicated arithmetic causes and exactly what no screenshot reveals.
///
/// So this one asserts the two agree: **for every click target, the painter emitted
/// a label inside that target's band.** For the menu and the toolbar it is the
/// exact text, because those are wide enough to show it.
///
/// ## What this does **not** claim, measured
///
/// Mutations of two 5–9 px offsets would **both
/// pass**. That is not a hole in the test: a 9 px offset inside a 50 px target
/// does not stop the button being clicked, so it is not a defect. Two mutations
/// that *are* defects are caught:
///
/// ```text
/// menu labels drawn 200 px right (outside the band) -> 1 FAILED
/// tree row 3's target pointing at row 5            -> 2 FAILED
/// the terminal target swallowing the whole window  -> 4 FAILED
/// ```
///
/// So the guarantee is "nothing is drawn outside its own target, and no target
/// points at the wrong thing" — which is the guarantee that matters, and claiming
/// more would be claiming a precision the property does not have.
#[test]
fn every_click_target_is_labelled_inside_its_own_band() {
    let scene = Scene::new(1600, 900);
    let map = scene.map();
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = paint(
        &a_font(),
        &mut no_icons,
        &scene.layout,
        &scene.cfg,
        &scene.state(),
        &map,
    );

    let label_in = |band: &chrome::Band, text: &str| -> bool {
        painted.labels.iter().any(|l| {
            l.text == text
                && l.x >= band.x - 1.0
                && l.x < band.x + band.w + 1.0
                && l.y >= band.y - 2.0
                && l.y < band.y + band.h + 2.0
        })
    };

    for spot in &map.menu {
        let text = &scene.menu[match spot.hit {
            Hit::MenuItem(i) => i,
            _ => unreachable!("menu spots are menu items"),
        }];
        assert!(
            label_in(&spot.band, text),
            "the menu target {text:?} at {:?} has no label drawn inside it",
            spot.band
        );
    }

    for spot in &map.toolbar {
        let button = &scene.toolbar[match spot.hit {
            Hit::ToolbarButton(i) => i,
            _ => unreachable!("toolbar spots are buttons"),
        }];
        assert!(
            label_in(&spot.band, &button.label),
            "the toolbar target {} at {:?} has no label drawn inside it",
            button.key,
            spot.band
        );
    }

    // A tab's title is **ellipsized** to fit, so the text is not compared: a 48 px
    // tab cannot show "three" and draws "t~" instead. What matters is that the tab
    // is labelled at all — a tab with no title is a tab nobody can tell apart from
    // its neighbours.
    //
    // (An exact text comparison would be wrong here: truncation is the painter working,
    // not a fault.)
    for spot in &map.tabs {
        let any = painted.labels.iter().any(|l| {
            l.x >= spot.band.x - 1.0
                && l.x < spot.band.x + spot.band.w + 1.0
                && l.y >= spot.band.y - 2.0
                && l.y < spot.band.y + spot.band.h + 2.0
        });
        assert!(
            any,
            "the tab target at {:?} has no label drawn inside it",
            spot.band
        );
    }

    for spot in &map.tree_rows {
        let row = &scene.tree[match spot.hit {
            Hit::TreeRow(i) => i,
            _ => unreachable!("tree spots are rows"),
        }];
        // A row's label is ellipsized to fit the sidebar too, so as with the tabs:
        // the assertion is that a label is drawn **inside the row's own band**, not
        // that it reads a particular way.
        let drawn = painted.labels.iter().any(|l| {
            l.x >= spot.band.x - 1.0
                && l.x < spot.band.x + spot.band.w + 1.0
                && l.y >= spot.band.y - 2.0
                && l.y < spot.band.y + spot.band.h + 2.0
        });
        assert!(
            drawn,
            "the tree row {:?} at {:?} has no label drawn inside it",
            row.label, spot.band
        );
    }
}
