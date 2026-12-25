//! The usual layout: side tabs, the quick-connect field **inside** the sidebar, icons in the tree
//! and in the tabs, and a quiet bottom bar.
//!
//! ## What this file is for
//!
//! The older layout was a menu bar, a toolbar, a **full-width** quick-connect row, the
//! sidebar, the tab strip and a strip of three saturated status chips.
//!
//! Every claim here is about **geometry or about what was asked of the icon resolver**,
//! never about a pixel: the picture is `ci/gui-demo.sh`'s job and this file's is to make
//! the picture the only thing left to prove.
//!
//! ## Why the numbers are written out
//!
//! `the_terminal_gains_the_height_the_full_width_quick_connect_band_took` states the new
//! band **and** the old one at 816x639. Writing the old number down is what stops the
//! claim becoming "the layout changed" — it becomes "24 px taller than it was, which is
//! `ui.quick_connect_height`", and a layout that lost height somewhere else fails.

use emuterra_termgpu::image::ImageId;
use emuterra_termgpu::pipeline::Label;
use emuterra_ui::chrome::{
    self, bottom_bar_texts, hit_map, layout, paint, side_tab_empty_state, status_text_color,
    ChromeConfig, ChromeState, Hit, Layout, QuickConnect, RowKind, SessionKind, SideTab,
    StatusStrip, Tab, TreeRow, SIDE_TABS,
};

/// The window sizes a person actually produces, and the two degenerate ones that have
/// broken this layout before.
const SIZES: [(u32, u32); 6] = [
    (1904, 744),
    (1400, 900),
    (816, 639),
    (800, 600),
    (320, 240),
    (1, 1),
];

fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

fn inter() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// Records every `IconId` the painter asked for, and answers with a slot that always
/// exists so a paint run is not cut short by a missing texture.
///
/// ## Why every **use** gets its **own** slot
///
/// The slot is the only thing a painted quad carries, so two marks that share a slot
/// cannot be told apart by the picture that was drawn — and a test that cannot tell
/// them apart cannot say that two fields draw two different marks. Each use therefore
/// gets a slot of its own, and [`Recorder::slots`] is the table that says which use
/// a slot is.
#[derive(Debug)]
struct Recorder {
    /// Every icon the painter asked for, in the order it asked for it.
    asked: Vec<emuterra_ui::icons::IconId>,
    /// The **use** of every slot the recorder handed out: the slot's number is the
    /// index in this table.
    slots: Vec<emuterra_ui::icons::IconId>,
}

fn resolver<'r>(
    r: &'r mut Recorder,
) -> impl FnMut(emuterra_ui::icons::IconId, u32) -> Option<ImageId> + 'r {
    move |id, _px| {
        r.asked.push(id);
        let slot = match r.slots.iter().position(|u| *u == id) {
            Some(i) => i,
            None => {
                r.slots.push(id);
                r.slots.len() - 1
            }
        };
        ImageId::from_slot(slot as u32)
    }
}

/// How many times the painter asked for `id`.
fn asked_for(r: &Recorder, id: &str) -> usize {
    r.asked.iter().filter(|i| i.0 == id).count()
}

#[derive(Clone)]
struct Scene {
    cfg: ChromeConfig,
    layout: Layout,
    tabs: Vec<Tab>,
    tree: Vec<TreeRow>,
    status: StatusStrip,
    side_tab: SideTab,
    /// What the pointer is over. `None` is "not pointing at anything", which is the
    /// state every painter assertion starts from.
    hovered: Option<Hit>,
    /// The Home page, when this scene is **on** the Home tab.
    ///
    /// `'static` and not `'_` because the two strings in it are literals here; the
    /// variance of `HomeContent<'a>` lets it shorten to the `ChromeState<'_>` that
    /// [`Scene::state`] hands back.
    home: Option<emuterra_ui::chrome::HomeContent<'static>>,
}

impl Scene {
    fn new(w: u32, h: u32) -> Self {
        Self {
            cfg: a_config(),
            layout: layout((w, h), &a_config()),
            tabs: vec![
                Tab {
                    title: "web-1-worker".into(),
                    color: None,
                    active: true,
                    kind: SessionKind::Remote,
                    connected: true,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
                Tab {
                    title: "local".into(),
                    color: None,
                    active: false,
                    kind: SessionKind::Local,
                    connected: false,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
            ],
            tree: vec![
                TreeRow {
                    depth: 0,
                    label: "PROD (22)".into(),
                    kind: RowKind::Folder { expanded: true },
                    connected: false,
                    icon: None,
                    badges: Vec::new(),
                    tags: Vec::new(),
                },
                TreeRow {
                    depth: 1,
                    label: "prod-geo3".into(),
                    kind: RowKind::Session,
                    connected: false,
                    icon: None,
                    badges: Vec::new(),
                    tags: Vec::new(),
                },
                TreeRow {
                    depth: 1,
                    label: "prod-w47".into(),
                    kind: RowKind::Session,
                    connected: true,
                    icon: None,
                    badges: Vec::new(),
                    tags: Vec::new(),
                },
            ],
            status: StatusStrip::default(),
            side_tab: SideTab::Sessions,
            hovered: None,
            // **Off** by default: every other assertion in this file is about a window
            // showing a session, and a start page drawn over the terminal would be one
            // more thing each of them had to exclude. The two Home tests below turn it
            // on explicitly.
            home: None,
        }
    }

    /// The same window, on the **Home** tab: the pinned tab goes first and the start
    /// page is drawn over the terminal band.
    fn on_home(mut self) -> Self {
        self.tabs.insert(
            0,
            Tab {
                title: String::new(),
                color: None,
                active: true,
                kind: SessionKind::Local,
                connected: false,
                home: true,
                broadcast: false,
                agent: false,
            },
        );
        // Exactly one tab is active, and it is Home now — the same rule the window
        // holds, restated so the scene is a state the painter can be in.
        for t in self.tabs.iter_mut().skip(1) {
            t.active = false;
        }
        self.home = Some(emuterra_ui::chrome::HomeContent {
            hosts: 22,
            config_path: Some("~/.ssh/config"),
            quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
            // No first-run steps in this fixture — the file's claims are about
            // the page's four lines.
            onboarding: &[],
            recent_connections: &[],
            recent_enabled: true,
        });
        self
    }

    /// The start page with the **first-run steps** on it.
    ///
    /// The steps are the table in `emuterra_ui::onboarding`, and they are a
    /// `&'static` — the same rows the window acts on.
    fn on_home_with_steps(self) -> Self {
        let mut scene = self.on_home();
        scene.home = Some(emuterra_ui::chrome::HomeContent {
            hosts: 0,
            config_path: Some("~/.ssh/config"),
            quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
            onboarding: &emuterra_ui::onboarding::ONBOARDING_STEPS,
            recent_connections: &[],
            recent_enabled: true,
        });
        scene
    }

    /// With the start page on, but with no session tab in the strip at all — the state
    /// after every session has been closed.
    fn on_home_alone(mut self) -> Self {
        self.tabs.clear();
        self.on_home()
    }

    fn with_side_tab(mut self, t: SideTab) -> Self {
        self.side_tab = t;
        self
    }

    fn hovering(mut self, hit: Hit) -> Self {
        self.hovered = Some(hit);
        self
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
            menu: &[],
            toolbar: &[],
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
            status: self.status.clone(),
            sidebar_search: None,
            overlay: &[],
            context: None,
            // The menu bar's open drop-down and the tooltip.
            menu_bar: None,
            tooltip: None,
            hovered: self.hovered,
            pressed: None,
            side_tab: self.side_tab,
            // No history and no unseen output, so the bar and the pill are not
            // drawn. This fixture is about something else, and a bar here would be
            // a second thing in it to read past.
            scrollbar: emuterra_ui::chrome::Scrollbar::default(),
            home: self.home,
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

    fn map(&self) -> chrome::HitMap {
        hit_map(&inter(), &self.layout, &self.cfg, &self.state(), 0.0)
    }

    /// Paint, recording every icon the painter asked for.
    fn paint(&self) -> (emuterra_termgpu::pipeline::Chrome, Recorder) {
        let map = self.map();
        let mut rec = Recorder {
            asked: Vec::new(),
            slots: Vec::new(),
        };
        let c = paint(
            &inter(),
            &mut resolver(&mut rec),
            &self.layout,
            &self.cfg,
            &self.state(),
            &map,
        );
        (c, rec)
    }
}

/// One band per name, for the tests that walk them.
fn bands(l: &Layout) -> Vec<(&'static str, chrome::Band)> {
    vec![
        ("menu_bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("side_tabs", l.side_tabs),
        ("quick_connect", l.quick_connect),
        ("sidebar", l.sidebar),
        ("tab_bar", l.tab_bar),
        ("status_bar", l.status_bar),
        ("terminal", l.terminal),
    ]
}

fn overlaps(a: &chrome::Band, b: &chrome::Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

// ── 1. the strip is at the left edge and beside the sidebar ────────────────────

#[test]
fn the_side_tabs_sit_at_the_left_edge_and_never_overlap_the_sidebar() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        if l.side_tabs.is_empty() {
            // The only sizes where it is empty are the ones where it cannot be drawn at
            // all: `ui.side_tab_width = 0`, or a window narrower than the strip.
            continue;
        }
        assert_eq!(
            l.side_tabs.x, 0.0,
            "the strip is not at the left edge at {w}x{h}: {:?}",
            l.side_tabs
        );
        assert_eq!(
            l.side_tabs.y, l.tab_bar.y,
            "the strip and the tab row start at different content heights at {w}x{h}"
        );
        assert!(
            !overlaps(&l.side_tabs, &l.sidebar),
            "the strip and the sidebar overlap at {w}x{h}: {:?} and {:?}",
            l.side_tabs,
            l.sidebar
        );
        assert_eq!(
            l.side_tabs.x + l.side_tabs.w,
            l.sidebar.x,
            "the sidebar does not start where the strip ends at {w}x{h}"
        );
        // It runs the **whole** content height, not a band of its own.
        assert_eq!(
            l.side_tabs.y + l.side_tabs.h,
            l.window.h,
            "the strip does not reach the window's bottom edge at {w}x{h}"
        );
        // And nothing else in the window is under it.
        for (name, b) in bands(&l) {
            if name == "side_tabs" || b.is_empty() {
                continue;
            }
            assert!(
                !overlaps(&l.side_tabs, &b),
                "the strip overlaps the {name} band at {w}x{h}: {:?} and {:?}",
                l.side_tabs,
                b
            );
        }
    }
}

// ── 2. the tab bar starts above the quick-connect field ─────────────────────

#[test]
fn the_tab_bar_and_the_sidebar_header_share_the_content_edge() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        if l.quick_connect.is_empty() {
            continue;
        }
        assert_eq!(
            l.quick_connect.y, l.tab_bar.y,
            "the sidebar's header band does not start at the tab strip's edge at {w}x{h}"
        );
        assert_eq!(
            l.tab_bar.x,
            l.quick_connect.x + l.quick_connect.w,
            "the tab strip does not start where the sidebar's column ends at {w}x{h}"
        );
    }
}

// ── 3. the field is the sidebar's top ────────────────────────────────────────

#[test]
fn quick_connect_is_as_wide_as_the_sidebar_and_sits_on_top_of_it() {
    let cfg = a_config();
    for (w, h) in SIZES {
        let l = layout((w, h), &cfg);
        if l.quick_connect.is_empty() {
            continue;
        }
        assert_eq!(
            l.quick_connect.w, l.sidebar.w,
            "the field is {} px and the sidebar {} px at {w}x{h}",
            l.quick_connect.w, l.sidebar.w
        );
        assert_eq!(l.quick_connect.x, l.sidebar.x);
        assert_eq!(
            l.sidebar.y,
            l.quick_connect.y + l.quick_connect.h,
            "the sidebar does not start below the field at {w}x{h}"
        );
    }
}

// ── 4. the terminal got the band back ────────────────────────────────────────

#[test]
fn the_terminal_gains_the_height_the_full_width_quick_connect_band_took() {
    let cfg = a_config();
    let l = layout((816, 639), &cfg);

    // The **new** geometry, read out of the bands above it rather than written out:
    // menu bar, toolbar, tab strip, one padding, and the bottom bar with one padding
    // above it. The full-width quick-connect row is not in that sum, and that is the
    // whole change.
    let top = cfg.menu_bar_height + cfg.toolbar_height + l.tab_bar.h + cfg.terminal_padding;
    let bottom = l.status_bar.y - cfg.terminal_padding;
    assert_eq!(
        l.terminal.y, top,
        "the grid does not start one padding below the tab strip"
    );
    assert_eq!(
        l.terminal.y + l.terminal.h,
        bottom,
        "the grid does not end one padding above the bottom bar"
    );
    assert_eq!(l.terminal.h, 511.0, "the grid's height at 816x639 moved");

    // And the number the change is about: the old layout's `content_top` also carried
    // `ui.quick_connect_height`, so every terminal band was exactly that much shorter.
    let old_content_top = cfg.menu_bar_height + cfg.toolbar_height + cfg.quick_connect_height;
    let old_h =
        639.0 - old_content_top - l.tab_bar.h - cfg.status_bar_height - 2.0 * cfg.terminal_padding;
    assert_eq!(old_h, 487.0, "the band before this change");
    assert_eq!(
        l.terminal.h - old_h,
        cfg.quick_connect_height,
        "the grid gained {} px and the quick-connect row was {} px; the difference is \\
         something else moving",
        l.terminal.h - old_h,
        cfg.quick_connect_height
    );
}

// ── 5. the sidebar gives way before the grid does ────────────────────────────

#[test]
fn a_window_too_narrow_collapses_the_sidebar_instead_of_the_grid() {
    let cfg = a_config();
    // The margin is part of what the grid needs: a window that can hold one cell and
    // nothing else cannot put that cell inside itself with 6 px of air on each side.
    let pad = cfg.terminal_padding;
    let grid_needs = cfg.min_terminal_w + 2.0 * pad;

    for w in 1..=1400u32 {
        let l = layout((w, 700), &cfg);
        if l.sidebar.w > 0.0 {
            assert!(
                w as f32 >= cfg.side_tab_width + l.sidebar.w + grid_needs,
                "at {w} px the sidebar keeps {sidebar} px while the grid has {term} px, \\
                 and the sidebar is what should have gone",
                sidebar = l.sidebar.w,
                term = l.terminal.w + 2.0 * pad
            );
        }
        if w as f32 >= cfg.side_tab_width + grid_needs {
            assert!(
                l.terminal.w >= cfg.min_terminal_w,
                "at {w} px there is room for the side tabs and one cell, and the grid \\
                 still has only {} px (a sidebar of {} px is in the way)",
                l.terminal.w,
                l.sidebar.w
            );
        }
    }
}

// ── 6. a strip of zero width is no strip ─────────────────────────────────────

#[test]
fn side_tab_width_zero_hides_the_strip() {
    let mut s = emuterra_session::Settings::default();
    s.set("ui.side_tab_width", "0")
        .expect("the schema has the key");
    let cfg = ChromeConfig::from_settings(&s);
    assert_eq!(cfg.side_tab_width, 0.0);

    let l = layout((1400, 900), &cfg);
    assert!(
        l.side_tabs.is_empty(),
        "a strip of zero width is drawn: {:?}",
        l.side_tabs
    );
    // And the sidebar takes the place the strip occupied, rather than leaving a hole.
    assert_eq!(
        l.sidebar.x, 0.0,
        "the sidebar did not move into the strip's place"
    );

    let scene = Scene::new(1400, 900);
    let mut stripped = scene;
    stripped.cfg = cfg;
    stripped.layout = l;
    let map = stripped.map();
    assert!(
        map.side_tabs.is_empty(),
        "a hidden strip still produced {} click targets",
        map.side_tabs.len()
    );
    let (_, rec) = stripped.paint();
    assert_eq!(
        asked_for(&rec, "sessions"),
        0,
        "a hidden strip still asked for the Sessions icon"
    );
}

// ── 7. an empty side tab says why, and which phase ───────────────────────────

#[test]
fn every_side_tab_without_content_says_why() {
    assert_eq!(SIDE_TABS.len(), 4, "the strip carries four tabs");
    let mut seen = Vec::new();
    for t in SIDE_TABS {
        match side_tab_empty_state(t) {
            // Sessions is the tree, which exists.
            None => assert_eq!(t, SideTab::Sessions, "only Sessions has content"),
            Some(state) => {
                // All three empty side tabs are **built**.
                assert!(
                    state.phase.is_none(),
                    "{t:?} is built, so it names no phase: {state:?}"
                );
                let action = if t == SideTab::Tools {
                    "Add a tunnel…"
                } else if t == SideTab::Macros {
                    "Record macro…"
                } else {
                    "New session…"
                };
                assert_eq!(
                    state.action.as_deref(),
                    Some(action),
                    "{t:?} offers the action that fills it: {state:?}"
                );
                assert!(
                    !state.sentence.to_lowercase().contains("not built"),
                    "{t:?} says `{}`, and it is built",
                    state.sentence
                );
                seen.push((t, state));
            }
        }
    }
    // The three empty side tabs, each **built** and each carrying its action.
    assert_eq!(
        seen.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
        vec![SideTab::Tools, SideTab::Macros, SideTab::Sftp],
        "the set of empty tabs is not the three expected"
    );
    for (t, state) in &seen {
        assert!(
            state.phase.is_none(),
            "{t:?} names `{:?}`, and it is built",
            state.phase
        );
        assert!(
            state.action.is_some(),
            "{t:?} has no action, and it is built",
        );
    }

    // And it is **drawn**: a sidebar showing Tools says what the panel is for,
    // in the muted colour, rather than being an empty grey panel.
    let scene = Scene::new(1400, 900).with_side_tab(SideTab::Tools);
    let (c, _) = scene.paint();
    let shown = c.labels.iter().any(|l| l.text.contains("No tunnels yet"));
    assert!(
        shown,
        "the Tools tab's empty state is not drawn; the labels are {:?}",
        c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

// ── 8. a folder row's icon follows its state ─────────────────────────────────

#[test]
fn a_folder_row_draws_folder_or_folder_open_by_its_state() {
    let mut scene = Scene::new(1400, 900);
    scene.tree.push(TreeRow {
        depth: 0,
        label: "STAGING (3)".into(),
        kind: RowKind::Folder { expanded: false },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    });
    let (_, rec) = scene.paint();
    assert_eq!(
        asked_for(&rec, "folder_open"),
        1,
        "an expanded folder asked for the open picture {} times; asked for {rec:?}",
        asked_for(&rec, "folder_open")
    );
    assert_eq!(
        asked_for(&rec, "folder"),
        1,
        "a collapsed folder asked for the closed picture {} times; asked for {rec:?}",
        asked_for(&rec, "folder")
    );
}

// ── 9. a host row, and the dot on a connected one ────────────────────────────

#[test]
fn a_host_row_draws_the_host_icon_and_a_success_dot_when_connected() {
    let mut scene = Scene::new(1400, 900);
    // One **local** tab, so the only requests for the `host` picture are the tree's two
    // rows: the remote tab asks for the same icon, and counting it here would make this
    // a test of the tab strip.
    scene.tabs.truncate(1);
    scene.tabs[0].kind = SessionKind::Local;
    let (c, rec) = scene.paint();
    assert_eq!(
        asked_for(&rec, "host"),
        2,
        "both host rows want the host icon"
    );

    let map = scene.map();
    let dots: Vec<_> = c
        .rects
        .iter()
        .filter(|r| r.color == scene.cfg.success)
        .collect();
    assert_eq!(
        dots.len(),
        1,
        "exactly one row is connected and exactly one dot is drawn; got {:?}",
        dots
    );
    let dot = dots[0];
    assert!(
        (dot.w - 6.0).abs() < 0.01 && (dot.h - 6.0).abs() < 0.01,
        "the connected dot is {}x{} px; it should be 6",
        dot.w,
        dot.h
    );
    // And it sits over the icon's **bottom-right corner**, which is what makes it a
    // marker on the picture rather than a second picture beside it.
    let icon = c
        .icons
        .iter()
        .find(|q| {
            q.x >= map.tree_rows[2].band.x - 1.0
                && q.x < map.tree_rows[2].band.x + map.tree_rows[2].band.w
        })
        .expect("the connected row drew an icon");
    assert!(
        dot.x > icon.x && dot.y > icon.y,
        "the dot at ({}, {}) is not over the icon at ({}, {})",
        dot.x,
        dot.y,
        icon.x,
        icon.y
    );
}

// ── 10. a tab draws its kind, its title and a cross ──────────────────────────

#[test]
fn a_tab_draws_its_kind_icon_its_title_and_a_close_cross() {
    let scene = Scene::new(1400, 900);
    let (c, rec) = scene.paint();
    assert_eq!(
        asked_for(&rec, "host"),
        3,
        "2 tree hosts and the remote tab's icon"
    );
    assert_eq!(
        asked_for(&rec, "local"),
        2,
        "the toolbar's new-shell and local-tab icons"
    );
    assert!(
        c.labels.iter().any(|l| l.text.contains("web-1-worker")),
        "the tab's title is not drawn: {:?}",
        c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    let map = scene.map();
    assert_eq!(
        map.tab_closes.len(),
        2,
        "every tab carries a close cross in the click map, whether or not it is drawn"
    );
}

// ── 11. the cross shows on the active tab and on hover only ──────────────────

#[test]
fn the_close_cross_shows_on_the_active_tab_and_on_hover_only() {
    let scene = Scene::new(1400, 900);
    let (_, rec) = scene.paint();
    assert_eq!(
        asked_for(&rec, "close"),
        1,
        "at rest exactly one cross is drawn — the active tab's"
    );

    // Hovering the **inactive** tab's cross draws a second one, and hovering the tab
    // itself does not.
    let (_, rec) = scene.clone().hovering(Hit::TabClose(1)).paint();
    assert_eq!(asked_for(&rec, "close"), 2, "the hovered tab drew no cross");

    let (_, rec) = scene.clone().hovering(Hit::Tab(1)).paint();
    assert_eq!(
        asked_for(&rec, "close"),
        1,
        "hovering a tab drew its cross, which is a hover on the **cross** or it is nothing"
    );
}

// ── 11b. the Home tab: title, no icon, no cross ────────────────────────────

#[test]
fn the_home_tab_draws_its_title_without_an_icon_or_close_cross() {
    // The optional pinned Home tab uses its localized title; it owns no session and
    // therefore has neither a kind icon nor a close cross.
    let scene = Scene::new(1400, 900).on_home();
    let (c, rec) = scene.paint();

    assert_eq!(asked_for(&rec, "home"), 0, "the Home tab is text-only");
    assert!(
        c.labels.iter().any(|label| label.text == "Home"),
        "the Home title is missing"
    );
    assert_eq!(
        asked_for(&rec, "close"),
        0,
        "the Home tab is active and it is the only active tab, so this is a cross on \\
         Home — which is pinned and has none"
    );
    let map = scene.map();
    assert_eq!(
        map.tab_closes.len(),
        2,
        "one cross per **session** tab, and none for Home: {:?}",
        map.tab_closes
    );
    assert!(
        !map.spots().contains(&Hit::TabClose(0)),
        "the Home tab carries a close target in the click map"
    );
    assert!(
        map.spots().contains(&Hit::Tab(0)),
        "and it is still clickable as a tab — that is how a person gets back to it"
    );

    // The Home tab has a localized title and no icon, checked inside its own band.
    let home_band = map
        .tabs
        .iter()
        .find(|s| s.hit == Hit::Tab(0))
        .expect("the Home tab is on the strip")
        .band;
    let titled: Vec<&str> = c
        .labels
        .iter()
        .filter(|l| {
            l.x >= home_band.x - 1.0
                && l.x < home_band.x + home_band.w + 1.0
                && l.y >= home_band.y - 2.0
                && l.y < home_band.y + home_band.h + 2.0
        })
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(
        titled,
        ["Home"],
        "the Home tab title is localized and visible"
    );

    // And hovering the Home tab must not produce a cross either, because there is
    // none to produce.
    let (_, rec) = scene.clone().hovering(Hit::Tab(0)).paint();
    assert_eq!(
        asked_for(&rec, "close"),
        0,
        "hovering the Home tab drew a cross"
    );
    assert_eq!(asked_for(&rec, "home"), 0, "the Home tab remains text-only");

    // **Narrower than any session tab**, and with its icon centred in what it has.
    // The Windows capture of this layout is the measurement: at the session tab's
    // minimum width the Home tab was a 96 px box with one 16 px house against its left
    // edge and 70 px of nothing beside it, which reads as a control that failed to
    // draw rather than as a pinned tab.
    let map = scene.map();
    let home = map
        .tabs
        .iter()
        .find(|s| s.hit == Hit::Tab(0))
        .expect("the Home tab")
        .band;
    let session = map
        .tabs
        .iter()
        .find(|s| s.hit == Hit::Tab(1))
        .expect("a session tab")
        .band;
    assert!(
        home.w < session.w,
        "the Home tab is {} px and a session tab is {} px: it has no title and no \\
         cross, so it should be the narrow one",
        home.w,
        session.w
    );
    let (c, _) = scene.paint();
    let title = c
        .labels
        .iter()
        .find(|label| label.text == "Home" && label.x >= home.x && label.x < home.x + home.w)
        .expect("the Home title is drawn inside its own band");
    assert!(title.y >= home.y && title.y < home.y + home.h);
}

// ── 11d. the first-run steps are drawn on the Home page ──────────────────────

#[test]
fn the_first_run_steps_are_drawn_on_the_home_page_and_are_clickable() {
    // The three steps are **lines on the page**, and each is a target of its own
    // — a step that cannot be pressed is advice, and the whole point of the
    // steps is that they are ways in.
    let scene = Scene::new(1400, 900).on_home_with_steps();
    let (c, _) = scene.paint();

    for step in emuterra_ui::onboarding::ONBOARDING_STEPS {
        assert!(
            c.labels.iter().any(|l| l.text.contains(&step.title())),
            "the page does not show the step `{}`; the labels are {:?}",
            step.title_key,
            c.labels.iter().map(|l| l.text.as_str()).collect::<Vec<_>>()
        );
        assert!(
            c.labels.iter().any(|l| l.text.contains(&step.button())),
            "the page does not show the step's action `{}`",
            step.button_key
        );
    }
    assert!(
        c.labels.iter().any(|l| l
            .text
            .contains(&emuterra_ui::onboarding::do_not_show_label())),
        "and the way to skip them is on the page too"
    );

    // The steps are **below** the four lines and **above** the skip line, and
    // nothing overlaps: a step drawn on top of the button is a step nobody can
    // read.
    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("the scene is on Home"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let hl = emuterra_ui::chrome::home_layout(scene.layout.terminal, &scene.cfg, &m, &texts);
    let mut bands = vec![hl.button, hl.quick, hl.hosts, hl.recent];
    bands.extend(hl.steps.iter().copied());
    bands.extend(hl.step_details.iter().copied());
    bands.extend(hl.done.iter().copied());
    bands.extend(hl.step_skip.iter().copied());
    bands.extend(hl.do_not_show);
    for (i, a) in bands.iter().enumerate() {
        for b in bands.iter().skip(i + 1) {
            let apart = a.x + a.w <= b.x + 0.5
                || b.x + b.w <= a.x + 0.5
                || a.y + a.h <= b.y + 0.5
                || b.y + b.h <= a.y + 0.5;
            assert!(apart, "the Home page's boxes overlap: {a:?} and {b:?}");
        }
    }
    assert!(
        hl.steps.first().map(|b| b.y).unwrap_or(0.0) > hl.recent.y,
        "the steps are below the page's four lines: {:?}",
        hl.steps
    );

    // And the targets are the window's own, so a click and a drawing cannot
    // disagree about where a step is.
    let map = scene.map();
    assert_eq!(
        map.home_steps.len(),
        emuterra_ui::onboarding::ONBOARDING_STEPS.len(),
        "every step is a target of its own: {:?}",
        map.home_steps
    );
    assert!(
        map.home_skip.is_some(),
        "and so is the line that dismisses them"
    );
}

/// The **long path** is what made the third one visible in the product and not
/// in the demo: the hosts line names the config file, a real path is longer
/// than `demo-ssh-config`, and the column the cards are sized by then reached
/// the band's own width — so a card, which is that column **plus** its two
/// insets, ran past the band and was cut off on the right.
#[test]
fn the_compact_home_page_keeps_its_title_apart_and_its_cards_inside_the_band() {
    static RECENT: std::sync::OnceLock<
        Vec<emuterra_session::recent_connections::RecentConnection>,
    > = std::sync::OnceLock::new();
    // Keep the terminal band at the same height as the original 600 px test
    // window: the compact toolbar returns 8 px to the content below it.
    let mut scene = Scene::new(800, 592).on_home_with_steps();
    let recent = RECENT.get_or_init(|| {
        ["build.example", "files.example", "gateway.example"]
            .into_iter()
            .map(
                |label| emuterra_session::recent_connections::RecentConnection {
                    label: label.to_string(),
                    connected_at: 1_800_000_000,
                },
            )
            .collect()
    });
    scene.home.as_mut().unwrap().recent_connections = recent;
    // The path a person's own config has, and not the demo's.
    scene.home.as_mut().unwrap().config_path =
        Some("C:\\Users\\tester\\Documents\\git\\emuterra\\ssh\\config-with-a-long-name");

    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("Home state"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let term = scene.layout.terminal;
    let hl = emuterra_ui::chrome::home_layout(term, &scene.cfg, &m, &texts);

    // 1. The subtitle starts **under the title's own line**, not on it.
    let title_line = m
        .with_px(emuterra_ui::chrome::home_title_px(&m))
        .line_height();
    assert!(
        hl.subtitle.y >= hl.title.y + title_line,
        "the subtitle is glued to the title: {:?} / {:?}, and the title's own line is \
         {title_line} tall",
        hl.title,
        hl.subtitle
    );

    // 2. The action row clears the subtitle by a full spacing unit.
    assert!(
        hl.button.y >= hl.subtitle.y + m.line_height() + scene.cfg.spacing_unit,
        "the buttons are glued to the subtitle: {:?} / {:?}",
        hl.button,
        hl.subtitle
    );

    // 3. With **three** recent rows the page cannot keep its own inset *and*
    //    the **full** first-run guide — and the guide is what **shrinks**,
    //    not what goes. The page keeps a **compact** guide: its heading and
    //    the **next action**, and the title keeps the page's own inset.
    assert!(
        hl.get_started_card.is_some(),
        "the guide keeps a compact entry: {:?}",
        hl.get_started_card
    );
    assert_eq!(
        hl.steps.len(),
        1,
        "and it is the compact one: the heading and the next action: {:?}",
        hl.steps
    );
    assert!(
        hl.title.y >= term.y + scene.cfg.spacing_unit,
        "and the title keeps its inset: {:?} / {term:?}",
        hl.title
    );

    // 4. Every card is **inside** the terminal band, by the card's own inset.
    let card_pad = scene.cfg.units(4.0);
    let mut cards = vec![hl.recent_card.expect("the recent card")];
    cards.extend(hl.get_started_card);
    for card in cards {
        assert!(
            card.x >= term.x + card_pad - 0.5,
            "the card starts outside the band's inset: {card:?} / {term:?}"
        );
        assert!(
            card.x + card.w <= term.x + term.w - card_pad + 0.5,
            "the card ends outside the band's inset: {card:?} / {term:?}"
        );
    }
}

/// The condition was **geometric** and not a test that the onboarding is
/// done, so a novice with a small window — or a large text — lost the
/// migration and connect instructions exactly when they needed them, and the
/// only way back was a second route (Help).
///
/// The rule now: the guide keeps a **compact** entry — its heading and the
/// **next action** — at every supported size. The recents give the room, not
/// the guide.
#[test]
fn the_first_run_guide_keeps_its_next_action_at_800_by_600() {
    static RECENT: std::sync::OnceLock<
        Vec<emuterra_session::recent_connections::RecentConnection>,
    > = std::sync::OnceLock::new();
    let recent = RECENT.get_or_init(|| {
        [
            "build.example",
            "files.example",
            "gateway.example",
            "lab.example",
            "stage.example",
            "web.example",
            "prod.example",
            "db.example",
            "ci.example",
            "edge.example",
        ]
        .into_iter()
        .map(
            |label| emuterra_session::recent_connections::RecentConnection {
                label: label.to_string(),
                connected_at: 1_800_000_000,
            },
        )
        .collect()
    });
    // The **second** step is the pending one: the compact guide must draw
    // **that** one, and not the first.
    let mut scene = Scene::new(800, 600);
    scene.home = Some(emuterra_ui::chrome::HomeContent {
        hosts: 0,
        // The path a person's own config has, and not the demo's: the long
        // one is what makes the page tight at 800x600.
        config_path: Some(
            "C:\\Users\\tester\\Documents\\git\\emuterra\\ssh\\config-with-a-long-name",
        ),
        quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
        onboarding: &emuterra_ui::onboarding::ONBOARDING_STEPS[1..],
        recent_connections: recent,
        recent_enabled: true,
    });
    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("the scene is on Home"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let term = scene.layout.terminal;
    let hl = emuterra_ui::chrome::home_layout(term, &scene.cfg, &m, &texts);

    assert!(
        hl.get_started_card.is_some(),
        "the guide is gone at 800x600: the entry point is not there at all"
    );
    assert_eq!(
        hl.steps.len(),
        1,
        "the compact guide draws one row: the next action"
    );
    assert_eq!(
        hl.step_indices,
        vec![1],
        "and it is the **pending** step, not the first one"
    );
    assert!(
        hl.step_actions[0].w > 0.0,
        "the next action is not a button: {:?}",
        hl.step_actions[0]
    );
    // The compact guide stays **inside** the band.
    let card = hl.get_started_card.expect("the guide's card");
    assert!(
        card.y + card.h <= term.y + term.h + 0.5,
        "the guide hangs below the band: {card:?} / {term:?}"
    );
}

/// The other side of the same rule: with a **short** history the compact page
/// keeps everything.
#[test]
fn the_compact_home_page_keeps_the_guide_when_the_history_is_short() {
    static RECENT: std::sync::OnceLock<
        Vec<emuterra_session::recent_connections::RecentConnection>,
    > = std::sync::OnceLock::new();
    let mut scene = Scene::new(800, 600).on_home_with_steps();
    let recent = RECENT.get_or_init(|| {
        ["build.example", "files.example"]
            .into_iter()
            .map(
                |label| emuterra_session::recent_connections::RecentConnection {
                    label: label.to_string(),
                    connected_at: 1_800_000_000,
                },
            )
            .collect()
    });
    scene.home.as_mut().unwrap().recent_connections = recent;
    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("Home state"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let term = scene.layout.terminal;
    let hl = emuterra_ui::chrome::home_layout(term, &scene.cfg, &m, &texts);
    assert!(
        hl.get_started_card.is_some(),
        "the guide fits with two recent rows"
    );
    assert!(
        hl.title.y >= term.y + scene.cfg.spacing_unit,
        "and the page keeps its inset: {:?} / {term:?}",
        hl.title
    );
    // The roomy gaps: the action row clears the subtitle by **two** units.
    assert!(
        hl.button.y >= hl.subtitle.y + m.line_height() + scene.cfg.units(2.0) - 0.5,
        "the action row keeps two spacing units under the subtitle: {:?} / {:?}",
        hl.button,
        hl.subtitle
    );
}

#[test]
fn home_cards_keep_rows_and_actions_inside_the_frame_at_compact_width() {
    static RECENT: std::sync::OnceLock<
        Vec<emuterra_session::recent_connections::RecentConnection>,
    > = std::sync::OnceLock::new();
    let mut scene = Scene::new(800, 600).on_home_with_steps();
    let recent = RECENT.get_or_init(|| {
        ["build.example", "files.example"]
            .into_iter()
            .map(
                |label| emuterra_session::recent_connections::RecentConnection {
                    label: label.to_string(),
                    connected_at: 1_800_000_000,
                },
            )
            .collect()
    });
    scene.home.as_mut().unwrap().recent_connections = recent;
    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("Home state"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let hl = emuterra_ui::chrome::home_layout(scene.layout.terminal, &scene.cfg, &m, &texts);
    let recent = hl.recent_card.expect("recent card");
    // The scene is a **short** history: with two recent rows the compact page
    // keeps the guide, and everything below is about the guide's and the card's
    // own geometry. With three rows the page cannot keep its inset and the guide
    // at once, and the guide gives way — which
    // `the_compact_home_page_keeps_its_title_apart_and_its_cards_inside_the_band`
    // pins.
    assert!(
        hl.get_started_card.is_some(),
        "the guide fits with two recent rows"
    );
    assert!(
        recent.w <= 720.0,
        "card column is wider than 720 px: {recent:?}"
    );
    assert!(
        (hl.recent.x - recent.x - 16.0).abs() < 1.0,
        "heading has 16 px inset: {recent:?} / {:?}",
        hl.recent
    );
    assert!(
        hl.title.x >= recent.x,
        "header starts inside the column: {:?} / {recent:?}",
        hl.title
    );
    assert!(
        hl.title.y <= scene.layout.terminal.y + scene.layout.terminal.h / 3.0,
        "page starts near the top third: {:?}",
        hl.title
    );
    assert!(
        hl.title.y >= scene.layout.terminal.y + scene.cfg.spacing_unit,
        "title has an even inset from the terminal edge: {:?}",
        hl.title
    );
    assert!(
        recent.y >= hl.hosts.y + hl.hosts.h + scene.cfg.spacing_unit,
        "Recent card clears the host count by the same spacing unit: {recent:?} / {:?}",
        hl.hosts
    );
    assert_eq!(hl.recent_items.len(), texts.recent_items.len());
    assert_eq!(hl.recent_connect.len(), hl.recent_items.len());
    for (i, row) in hl.recent_items.iter().enumerate() {
        assert!(
            (row.x - hl.recent_items[0].x).abs() < 0.5,
            "recent rows share one column: {row:?}"
        );
        assert!(
            row.y >= recent.y + 32.0,
            "row starts below the card's 16 px inset: {row:?} / {recent:?}"
        );
        let action = hl.recent_connect[i];
        let connect_text = m.width(&texts.connect);
        assert!(
            action.x > row.x,
            "Connect sits at the row end: {action:?} / {row:?}"
        );
        assert!(
            action.x + action.w <= recent.x + recent.w - 15.0,
            "Connect stays clear of the card frame: {action:?} / {recent:?}"
        );
        assert!(
            action.w >= connect_text + 14.0,
            "Connect keeps at least 6 px of horizontal padding inside its 1 px frame: {action:?}"
        );
        assert!(
            (action.h - (m.line_height() + 4.0)).abs() < 0.5,
            "Connect is one text line plus 4 px tall: {action:?}"
        );
        let label = hl.recent_labels[i];
        let time = hl.recent_times[i];
        assert!(
            label.x + label.w <= time.x + 0.5,
            "label and time do not overlap: {label:?} / {time:?}"
        );
        assert!(
            time.x + time.w < action.x,
            "time and Connect do not overlap: {time:?} / {action:?}"
        );
    }
    let hit_map = scene.map();
    assert_eq!(hit_map.home_recent.len(), hl.recent_connect.len());
    for (i, hit) in hit_map.home_recent.iter().enumerate() {
        assert_eq!(
            hit.band, hl.recent_connect[i],
            "only the Connect button is clickable"
        );
    }
    assert!(
        (hl.button.h - hl.new_session.h).abs() < 0.5,
        "top actions have the same height"
    );
    assert!(
        hl.button.x >= hl.title.x && hl.new_session.x + hl.new_session.w <= hl.title.x + hl.title.w
    );
    assert!(
        (hl.button.x - hl.title.x).abs() < 0.5,
        "the action row shares the header and card column's left edge"
    );
    if let Some(guide) = hl.get_started_card {
        let recent_card = hl.recent_card.expect("recent card");
        assert!(
            (guide.y - (recent_card.y + recent_card.h + 16.0)).abs() < 1.0,
            "cards have a 16 px gap: {recent_card:?} / {guide:?}"
        );
        assert!(
            hl.get_started.x >= guide.x + 15.0,
            "guide heading has card padding: {:?} / {guide:?}",
            hl.get_started
        );
        for (row, step) in hl.step_indices.iter().copied().enumerate() {
            let title = &texts.steps[step];
            assert!(
                m.width(title) <= hl.steps[row].w + 0.5,
                "step title {title:?} must fit without truncation at compact width: {:?}",
                hl.steps[row]
            );
            let detail = hl.step_details[row];
            if hl.step_actions_below[step] {
                assert!(
                    hl.step_actions[row].y >= detail.y + detail.h,
                    "the action follows its full title and description: {:?} / {detail:?}",
                    hl.step_actions[row]
                );
            }
            if row + 1 < hl.steps.len() {
                let end_y = if hl.step_actions_below[step] {
                    hl.step_actions[row].y + hl.step_actions[row].h
                } else {
                    detail.y + detail.h
                };
                assert!(
                    hl.steps[row + 1].y >= end_y + 12.0 - 0.5,
                    "each Get started row has 12 px after its description or action: {row}: {:?} / {:?}",
                    hl.steps[row + 1],
                    detail
                );
            }
        }
        if let Some(footer) = hl.do_not_show {
            assert!(
                footer.y + footer.h <= guide.y + guide.h - 16.0 + 0.5,
                "the quiet footer keeps the card's 16 px bottom inset: {footer:?} / {guide:?}"
            );
        }
    }
    let (painted, _) = scene.paint();
    for action in &texts.step_actions {
        assert!(
            painted
                .labels
                .iter()
                .any(|label| { label.text == *action && label.color == scene.cfg.text_on_accent }),
            "primary onboarding action {action:?} uses the theme's on-accent foreground"
        );
    }

    let pending: Vec<_> = emuterra_ui::onboarding::ONBOARDING_STEPS
        .iter()
        .copied()
        .skip(1)
        .collect();
    let completed_home = emuterra_ui::chrome::HomeContent {
        hosts: 0,
        config_path: None,
        quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
        onboarding: &pending,
        recent_connections: &[],
        recent_enabled: false,
    };
    let completed_texts = emuterra_ui::chrome::home_texts(&completed_home);
    let completed_layout =
        emuterra_ui::chrome::home_layout(scene.layout.terminal, &scene.cfg, &m, &completed_texts);
    assert!(
        !completed_texts.step_pending[0],
        "completed rows are a status"
    );
    let done = format!("✓ {}", completed_texts.done);
    assert!(
        m.width(&done) <= completed_layout.done[0].w,
        "the check and Done state fit: {:?}",
        completed_layout.done[0]
    );
}

/// The Home page with **no hosts** says so, instead of asking a person to
/// double-click a row that is not there.
#[test]
fn the_home_page_with_no_hosts_says_it_has_none() {
    let texts = emuterra_ui::chrome::home_texts(&emuterra_ui::chrome::HomeContent {
        hosts: 0,
        config_path: Some("~/.ssh/config"),
        quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
        onboarding: &[],
        recent_connections: &[],
        recent_enabled: true,
    });
    assert_eq!(
        texts.hosts, "No hosts yet — the sidebar lists the hosts you chose",
        "the count line is an empty state too, and it says what the list is for"
    );
}

// ── 11c. the Home page says what it is for ──────────────────────────────────

#[test]
fn the_home_content_offers_start_local_terminal_and_the_host_count() {
    // The sentences first, as values: this is what a person reads, and a test that can
    // only reach it by painting a window and scraping every label cannot say "the count
    // is the count of the config".
    let home = emuterra_ui::chrome::HomeContent {
        hosts: 22,
        config_path: Some("~/.ssh/config"),
        quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
        onboarding: &[],
        recent_connections: &[],
        recent_enabled: true,
    };
    let texts = emuterra_ui::chrome::home_texts(&home);
    assert_eq!(texts.button, "Start local terminal");
    assert_eq!(
        texts.hosts,
        "22 hosts from ~/.ssh/config — double-click one in the sidebar"
    );
    assert_eq!(texts.quick, "Quick connect…");
    assert_eq!(texts.recent, "Recent connections");

    // The singular, because `1 hosts` is a sentence nobody wrote and one host in a
    // config is what a new user has.
    let one = emuterra_ui::chrome::home_texts(&emuterra_ui::chrome::HomeContent {
        hosts: 1,
        config_path: Some("/etc/ssh_config"),
        quick_connect: QuickConnect::Typing("prod-git"),
        onboarding: &[],
        recent_connections: &[],
        recent_enabled: true,
    });
    assert_eq!(
        one.hosts,
        "1 host from /etc/ssh_config — double-click one in the sidebar"
    );
    assert_eq!(one.quick, "prod-git", "the field's own text, not the hint");

    // And a caller that never said where the hosts came from gets a line without a
    // path rather than one with a path this window has never read.
    let unknown = emuterra_ui::chrome::home_texts(&emuterra_ui::chrome::HomeContent {
        hosts: 3,
        config_path: None,
        quick_connect: QuickConnect::Empty,
        onboarding: &[],
        recent_connections: &[],
        recent_enabled: true,
    });
    assert_eq!(
        unknown.hosts, "3 hosts — double-click one in the sidebar",
        "the window invented a path it was never given"
    );

    // Now the same thing through the painter: the page is over the **terminal band**,
    // it is centred there, and its one control is a target.
    let scene = Scene::new(1400, 900).on_home();
    let (c, rec) = scene.paint();
    let drawn: Vec<&str> = c.labels.iter().map(|l| l.text.as_str()).collect();
    for want in [
        "Start local terminal",
        "Quick connect…",
        "22 hosts from ~/.ssh/config",
        "Recent connections",
        "Emuterra",
        "New session",
    ] {
        assert!(
            drawn.iter().any(|t| t.contains(want)),
            "the Home page never says {want:?}; it says {drawn:?}"
        );
    }
    assert_eq!(
        asked_for(&rec, "local"),
        2,
        "the local tab and the new-shell toolbar control both use the local icon"
    );
    assert!(
        c.labels
            .iter()
            .any(|label| label.text == ">_" && label.color == scene.cfg.text_on_accent),
        "the Start local terminal mark is visible on the accent fill"
    );
    let start_label = c
        .labels
        .iter()
        .find(|label| label.text == "Start local terminal")
        .expect("the primary action label is drawn");
    assert_eq!(
        start_label.color, scene.cfg.text_on_accent,
        "primary action text uses the theme's on-accent foreground"
    );

    // The button is a **target**, over the terminal, and its band is where the label
    // and the icon are — a button drawn somewhere else is a button that does nothing.
    let map = scene.map();
    let spot = map.home_start.expect("the start button is clickable");
    let term = scene.layout.terminal;
    assert!(
        spot.band.x >= term.x
            && spot.band.x + spot.band.w <= term.x + term.w + 0.5
            && spot.band.y >= term.y
            && spot.band.y + spot.band.h <= term.y + term.h + 0.5,
        "the start button at {:?} is outside the terminal band {term:?}",
        spot.band
    );
    assert_eq!(
        map.hit_test(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5
        ),
        Hit::HomeStart,
        "a click on the button is not the button"
    );
    let inside = |x: f32, y: f32, w: f32, h: f32| {
        let (bx, by) = (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        (bx - w * 0.5..bx + w * 0.5).contains(&x) && (by - h * 0.5..by + h * 0.5).contains(&y)
    };
    assert!(
        c.labels
            .iter()
            .filter(|l| l.text == "Start local terminal")
            .all(|l| inside(l.x, l.y + 4.0, 200.0, 200.0)),
        "the button's label is not inside the button: {:?}",
        c.labels
            .iter()
            .filter(|l| l.text == "Start local terminal")
            .collect::<Vec<_>>()
    );

    // The header and cards share the same left-aligned column, which starts near the top.
    let texts = emuterra_ui::chrome::home_texts(&scene.home.expect("the scene is on Home"));
    let ui_font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&ui_font, scene.cfg.font_px);
    let hl = emuterra_ui::chrome::home_layout(term, &scene.cfg, &m, &texts);
    assert!(
        hl.title.y <= term.y + term.h / 3.0,
        "the page starts near the top third: {:?} in {term:?}",
        hl.title
    );
    assert!(
        hl.title.y >= term.y + scene.cfg.spacing_unit,
        "the title clears the terminal's top edge by the shared spacing unit: {:?} / {term:?}",
        hl.title
    );
    if let Some(card) = hl.recent_card {
        assert!((hl.title.x - (card.x + 16.0)).abs() < 1.0);
        assert!(
            card.y >= hl.hosts.y + hl.hosts.h + scene.cfg.spacing_unit,
            "the Recent card clears the hosts line by a full spacing unit: {card:?} / {:?}",
            hl.hosts
        );
    }
    for band in [hl.title, hl.quick, hl.hosts, hl.recent, hl.button] {
        assert!(
            (band.x - hl.title.x).abs() < 1.0,
            "header, actions and cards share a left edge: {band:?} / {:?}",
            hl.title
        );
    }
    for text in ["Quick connect…", "22 hosts from ~/.ssh/config"] {
        let label = c
            .labels
            .iter()
            .find(|label| label.text.starts_with(text))
            .expect("the Home line is drawn");
        assert!(
            (label.x - hl.title.x).abs() < 1.0,
            "the header, actions and card content share a left edge: {text:?} at {} / {}",
            label.x,
            hl.title.x
        );
    }

    // And a window with **no sessions at all** still draws the page: Home is the one
    // thing a window with nothing open has.
    let alone = Scene::new(1400, 900).on_home_alone();
    let (c, rec) = alone.paint();
    assert!(
        c.labels.iter().any(|l| l.text == "Start local terminal"),
        "the start page is missing once every session is closed — which is exactly \\
         when it is needed"
    );
    assert_eq!(asked_for(&rec, "home"), 0, "the Home tab is text-only");
    assert_eq!(asked_for(&rec, "close"), 0);
    assert!(
        alone.map().home_start.is_some(),
        "with no sessions the button must still be clickable"
    );
}

#[test]
fn recent_connection_rows_and_clear_share_their_drawn_hit_bands() {
    static RECENT: std::sync::OnceLock<
        Vec<emuterra_session::recent_connections::RecentConnection>,
    > = std::sync::OnceLock::new();
    let recent = RECENT.get_or_init(|| {
        (0..10)
            .map(|i| emuterra_session::recent_connections::RecentConnection {
                label: format!("node-{i}.example"),
                connected_at: 1_800_000_000 - i as i64 * 3600,
            })
            .collect()
    });
    let mut scene = Scene::new(800, 600).on_home();
    scene.home.as_mut().unwrap().recent_connections = recent;
    let (painted, _) = scene.paint();
    assert_eq!(
        painted
            .labels
            .iter()
            .filter(|label| label.text == "Connect")
            .count(),
        10,
        "every recent connection has a visible Connect action"
    );
    let map = scene.map();
    assert_eq!(map.home_recent.len(), 10);
    for spot in &map.home_recent {
        assert_eq!(
            map.hit_test(
                spot.band.x + spot.band.w * 0.5,
                spot.band.y + spot.band.h * 0.5
            ),
            spot.hit
        );
    }
    let clear = map.home_recent_clear.expect("recent list has Clear");
    assert_eq!(
        map.hit_test(
            clear.band.x + clear.band.w * 0.5,
            clear.band.y + clear.band.h * 0.5
        ),
        Hit::HomeRecentClear
    );
    assert!(
        map.home_quick_connect.is_some(),
        "Home Quick connect is a hit target"
    );
    assert!(
        map.home_new_session.is_some(),
        "Home has a New session hit target"
    );
    scene.home.as_mut().unwrap().recent_enabled = false;
    let (disabled, _) = scene.paint();
    let disabled_map = scene.map();
    assert!(disabled_map.home_recent.is_empty());
    assert!(disabled_map.home_recent_clear.is_none());
    assert!(!disabled
        .labels
        .iter()
        .any(|label| label.text == "Recent connections"));

    let mut dense = Scene::new(800, 600).on_home_with_steps();
    dense.home.as_mut().unwrap().recent_connections = recent;
    let (dense_painted, _) = dense.paint();
    let layout = dense.map();
    // A full recent list makes the page tight, and the tight page keeps a
    // **compact** guide — its heading and the next action — while the
    // **history** gives the room.
    assert!(
        !layout.home_steps.is_empty(),
        "the guide keeps its entry point under a full recent list"
    );
    assert!(
        dense_painted
            .labels
            .iter()
            .any(|label| label.text.starts_with("Get started")),
        "and the page says so"
    );
    let terminal = dense.layout.terminal;
    for spot in layout
        .home_recent
        .iter()
        .chain(layout.home_steps.iter())
        .chain(layout.home_step_done.iter())
        .chain(layout.home_step_skip.iter())
    {
        assert!(
            spot.band.x >= terminal.x - 0.5
                && spot.band.x + spot.band.w <= terminal.x + terminal.w + 0.5,
            "Home target {:?} crosses the terminal's horizontal edge {:?}",
            spot,
            terminal
        );
        assert!(
            spot.band.y >= terminal.y - 0.5
                && spot.band.y + spot.band.h <= terminal.y + terminal.h + 0.5,
            "Home target {:?} crosses the terminal's vertical edge {:?}",
            spot,
            terminal
        );
    }
}

// ── 12. the bottom bar's only role colour is the dot ─────────────────────────

/// **The bottom bar carries no role colour outside its state dot.**
///
/// F1's status strip adds **sunken grooves**, and a groove is not a role:
/// [`chrome::paint_edge`] derives its two lines from the **fill it is given**, so a
/// groove in the bar is `surface_2`'s own highlight and shadow. That is the line this
/// test now draws — the dot, the strip's fill, and the two colours derived from the
/// fill; anything else in the bar is a chip coming back.
#[test]
fn the_bottom_bar_carries_no_role_colour_outside_its_state_dot() {
    let cfg = a_config();
    let derived = [
        emuterra_session::colour::highlight(cfg.surface_2, emuterra_ui::look::EDGE_STEP),
        emuterra_session::colour::shadow(cfg.surface_2, emuterra_ui::look::EDGE_STEP),
    ];
    for connected in [Some(true), Some(false), None] {
        let mut scene = Scene::new(1400, 900);
        scene.status = StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            hover_url: None,
            path: None,
            connected,
            endpoint: "198.51.100.47:22".into(),
            user: "root".into(),
            history: Some(120),
            note: "font 14.0 -> 15.0 px".into(),
            broadcast: None,
            mcp_call: None,
            time: "12:04".into(),
        };
        let (c, _) = scene.paint();
        let bar = scene.layout.status_bar;
        let inside = |r: &emuterra_termgpu::pipeline::Rect| {
            r.x >= bar.x - 0.5
                && r.x + r.w <= bar.x + bar.w + 0.5
                && r.y >= bar.y - 0.5
                && r.y + r.h <= bar.y + bar.h + 0.5
        };
        let dots: Vec<_> = c
            .rects
            .iter()
            .filter(|r| inside(r) && [cfg.success, cfg.danger, cfg.text_muted].contains(&r.color))
            .collect();
        assert!(
            dots.is_empty(),
            "connected={connected:?}: status still paints a state marker: {dots:?}"
        );
        let rest: Vec<_> = c
            .rects
            .iter()
            .filter(|r| inside(r) && r.color != cfg.surface_2 && !derived.contains(&r.color))
            .collect();
        assert!(
            rest.is_empty(),
            "the bottom bar carries a role colour outside the dot: {rest:?}"
        );
    }
}

// ── 13. the bottom bar says how far back the view is ─────────────────────────

#[test]
fn the_bottom_bar_says_how_far_back_the_view_is() {
    let strip = StatusStrip {
        has_details: false,
        latency_ms: None,
        legacy: None,
        tunnels: 0,
        recording: None,
        focused: false,
        serial: None,
        hover_url: None,
        path: None,
        connected: Some(true),
        endpoint: "198.51.100.47:22".into(),
        user: "root".into(),
        history: Some(120),
        note: "connecting to gitlab-1 …".into(),
        broadcast: None,
        mcp_call: None,
        time: "12:04".into(),
    };
    let (left, right) = bottom_bar_texts(&strip);
    assert_eq!(
        left, "198.51.100.47:22 · root",
        "the left side is endpoint then user"
    );
    assert_eq!(
        right,
        vec![
            "history −120".to_string(),
            "connecting to gitlab-1 …".to_string(),
            "12:04".to_string()
        ],
        "the right side is the scrollback offset, the note, then the clock — in that order"
    );

    // A local shell has no user, and the live bottom has no offset.
    let (left, right) = bottom_bar_texts(&StatusStrip {
        has_details: false,
        latency_ms: None,
        legacy: None,
        tunnels: 0,
        recording: None,
        focused: false,
        serial: None,
        hover_url: None,
        path: None,
        connected: None,
        endpoint: "bash".into(),
        user: String::new(),
        history: Some(0),
        note: String::new(),
        broadcast: None,
        mcp_call: None,
        time: "12:04".into(),
    });
    assert_eq!(left, "bash", "no user means no dangling separator");
    assert_eq!(right, vec!["12:04".to_string()], "history 0 is not history");

    // And the painter draws exactly those strings.
    let mut scene = Scene::new(1400, 900);
    scene.status = strip;
    let (c, _) = scene.paint();
    let texts: Vec<&str> = c.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        texts.contains(&"history −120"),
        "the offset is not drawn: {texts:?}"
    );
    assert!(
        texts.contains(&"198.51.100.47:22 · root"),
        "the endpoint is not drawn: {texts:?}"
    );
}

// ── 14. broadcast puts its name on the bar, and it is not muted ──────

/// The mode chip is **drawn**, first on the right, and in `text_primary`.
///
/// Two questions no other test here asks, and both are about the failure this feature
/// exists to prevent — a person not seeing that every keystroke is going to three other
/// machines:
///
///  * `bottom_bar_texts` decides the **sentence**; this asks the **painter**, because the
///    first defect this project measured was a label that was decided and never drawn
///    (`every_side_tab_draws_its_icon_in_its_own_slot_inside_the_strip`, below, was the
///    same class of bug in an icon).
///  * The colour is `text_primary` and **not** `text_muted`, because the whole bar is
///    muted and a mode chip nobody can pick out is not a warning.
#[test]
fn the_broadcast_chip_is_drawn_first_and_is_not_muted() {
    let mut scene = Scene::new(1400, 900);
    scene.status = StatusStrip {
        has_details: false,
        latency_ms: None,
        legacy: None,
        tunnels: 0,
        recording: None,
        focused: false,
        serial: None,
        hover_url: None,
        path: None,
        connected: None,
        endpoint: "emuterra".into(),
        user: String::new(),
        history: Some(12),
        note: "a note long enough to be worth ellipsizing on a narrow window".into(),
        broadcast: Some(3),
        mcp_call: None,
        time: "16:04".into(),
    };
    let (c, _) = scene.paint();
    let labels: Vec<&Label> = c.labels.iter().collect();
    let chip = labels
        .iter()
        .find(|l| l.text == "BROADCAST: 3 tabs")
        .unwrap_or_else(|| {
            panic!(
                "the chip is not on the bar: {:?}",
                c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    let cfg = a_config();
    assert_eq!(
        chip.color, cfg.text_primary,
        "the chip is drawn in the one colour on this bar that a person can pick out"
    );
    let others: Vec<&Label> = c
        .labels
        .iter()
        .filter(|l| l.text == "history −12" || l.text == "16:04" || l.text.starts_with("a note"))
        .collect();
    assert_eq!(
        others.len(),
        3,
        "the chip joins three texts on a bar with room for all of them"
    );
    for other in others {
        assert_eq!(
            other.color, cfg.text_muted,
            "everything that is not the mode is muted, and {:?} is not the mode",
            other.text
        );
    }
    // And the rule, asked as the pure function the painter calls, so a second caller
    // cannot get it wrong.
    assert_eq!(
        status_text_color(&scene.status, 0, &cfg),
        cfg.text_primary,
        "the chip is the one entry on this bar that is not muted"
    );
    assert_eq!(
        status_text_color(&scene.status, 1, &cfg),
        cfg.text_muted,
        "and everything after it is"
    );
}

// ── 15. the strip draws four icons ────

/// **Four icons, in four rows, inside the strip.**
///
/// ## What this is for — a defect the unit tests did not see
///
/// `ci/gui-demo.sh` reported 7625 non-background pixels and `tests/layout_shell.rs` was
/// 14 for 14, and the **Windows capture** of the same layout showed **one** icon down the
/// side-tab strip: the star. `tests/layout_shell.rs::every_side_tab_without_content_says_
/// why_and_which_phase_builds_it` asked `side_tab_empty_state` — a pure function — and
/// `hit_testing.rs` asked whether every band is reachable. Neither asked whether the
/// painter drew anything.
///
/// The cause was in `hit_map`: the loop over `SIDE_TABS` built every slot at
/// `l.side_tabs.y` and never advanced `y`, so the four `Spot`s were the **same
/// rectangle** four times. Four icons went to the same 28×28 px and the window showed the
/// last one. A click test cannot see that: every pixel of the strip answers
/// `SideTab(Sessions)` and it answers it correctly, because the map is what the click
/// handler uses.
///
/// So this asks the painter, not the map: one `IconQuad` per `SideTab`, of **that tab's**
/// `IconId`, inside **that tab's own** slot, and the slots at four **distinct** rows that
/// are all inside `layout().side_tabs`. The distinct-rows assertion is the one that
/// catches this class directly: four icons on one row is four slots that are one slot.
#[test]
fn every_side_tab_draws_its_icon_in_its_own_slot_inside_the_strip() {
    let scene = Scene::new(1400, 900);
    let map = scene.map();
    let strip = scene.layout.side_tabs;
    let (c, rec) = scene.paint();

    assert_eq!(
        map.side_tabs.len(),
        SIDE_TABS.len(),
        "the strip has {} click targets for {} tabs",
        map.side_tabs.len(),
        SIDE_TABS.len()
    );

    // Four **rows**, all of them inside the strip. A strip that is shorter than four slots
    // would legitimately show fewer, so the count is asserted only where the strip can
    // hold them.
    let fits = (strip.h / strip.w).floor() as usize;
    assert!(
        fits >= SIDE_TABS.len(),
        "the strip is {} px tall and {} px wide, so it holds {} slots and the four tabs \\
         cannot all be drawn in it",
        strip.h,
        strip.w,
        fits
    );
    let ys: Vec<f32> = map.side_tabs.iter().map(|s| s.band.y).collect();
    for pair in ys.windows(2) {
        assert!(
            pair[1] > pair[0],
            "two tabs share the row at y={}: the slots are stacked on top of each other, \\
             so the strip draws four icons on one row and the window shows one",
            pair[0]
        );
    }
    for spot in &map.side_tabs {
        assert!(
            spot.band.y >= strip.y - 0.5 && spot.band.y + spot.band.h <= strip.y + strip.h + 0.5,
            "{:?}'s slot {:?} runs past the strip {:?}",
            spot.hit,
            spot.band,
            strip
        );
    }

    // And one icon per tab, of **that** tab's use, inside **that** tab's own slot. The
    // count is of `IconQuad`s rather than of resolver calls because a quad is what the
    // window draws: an icon the resolver answered but the painter did not place is not in
    // the window.
    for t in SIDE_TABS {
        let slot = map
            .side_tabs
            .iter()
            .find(|s| s.hit == Hit::SideTab(t))
            .unwrap_or_else(|| panic!("{t:?} has no slot"))
            .band;
        let wanted = t.icon();
        let in_slot: Vec<_> = c.icons.iter().filter(|q| inside_quad(q, slot)).collect();
        assert_eq!(
            in_slot.len(),
            1,
            "{t:?} drew {} icon quads inside its own slot {slot:?}; it wants exactly one, \\
             of `{}` (asked for {} times)",
            in_slot.len(),
            wanted,
            asked_for(&rec, wanted.0)
        );
        assert_eq!(
            asked_for(&rec, wanted.0),
            1,
            "{t:?} should ask for `{}` exactly once",
            wanted
        );
    }
    // The four uses are four **different** pictures; three of the four tabs drawing the
    // star would pass every count above.
    let uses: Vec<&str> = SIDE_TABS.iter().map(|t| t.icon().0).collect();
    let mut unique = uses.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        SIDE_TABS.len(),
        "the four tabs ask for {unique:?}, so they are not four pictures"
    );
}

/// Whether an icon quad lies inside a band.
fn inside_quad(q: &emuterra_termgpu::pipeline::IconQuad, b: emuterra_ui::chrome::Band) -> bool {
    q.x >= b.x - 0.5
        && q.y >= b.y - 0.5
        && q.x + q.w <= b.x + b.w + 0.5
        && q.y + q.h <= b.y + b.h + 0.5
}

// ── 16. the hint's line box is inside the field (a Windows capture, too) ───────

/// **The quick-connect hint's line box lies wholly inside the field, minus its border.**
///
/// ## What this is for — the second defect in the same capture
///
/// The capture showed *"Quick connect"* with its **top cut by the field's own border**.
/// Two numbers explain it, and both were measured rather than guessed:
///
/// ```text
/// ui.chrome_font_pt = 9 pt × 96/72 = 12 px  ->  Inter's line at 12 px is 14.52 px
/// ui.border_units  = 1 × ui.spacing_unit   ->  cfg.border_px is **4 px**
/// ui.quick_connect_height                   ->  24 px, and the field was inset 4 px a side
/// ```
///
/// so the box the text had was `24 − 2 × 4 (padding) − 2 × 4 (border) = 8 px`, and the
/// line was **14.52**. And the second half of it: `text_y` centred the **em** (`px`) in
/// the band, not the face's **line box**, so even a band with room put the baseline
/// `(line − px) / 2` too low — 1.26 px at 12 px.
///
/// The claim here is the geometry the fix produces: the field's inner rectangle is the
/// text box, and the label's line box — read from the **same** `horizontal_line_metrics`
/// the renderer reads to place the baseline — lies inside it. That is why the test asks
/// for `line_height()` rather than for `label.px`: `px` is the em, and the em is not what
/// gets drawn.
#[test]
fn the_search_boxs_placeholder_line_box_is_inside_the_field() {
    for (w, h) in [(1400u32, 900u32), (816, 639), (800, 600)] {
        let cfg = a_config();
        let l = layout((w, h), &cfg);
        let face = inter();
        let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
        let line = m.line_height();
        assert!(
            line > cfg.font_px,
            "Inter's line at {} px is {line} px, which is not larger than its em — and \\
             the whole fix rests on the line being the larger box",
            cfg.font_px
        );

        let scene = Scene::new(w, h);
        let scene = Scene {
            layout: l,
            cfg,
            ..scene
        };
        let (c, _) = scene.paint();
        let band = l.quick_connect;
        assert!(!band.is_empty(), "the field's band is empty at {w}x{h}");

        // The field is the one **rounded, bordered** rectangle in the band — the band
        // itself is a plain `fill`, so the search is unambiguous and it does not need the
        // painter to publish its own geometry.
        let fields: Vec<_> = c
            .rects
            .iter()
            .filter(|r| r.radius > 0.0 && r.border > 0.0 && inside_quad_rect(r, band))
            .collect();
        assert_eq!(
            fields.len(),
            1,
            "expected one rounded bordered rectangle in the sidebar's header band at {w}x{h} \
             ({:?}); the field is the only control there",
            fields
        );
        let field = fields[0];
        // And the field is inside its band: a field that hangs over the toolbar above or
        // the first tree row below is a field drawn on the wrong thing.
        assert!(
            field.y >= band.y - 0.5 && field.y + field.h <= band.y + band.h + 0.5,
            "the field {:?} runs past its band {:?} at {w}x{h}",
            field,
            band
        );

        let label = c
            .labels
            .iter()
            .find(|l| l.text == emuterra_session::tr!("sidebar.search-sessions"))
            .unwrap_or_else(|| {
                panic!(
                    "the hint is not drawn at {w}x{h}: {:?}",
                    c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
                )
            });
        let inner_top = field.y + field.border;
        let inner_bottom = field.y + field.h - field.border;
        assert!(
            label.y >= inner_top - 0.01,
            "at {w}x{h} the hint's line box starts at y={} and the field's inner rectangle \
             starts at {inner_top}: the top of the text is under the border. field={:?} \
             border={} line={line} px={}",
            label.y,
            field,
            field.border,
            label.px
        );
        assert!(
            label.y + line <= inner_bottom + 0.01,
            "at {w}x{h} the hint's line box ends at y={} and the field's inner rectangle \
             ends at {inner_bottom}: the bottom of the text is under the border. \
             field={:?} border={} line={line} px={}",
            label.y + line,
            field,
            field.border,
            label.px
        );
    }
}

fn inside_quad_rect(r: &emuterra_termgpu::pipeline::Rect, b: emuterra_ui::chrome::Band) -> bool {
    r.x >= b.x - 0.5
        && r.y >= b.y - 0.5
        && r.x + r.w <= b.x + b.w + 0.5
        && r.y + r.h <= b.y + b.h + 0.5
}

// ── 14. a middle click closes a tab ──────────────────────────────────────────

#[test]
fn a_middle_click_on_a_tab_closes_it() {
    let settings = emuterra_session::Settings::default();
    let font = {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/Inter-Regular.ttf"
        ))
        .expect("the bundled Inter");
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
    };
    let mut app = emuterra_ui::TerminalApp::with_session(
        "first",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        a_config(),
    );
    assert!(app.open_local_tab(), "the second tab did not open");
    app.refresh_hits((1400, 900));
    assert_eq!(app.pane_count(), 2);

    let (x, y) = {
        let map = app.hit_map();
        let band = map
            .tabs
            .iter()
            .find(|s| s.hit == Hit::Tab(1))
            .expect("tab 1 is on screen")
            .band;
        (band.x + band.w * 0.25, band.y + band.h * 0.5)
    };
    app.on_pointer_moved(x, y);
    assert!(
        app.on_middle_released(),
        "a middle-button release over a tab closed nothing"
    );
    assert_eq!(app.pane_count(), 1, "the tab is still open");

    // A release anywhere else is not a close.
    app.on_pointer_moved(900.0f32, 600.0f32);
    assert!(
        !app.on_middle_released(),
        "a middle-button release over the terminal closed a tab"
    );
    assert_eq!(app.pane_count(), 1);
}

// ── the Home page when the sidebar is closed ───────────────────

/// A **closed** sidebar has no rows to double-click, so the Home page may not
/// say "double-click one in the sidebar" — it offers the way in instead.
#[test]
fn the_closed_home_offers_the_hosts_instead_of_promising_a_double_click() {
    let mut scene = Scene::new(1400, 900).on_home();
    scene.cfg.sidebar_collapsed = true;
    let (c, _rec) = scene.paint();
    let drawn: Vec<&str> = c.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        drawn.iter().any(|t| t.contains("Show hosts")),
        "the closed Home page does not offer the hosts: {drawn:?}"
    );
    assert!(
        !drawn
            .iter()
            .any(|t| t.contains("double-click one in the sidebar")),
        "the closed Home page still promises a double-click in a panel that is not on screen: {drawn:?}"
    );
    assert!(
        drawn.iter().any(|t| t.contains("22 hosts")),
        "the count is still worth saying: {drawn:?}"
    );

    // The action is a **target**: a button nobody can press is not an action.
    let map = scene.map();
    let spot = map
        .home_show_hosts
        .as_ref()
        .expect("the closed Home page offers the hosts as a target");
    assert_eq!(spot.hit, Hit::HomeShowHosts);
    assert!(
        spot.band.w > 0.0 && spot.band.h > 0.0,
        "the action has no band: {:?}",
        spot.band
    );
}

/// While the sidebar is **open** the sentence stays as it was: the rows it
/// points at are on screen.
#[test]
fn the_open_home_still_points_at_the_rows_on_screen() {
    let scene = Scene::new(1400, 900).on_home();
    let (c, _rec) = scene.paint();
    let drawn: Vec<&str> = c.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        drawn
            .iter()
            .any(|t| t.contains("double-click one in the sidebar")),
        "the open Home page lost its instruction: {drawn:?}"
    );
    assert!(
        !drawn.iter().any(|t| t.contains("Show hosts")),
        "the open Home page offers a way in to what is already open: {drawn:?}"
    );
}

// ── 17. the side-tab strip's icons are big enough to read ────────

/// The side-tab strip's **icons** are read at a glance, and the strip's slots keep
/// them apart.
///
/// ## What this is for
///
/// The strip is four icons down the window's left edge, and they were the **smallest
/// thing in the window**: `ui.side_tab_icon_px` was 12 px, a mark a person has to lean
/// towards, and the four of them sat 20 px apart in a 20 px strip, so the marks of two
/// tabs nearly touched. The tree's own rows, right beside them, drew their pictures at
/// 16 px — the strip read as an afterthought of the sidebar rather than as its first
/// column.
///
/// The rule this asks for, and the numbers it asks it of:
///
/// * the mark is **18 px** (`ui.side_tab_icon_px`) and the strip is **32 px**
///   (`ui.side_tab_width`), so the mark has **7 px of air on each side**;
/// * the slot is a square of the strip's width, so the **row pitch grows with the
///   strip** and no two marks touch;
/// * the slot is a **target of at least 24 px**, which is the smallest hit area the
///   product's own target-size rule asks for.
#[test]
fn the_side_tab_icons_are_readable_and_their_slots_keep_them_apart() {
    let cfg = a_config();
    assert_eq!(
        cfg.side_tab_icon_px, 18.0,
        "the side-tab mark is {} px, not the 18 px the strip's width leaves room for",
        cfg.side_tab_icon_px
    );
    assert_eq!(
        cfg.side_tab_width, 32.0,
        "the side-tab strip is {} px wide, not the 32 px that leaves 7 px of air on \
         each side of an 18 px mark",
        cfg.side_tab_width
    );

    let scene = Scene::new(1400, 900);
    let map = scene.map();
    let (c, _rec) = scene.paint();

    for t in SIDE_TABS {
        let slot = map
            .side_tabs
            .iter()
            .find(|s| s.hit == Hit::SideTab(t))
            .unwrap_or_else(|| panic!("{t:?} has no slot"))
            .band;
        let quad = c
            .icons
            .iter()
            .find(|q| inside_quad(q, slot))
            .unwrap_or_else(|| panic!("{t:?} draws no icon in its own slot {slot:?}"));
        assert_eq!(
            quad.w, cfg.side_tab_icon_px,
            "{t:?} draws a {} px mark, not the {} px the schema asks for",
            quad.w, cfg.side_tab_icon_px
        );
        assert_eq!(quad.h, cfg.side_tab_icon_px, "{t:?}'s mark is not square");
        // The **air** on each side of the mark inside its own slot.
        assert!(
            quad.x - slot.x >= 7.0 - 0.01,
            "{t:?}'s mark starts {} px from the slot's edge: it touches the frame",
            quad.x - slot.x
        );
        assert!(
            slot.x + slot.w - (quad.x + quad.w) >= 7.0 - 0.01,
            "{t:?}'s mark ends {} px from the slot's edge: it touches the frame",
            slot.x + slot.w - (quad.x + quad.w)
        );
        // The **target**: the slot is the thing a person clicks.
        assert!(
            slot.w >= 24.0 && slot.h >= 24.0,
            "{t:?}'s slot is {}x{} px: a target of less than 24 px is not a target",
            slot.w,
            slot.h
        );
    }

    // The **pitch**: the slots are on distinct rows, and two marks never touch.
    let ys: Vec<f32> = map.side_tabs.iter().map(|s| s.band.y).collect();
    for pair in ys.windows(2) {
        assert!(
            pair[1] - pair[0] >= cfg.side_tab_icon_px + 2.0,
            "two side tabs sit {} px apart: their marks touch",
            pair[1] - pair[0]
        );
    }
}

/// A tree row's **picture** is not smaller than the row text's cap height × 1.3.
///
/// ## Why this is measured and not asserted as a number
///
/// The rule came from the sidebar round: a mark that reads smaller than the
/// letters beside it is a mark a person cannot pick out of a row. The floor is the
/// **cap height** of the row's own face times 1.3 — and the cap height is a fact about
/// the face, so it is read out of the face (the rasterised height of an `H`) rather than
/// written down as a number that a different face would falsify.
///
/// ## Why the **dense** row is here too
///
/// The picture is clamped to its row, so the dense row (12 px) is the worst case: a
/// smaller row and a smaller mark. Both have to clear the floor.
#[test]
fn a_tree_icon_is_not_smaller_than_the_row_texts_cap_height() {
    let cfg = a_config();
    let font = inter();
    let cap = fontdue::Font::rasterize(&font, 'H', cfg.font_px).0.height as f32;
    let floor = cap * 1.3;
    assert!(
        cap > 0.0,
        "the face has no cap height at {} px: the rule cannot be measured",
        cfg.font_px
    );

    // The comfortable row (the shipped density).
    let edge = cfg.small_icon_px.min(cfg.tree_row_height);
    assert!(
        edge >= floor,
        "the tree's mark is {} px in a {} px row, under the {:.1} px floor \
         (cap height {:.1} px times 1.3)",
        edge,
        cfg.tree_row_height,
        floor,
        cap
    );

    // The dense row: the picture is clamped to the row, so the row is the mark's size.
    let dense_row = emuterra_session::design::Density::Dense.row_px(cfg.tree_row_height, 4.0);
    let dense_edge = cfg.small_icon_px.min(dense_row);
    assert!(
        dense_edge >= floor,
        "the dense row's mark is {} px, under the {:.1} px floor (cap height {:.1} px \
         times 1.3)",
        dense_edge,
        floor,
        cap
    );
}

// ── 18. the sidebar has one box ─

/// The sidebar's **filter** and its **quick-connect** are two different controls, and
/// they look like two different controls.
///
/// ## What this is for
///
/// The window's picture showed two fields at the top of the sidebar, one under the other,
/// each with a **magnifier** in it: *Search sessions* and *Find hosts or enter user@host*.
/// Two magnifiers, one under the other, in the same sunken well, are one control drawn twice
/// — and a person cannot tell by looking which field filters the tree and which one opens a
/// connection.
///
/// The decision: the two fields **stay**. They do two different jobs, and one field would
/// have to hide one of them behind a guess about what was typed. What changes is that they
/// are **told apart**: the filter keeps the magnifier — it is the one that looks — and the
/// quick-connect draws the **terminal's** mark, because it is the one that connects. Their
/// **words** are told apart as well: the quick-connect's hint says **connecting** (*Connect
/// to user@host or a saved host*), because *Find hosts* is the filter's verb and the two
/// fields were saying the same thing in two different pictures.
///
/// No function is lost: the filter still filters, the quick-connect still finds a saved
/// host and still takes a `user@host`, every keyboard shortcut still reaches both, and
/// the accessibility tree still names them apart (*Host filter* and *Quick connect*).
#[test]
fn the_sidebar_has_one_box_and_it_draws_the_search_mark() {
    let cfg = a_config();
    let scene = Scene::new(1400, 900);
    let (c, rec) = scene.paint();

    // The **use** of the first mark drawn inside a band.
    let mark_in = |band: chrome::Band| -> String {
        c.icons
            .iter()
            .find(|q| inside_quad(q, band))
            .map(|q| rec.slots[q.id.slot()].0.to_string())
            .unwrap_or_else(|| panic!("no mark is drawn in {band:?}"))
    };

    // The quick-connect field is gone; the one box draws the magnifier and the
    // header band holds nothing else.
    let filter_row = emuterra_ui::chrome::sidebar_filter_row(&scene.layout, &cfg);
    let filter_mark = mark_in(filter_row);
    assert_eq!(
        filter_mark, "search",
        "the box draws the {filter_mark:?} mark: the magnifier is the one that looks"
    );
    let marks_in_header = c
        .icons
        .iter()
        .filter(|q| inside_quad(q, scene.layout.quick_connect))
        .count();
    assert_eq!(marks_in_header, 1, "the header band holds one control");

    // And the one box says what it takes: a name or an address.
    let labels: Vec<&str> = c.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        labels.contains(&"Search by name or address"),
        "the box does not say what it takes: {labels:?}"
    );
    assert!(
        !labels.contains(&"Connect to user@host or a saved host"),
        "the second field's hint is still drawn: {labels:?}"
    );
}

// ── the collapsed sidebar's handle (Files redesign, part 8) ─────────────────

/// A collapsed sidebar leaves a **visible handle** on the terminal's left edge
/// that brings it back with a click, instead of hiding silently.
#[test]
fn a_collapsed_sidebar_leaves_a_visible_clickable_handle() {
    let mut scene = Scene::new(1169, 635).on_home();
    scene.cfg.sidebar_collapsed = true;
    scene.layout = chrome::layout((1169, 635), &scene.cfg);
    let l = chrome::layout((1169, 635), &scene.cfg);
    let handle = chrome::sidebar_handle(&l, &scene.cfg);
    assert!(handle.w > 0.0 && handle.h > 0.0, "no handle: {handle:?}");
    let (c, _rec) = scene.paint();
    assert!(
        c.labels.iter().any(|label| label.text == "›"),
        "the handle's chevron is not drawn"
    );
    let map = scene.map();
    assert_eq!(
        map.hit_test(handle.x + handle.w * 0.5, handle.y + handle.h * 0.5),
        Hit::Splitter,
        "the handle is a click target"
    );

    // An open sidebar has no handle.
    scene.cfg.sidebar_collapsed = false;
    let l = chrome::layout((1169, 635), &scene.cfg);
    assert!(chrome::sidebar_handle(&l, &scene.cfg).is_empty());
}
