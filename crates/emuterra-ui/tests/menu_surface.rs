//! One menu surface for every drop-down.
//!
//! ## What this file proves
//!
//! The context menu, all seven menu-bar drop-downs and the syntax submenu are
//! **one** painter over **one** geometry (`context_menu::{menu_layout,
//! submenu_layout}`) and **one** row model (`context_menu::MenuRow`). The claims
//! are the four:
//!
//! * a row is at least as tall as the text it draws, and it is the
//!   **vocabulary's** **menu** row (`widgets::menu_row_height`), whose arithmetic
//!   has one home — while the panels keep the **content** row
//!   (`widgets::row_height`), a different fact with a different owner of its
//!   padding;
//! * the panel has the theme's border and corner radius;
//! * a row is clicked where it is drawn, for **every** menu;
//! * a window shorter than the menu still reaches every row.
//!
//! The fifth claim — a disabled row still names its phase — is with the menu bar
//! table it is about (`tests/menu_bar.rs`).
//!
//! Everything is asserted against the window's own `paint` and `hit_map`, never
//! against a copy of the arithmetic: a test that recomputed the geometry could
//! agree with a broken painter.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, ContextMenuState, Hit, Measurer};
use emuterra_ui::context_menu::{self, Submenu};
use emuterra_ui::menu_bar::{MenuBarState, OpenMenu};

/// The window size every geometry claim is made at: tall enough that the
/// longest menu (the terminal's 21 rows) needs no cap, so "every row" means
/// every row.
const SIZE: (u32, u32) = (1200, 900);

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The **English** text of a row's catalogue key.
///
/// The table holds the key and the catalogue holds the sentence; the letters
/// were chosen against the English, so the rule test reads it from there.
fn english(key: &str) -> String {
    static ENGLISH: std::sync::LazyLock<emuterra_session::i18n::Catalogue> =
        std::sync::LazyLock::new(|| {
            emuterra_session::i18n::builtin("en").expect("the English catalogue")
        });
    ENGLISH
        .get(key)
        .unwrap_or_else(|| panic!("`{key}` is not in the English catalogue"))
        .to_string()
}

/// The context menu's rows as the **painter** holds them: the catalogue's
/// sentence in place of the table's key, and every other fact delegated to the
/// table.
///
/// `menu_layout` is a generic over the row view, and the window hands it the
/// painted rows (English, French, Serbian — the window's language) rather than
/// the table. A test that measured `ITEMS` would measure the durable keys and
/// predict a panel the painter does not draw.
struct PaintedText {
    text: String,
    item: context_menu::ContextItem,
}

impl PaintedText {
    fn rows() -> Vec<PaintedText> {
        context_menu::ITEMS
            .iter()
            .map(|item| PaintedText {
                text: english(item.label_key),
                item: item.clone(),
            })
            .collect()
    }
}

impl context_menu::MenuRow for PaintedText {
    fn label(&self) -> &str {
        &self.text
    }

    fn hint(&self) -> Option<&str> {
        self.item.hint()
    }

    fn mnemonic(&self) -> Option<char> {
        self.item.mnemonic()
    }

    fn has_marker(&self) -> bool {
        self.item.has_marker()
    }

    fn checked(&self) -> bool {
        self.item.checked()
    }

    fn disabled(&self) -> bool {
        self.item.disabled()
    }

    fn selected(&self) -> bool {
        self.item.selected()
    }

    fn separator_before(&self) -> bool {
        self.item.separator_before()
    }

    fn opens_submenu(&self) -> bool {
        self.item.opens_submenu()
    }
}

/// The bundled test face, the one every chrome test measures with.
fn test_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_config(settings: &emuterra_session::Settings) -> ChromeConfig {
    ChromeConfig::from_settings(settings)
}

fn a_measurer<'f>(font: &'f fontdue::Font, cfg: &ChromeConfig) -> Measurer<'f> {
    Measurer::new(font, cfg.font_px)
}

/// The window as the **painter** sees it: no sessions, no output, and at most one
/// menu open. Built by hand because `paint` is a pure function and the claim is
/// about what it draws.
fn a_state<'a>(
    menu: &'a [String],
    toolbar: &'a [chrome::ToolbarButton],
    bar: Option<&'a OpenMenu>,
    context: Option<&'a ContextMenuState>,
    hovered: Option<Hit>,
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
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: bar,
        tooltip: None,
        menu,
        toolbar,
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: chrome::StatusStrip {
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
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        home: None,
        overlay: &[],
        context,
        hovered,
        pressed: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: chrome::Scrollbar::default(),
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

/// The bar's labels and the toolbar's, as the painter takes them.
fn bar_texts() -> (Vec<String>, Vec<chrome::ToolbarButton>) {
    let menu: Vec<String> = chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let toolbar: Vec<chrome::ToolbarButton> = chrome::toolbar_buttons();
    (menu, toolbar)
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse")
}

/// **A row is at least as tall as the text it draws**.
///
/// The old answer was `density.pad_px(2.0).max(12.0)` — a constant 12 px at the
/// shipped `ui.spacing_unit = 4` while the line box is taller, so every row
/// clipped its own text.
#[test]
fn a_menu_row_is_at_least_as_tall_as_its_text() {
    let font = test_font();
    for density in ["dense", "compact", "comfortable"] {
        let mut s = settings();
        s.set("ui.density", density).expect("the schema has it");
        let cfg = a_config(&s);
        for px in [10.0, 12.0, 16.0, 20.0] {
            let m = Measurer::new(&font, px);
            let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
            assert!(
                metrics.row_h >= m.line_height(),
                "a {px} px line ({:.2} px tall) is drawn in a {} px row at `{density}`",
                m.line_height(),
                metrics.row_h
            );
            // On the ui.spacing_unit grid, or alternate rows sit half a pixel off
            // the rhythm every band around them is drawn on.
            let unit = cfg.spacing_unit;
            assert!(
                (metrics.row_h / unit).fract().abs() < 0.001,
                "the {} px row is not on the {unit} px grid",
                metrics.row_h
            );
            assert!(
                metrics.pad >= cfg.units(2.0),
                "the panel's padding ({}) is under two spacing units",
                metrics.pad
            );
            assert!(
                metrics.key_gap >= cfg.units(4.0),
                "the hint column starts {} px after the label, under four units",
                metrics.key_gap
            );
        }
    }
}

/// **The drop-down's row is the vocabulary's menu row**.
///
/// A drop-down's row and a panel's row are **two facts**, and the vocabulary
/// holds both: `widgets::menu_row_height` is the line plus the density's padding
/// on **one** side — 24 / 20 / 20 px at the shipped defaults, the panel's own
/// padding supplying the other — and `widgets::row_height` is the **content** row,
/// the line plus **both** sides, 32 / 24 / 24 px. An earlier round made the menu
/// draw the content row to delete a second spelling; the measurement killed it,
/// because at 32 px the terminal menu loses four of its twenty-one rows in the
/// 800x600 window the mouse-only sweep uses. The defect was the missing home for
/// the menu's arithmetic, not the number.
///
/// The first claim compares the menu's row to the **vocabulary's own answer** and
/// not to a copy of the arithmetic — that is the claim the mutation (the menu
/// computing the row itself again) breaks. The rest are consequences:
/// the menu's own 24 / 20 / 20, the grid, the line, the type and the density.
#[test]
fn the_dropdown_s_row_is_the_vocabulary_s_menu_row() {
    let font = test_font();
    let mut rows = Vec::new();
    for density in ["comfortable", "compact", "dense"] {
        let mut s = settings();
        s.set("ui.density", density).expect("the schema has it");
        let cfg = a_config(&s);
        let m = a_measurer(&font, &cfg);
        let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
        let vocabulary = emuterra_ui::widgets::menu_row_height(&m, &cfg);
        assert_eq!(
            metrics.row_h, vocabulary,
            "the {density} menu row is {} px and the vocabulary's menu row is \
             {vocabulary} px: the drop-down has its own metric again",
            metrics.row_h
        );
        // The claim **without a division**: a zero `ui.spacing_unit` cannot divide
        // (`type_scale::on_grid` documents that path), and rounding a row that is
        // already on the grid gives the row back.
        assert_eq!(
            emuterra_ui::type_scale::on_grid(metrics.row_h, &cfg),
            metrics.row_h,
            "the {} px menu row is not on the {} px grid",
            metrics.row_h,
            cfg.spacing_unit
        );
        // The line plus the density's padding on **one** side, on the grid — the
        // arithmetic written out here so the expectation is not the function
        // under test. `ui.spacing_unit` is the schema's 4 in this loop, so the
        // rounding has a unit to use.
        let unit = cfg.spacing_unit;
        let pad = cfg.density.pad_px(unit);
        let expected = ((m.line_height().ceil() + pad) / unit).ceil() * unit;
        assert_eq!(
            metrics.row_h, expected,
            "the {density} menu row is not `ceil(line) + one side of the padding`, on the \
             grid ({expected} px)"
        );
        assert!(
            metrics.row_h >= m.line_height(),
            "a {:.2} px line is drawn in a {} px {density} row",
            m.line_height(),
            metrics.row_h
        );
        // **One** side, not two: the density's padding is inside the row once, so
        // what is left after it still holds the line…
        assert!(
            metrics.row_h - pad >= m.line_height(),
            "the {density} row ({}) carries the padding twice: {} px left for a {:.2} px \
             line",
            metrics.row_h,
            metrics.row_h - pad,
            m.line_height()
        );
        // …and if both sides were subtracted, less than a line would be left. A row
        // of the content metric fails this at the shipped defaults.
        assert!(
            metrics.row_h - 2.0 * pad < m.line_height(),
            "the {density} row ({}) leaves {} px after two sides of padding, so it is the \
             content row and not the menu's",
            metrics.row_h,
            metrics.row_h - 2.0 * pad
        );
        rows.push(metrics.row_h);
    }
    // Measured at the shipped `ui.chrome_font_pt` of 12: the menu's own
    // 24 / 20 / 20. Compact and dense share the density's padding, so they share
    // the row — the same collapse the content row has.
    assert_eq!(
        rows,
        [24.0, 20.0, 20.0],
        "the three densities are not the menu's 24 / 20 / 20 px"
    );

    // A bigger type makes a taller row, in every density: the row is measured,
    // and a constant would stay put while the text grew into it.
    for density in ["comfortable", "compact", "dense"] {
        let mut small = settings();
        small.set("ui.density", density).expect("the schema has it");
        let mut large = small.clone();
        large
            .set("ui.chrome_font_pt", "13")
            .expect("the schema has it");
        let (small_cfg, large_cfg) = (a_config(&small), a_config(&large));
        let small_row =
            context_menu::MenuMetrics::for_chrome(&small_cfg, &a_measurer(&font, &small_cfg)).row_h;
        let large_row =
            context_menu::MenuMetrics::for_chrome(&large_cfg, &a_measurer(&font, &large_cfg)).row_h;
        assert!(
            large_row > small_row,
            "a {density} menu row is {small_row} px at {} px of type and {large_row} px at \
             {} px",
            small_cfg.font_px,
            large_cfg.font_px
        );
    }
}

/// **The panel has the theme's border and corner radius**.
///
/// It was `fill`, which is today's exact quad: no edge and no radius. The claim
/// is read out of the painted rectangles: the panel is `surface_1`, its border is
/// `cfg.border` one hairline wide, its radius is `cfg.corner_radius`, and the
/// offset shadow is still there behind it.
#[test]
fn the_panel_has_a_border_and_a_corner_radius() {
    let s = settings();
    let cfg = a_config(&s);
    let font = test_font();
    let l = chrome::layout(SIZE, &cfg);
    let m = a_measurer(&font, &cfg);
    let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
    let state_at = (40.0, 60.0);
    let open = ContextMenuState::at(state_at);
    let (menu, toolbar) = bar_texts();
    let state = a_state(&menu, &toolbar, None, Some(&open), None);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );

    // The geometry the painter used is the geometry `menu_layout` gives the hit
    // map: the same call, the same rows, the same panel.
    let rows = PaintedText::rows();
    let layout = context_menu::menu_layout(state_at, &rows, metrics, &m, l.window, None);
    let panel = painted
        .rects
        .iter()
        .find(|r| r.color == cfg.surface_1 && (r.w - layout.panel.w).abs() < 0.01)
        .unwrap_or_else(|| {
            panic!(
                "no surface_1 plate of the panel's width ({}) is painted: {:?}",
                layout.panel.w,
                painted
                    .rects
                    .iter()
                    .map(|r| (r.x, r.y, r.w, r.h))
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(
        (panel.x, panel.y, panel.w, panel.h),
        (
            layout.panel.x,
            layout.panel.y,
            layout.panel.w,
            layout.panel.h
        ),
        "the panel is not where the shared layout put it"
    );
    assert!(
        panel.border > 0.0,
        "the panel has no border: it is the bare `fill`"
    );
    assert_eq!(
        panel.border,
        emuterra_ui::look::FormTokens::from(&cfg).hairline
    );
    assert_eq!(panel.border_color, cfg.border);
    assert_eq!(
        panel.radius, cfg.corner_radius,
        "the panel has no corner radius"
    );
    // The **shadow** is the existing offset rectangle, behind the
    // panel, and it is rounded like it.
    let shadow = Band {
        x: panel.x + metrics.pad / 2.0,
        y: panel.y + metrics.pad / 2.0,
        w: panel.w,
        h: panel.h,
    };
    assert!(
        painted
            .rects
            .iter()
            .any(|r| r.color == emuterra_ui::look::SHADOW
                && (r.x - shadow.x).abs() < 0.01
                && (r.y - shadow.y).abs() < 0.01),
        "the offset shadow behind the panel is gone"
    );
}

/// The row of the terminal's table that opens the submenu.
fn syntax_row() -> usize {
    context_menu::ITEMS
        .iter()
        .position(|i| i.opens_submenu)
        .expect("one row opens the submenu")
}

/// Whether a painted label is the row's label — whole, or ellipsized to the
/// panel (a user's own syntax name can be wider than the window).
///
/// The label the painter draws is the row's own text, or its prefix and `…`; a
/// test that demanded the whole string would fail on the one row that is
/// deliberately cut, which is the row the rule is for.
fn drawn_text_matches(drawn: &str, full: &str) -> bool {
    drawn == full
        || drawn
            .strip_suffix('…')
            .is_some_and(|prefix| !prefix.is_empty() && full.starts_with(prefix))
}

/// **Every visible row is clicked where it is drawn**.
///
/// For each row the claim has two halves: the hit map answers the row's own
/// target at the centre of its band, and the row's **label is painted inside that
/// band**. A painter and a hit map that drifted apart would fail the second half
/// even when both called the same layout function.
///
/// The same walk also holds the two row-model extras, because they are what the
/// shared painter reads: the **separators** are painted where the groups are
/// (one rule per `separator_before`, none at a panel's top edge), and the row that
/// opens the submenu has its **chevron** in the hint column.
#[test]
fn every_visible_menu_row_is_hit_where_it_is_drawn() {
    let s = settings();
    let cfg = a_config(&s);
    let font = test_font();
    let l = chrome::layout(SIZE, &cfg);
    let m = a_measurer(&font, &cfg);
    let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
    let (menu, toolbar) = bar_texts();
    let b = bindings();

    // --- all seven drop-downs ---------------------------------------------
    for label in chrome::MENU_ITEMS.iter() {
        let open = OpenMenu::open(
            label,
            (10.0, l.menu_bar.y + l.menu_bar.h),
            &b,
            &MenuBarState::default(),
        )
        .expect("the bar's label opens a menu");
        let state = a_state(&menu, &toolbar, Some(&open), None, None);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let painted = chrome::paint(
            &font,
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        );
        assert_eq!(
            map.menu_rows.len(),
            open.rows.len(),
            "the {label} menu is capped at {SIZE:?}, so this test would not be about every row"
        );
        // The labels of the drop-down's own layer — the last one painted — so the
        // search below cannot find the toolbar's `Help` label under the panel.
        let panel_labels = painted
            .layers()
            .last()
            .map(|layer| layer.labels.clone())
            .unwrap_or(0..painted.labels.len());
        for spot in &map.menu_rows {
            let Hit::MenuRow(index) = spot.hit else {
                panic!("a menu row answers with {:?}", spot.hit);
            };
            let centre = (
                spot.band.x + spot.band.w * 0.5,
                spot.band.y + spot.band.h * 0.5,
            );
            assert_eq!(
                map.hit_test(centre.0, centre.1),
                spot.hit,
                "Menu / {label} / {}: drawn at {:?} but its centre answers {:?}",
                open.rows[index].label,
                spot.band,
                map.hit_test(centre.0, centre.1)
            );
            let drawn = painted
                .labels
                .iter()
                .enumerate()
                // The **panel's own layer**, not the frame's labels. `Help` is a
                // toolbar button as well as a menu, and the drop-down is drawn over
                // the band its button sits in — so a label found by its text and its
                // y alone can be the toolbar's, one layer down. The panel is the
                // frame's top-most layer (no tooltip is open in this state), which is
                // where the row's label is.
                .filter(|(at, _)| panel_labels.contains(at))
                .map(|(_, lab)| lab)
                .filter(|lab| drawn_text_matches(&lab.text, &open.rows[index].label))
                .find(|lab| lab.y >= spot.band.y - 0.01 && lab.y < spot.band.y + spot.band.h)
                .unwrap_or_else(|| {
                    panic!(
                        "Menu / {label} / {}: no label inside its band {:?}",
                        open.rows[index].label, spot.band
                    )
                });
            assert!(
                drawn.x >= spot.band.x && drawn.x < spot.band.x + spot.band.w,
                "Menu / {label} / {}: the label starts outside its row",
                open.rows[index].label
            );
        }
        // The **separators**: the table's groups, painted as rules between rows,
        // inside the panel's padding and never at its top edge.
        let first = map.menu_rows[0].band;
        let tokens = emuterra_ui::look::FormTokens::from(&cfg);
        let rules: Vec<&emuterra_termgpu::pipeline::Rect> = painted
            .rects
            .iter()
            .filter(|r| {
                r.color == tokens.divider
                    && (r.h - metrics.rule_h).abs() < 0.01
                    && (r.x - (first.x + metrics.pad)).abs() < 0.01
                    && (r.w - (first.w - metrics.pad * 2.0)).abs() < 0.01
            })
            .collect();
        let groups = open.rows.iter().filter(|r| r.separator_before).count();
        assert_eq!(
            rules.len(),
            groups,
            "Menu / {label}: {groups} separators in the row model and {} rules painted",
            rules.len()
        );
        for rule in rules {
            assert!(
                rule.y > first.y - 0.01,
                "Menu / {label}: a separator is painted above the first row"
            );
        }
    }

    // --- the context menu and its submenu ---------------------------------
    let open = ContextMenuState {
        at: (40.0, 60.0),
        selected: Some(syntax_row()),
        submenu: Some(Submenu::new(context_menu::built_in_items(), 1)),
        ..ContextMenuState::default()
    };
    // The pointer is on a **different** row from the keyboard's, so both looks
    // are painted and both are held to the band the hit map has.
    let state = a_state(
        &menu,
        &toolbar,
        None,
        Some(&open),
        Some(Hit::ContextItem(0)),
    );
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );
    let items = open.rows.items();
    let sub_items = context_menu::built_in_items();
    assert_eq!(
        map.context_rows.len(),
        items.len() + sub_items.len(),
        "the context menu and its submenu are not both in the hit map"
    );
    for spot in &map.context_rows {
        let label = match spot.hit {
            Hit::ContextItem(i) => emuterra_session::tr!(items[i].label_key),
            Hit::ContextSubItem(i) => sub_items[i].label.clone(),
            other => panic!("a context menu row answers with {other:?}"),
        };
        let centre = (
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        assert_eq!(
            map.hit_test(centre.0, centre.1),
            spot.hit,
            "Context menu / {label}: drawn at {:?} and not clicked there",
            spot.band
        );
        assert!(
            painted
                .labels
                .iter()
                .any(|lab| drawn_text_matches(&lab.text, &label)
                    && lab.y >= spot.band.y - 0.01
                    && lab.y < spot.band.y + spot.band.h),
            "Context menu / {label}: nothing is drawn inside its band {:?}",
            spot.band
        );
    }
    // The plate is on the band's **inner** band — the panel's client area, the
    // band less the panel's border on each side.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    for (index, colour) in [
        (syntax_row(), cfg.surface_3),
        (0usize, tokens.row_hover_fill),
    ] {
        let band = map
            .context_rows
            .iter()
            .find(|s| s.hit == Hit::ContextItem(index))
            .expect("the row is in the map")
            .band;
        let inner = Band {
            x: band.x + cfg.border_px,
            w: (band.w - cfg.border_px * 2.0).max(0.0),
            ..band
        };
        assert!(
            painted.rects.iter().any(|r| (r.color == colour)
                && (r.x - inner.x).abs() < 0.01
                && (r.y - inner.y).abs() < 0.01
                && (r.w - inner.w).abs() < 0.01
                && (r.h - inner.h).abs() < 0.01),
            "row {index}: its plate is not painted inside its band {band:?}"
        );
        // The filter is the row's own line — the accent is the window's own
        // colour elsewhere too (the tab strip's mark), and that mark is not the
        // menu's.
        for r in painted
            .rects
            .iter()
            .filter(|r| r.color == colour && (r.y - inner.y).abs() < 0.01)
        {
            assert!(
                r.x >= inner.x - 0.01 && r.x + r.w <= inner.x + inner.w + 0.01,
                "row {index}: its plate {r:?} reaches over the panel's border"
            );
            // And it is **square**: a menu row is a line in a list, and the
            // rounded rectangle is the chrome's shape for a panel or a button.
            // Rounded corners on a row's highlight show the panel through them,
            // and the row reads as a button that is not there.
            assert!(
                r.radius.abs() < 0.01,
                "row {index}: its plate {r:?} has rounded corners"
            );
        }
    }
    // The **chevron** on the row that opens the submenu, in the hint column.
    let (_, forward) = chrome::select_arrows(&m);
    let syntax = map
        .context_rows
        .iter()
        .find(|s| s.hit == Hit::ContextItem(syntax_row()))
        .expect("the syntax row is in the map")
        .band;
    let chevron = painted
        .labels
        .iter()
        .find(|lab| {
            lab.text == forward.to_string() && lab.y >= syntax.y && lab.y < syntax.y + syntax.h
        })
        .expect("the row that opens a submenu has no chevron");
    assert!(
        chevron.x > syntax.x + syntax.w * 0.5,
        "the chevron is not in the right-hand column"
    );
    // And the separators of the context menu are painted: one per group the table
    // has, and none at the panel's top edge.
    let first = map
        .context_rows
        .iter()
        .find(|s| s.hit == Hit::ContextItem(0))
        .expect("the first row is in the map")
        .band;
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rules = painted
        .rects
        .iter()
        .filter(|r| {
            r.color == tokens.divider
                && (r.h - metrics.rule_h).abs() < 0.01
                && (r.x - (first.x + metrics.pad)).abs() < 0.01
                && (r.w - (first.w - metrics.pad * 2.0)).abs() < 0.01
        })
        .count();
    let groups = items.iter().filter(|i| i.separator_before).count();
    assert_eq!(
        rules, groups,
        "the context menu has {groups} groups and {rules} painted separators"
    );
}

#[test]
fn tab_colour_submenu_paints_each_swatch_and_none_has_no_swatch() {
    let s = settings();
    let cfg = a_config(&s);
    let font = test_font();
    let l = chrome::layout(SIZE, &cfg);
    let m = a_measurer(&font, &cfg);
    let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
    let items = context_menu::tab_colour_items();
    let mut open = ContextMenuState::with_rows((40.0, 60.0), context_menu::Rows::Tab);
    open.submenu = Some(Submenu::new(items.clone(), 0));
    let (menu, toolbar) = bar_texts();
    let state = a_state(&menu, &toolbar, None, Some(&open), None);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let painted = chrome::paint(
        &font,
        &mut emuterra_ui::icons::no_icons(),
        &l,
        &cfg,
        &state,
        &map,
    );
    let marker_w = context_menu::DOT_PX + metrics.key_gap;
    let side = 12.0f32.min((metrics.row_h - 4.0 * cfg.scale).max(0.0));

    for (index, item) in items.iter().enumerate() {
        let band = map
            .context_rows
            .iter()
            .find(|spot| spot.hit == Hit::ContextSubItem(index))
            .unwrap_or_else(|| panic!("submenu row {} has no paint band", item.label))
            .band;
        let x = band.x + metrics.pad + marker_w;
        let y = band.y + (band.h - side) / 2.0;
        let swatch_record = painted.rects.iter().find(|rect| {
            (rect.x - x).abs() < 0.01
                && (rect.y - y).abs() < 0.01
                && (rect.w - side).abs() < 0.01
                && (rect.h - side).abs() < 0.01
        });

        match item.swatch {
            Some(expected) => {
                let record = swatch_record.unwrap_or_else(|| {
                    panic!(
                        "submenu row {} has no {side} px swatch at ({x}, {y})",
                        item.label
                    )
                });
                assert_eq!(
                    record.color, expected,
                    "submenu row {} swatch colour",
                    item.label
                );
            }
            None => assert!(
                swatch_record.is_none(),
                "the None row unexpectedly paints a colour swatch"
            ),
        }

        let label_x = x + 12.0 + metrics.key_gap;
        let label = painted
            .labels
            .iter()
            .find(|label| {
                label.text == item.label && label.y >= band.y && label.y < band.y + band.h
            })
            .unwrap_or_else(|| panic!("submenu row {} has no visible label", item.label));
        assert!(
            (label.x - label_x).abs() < 0.01,
            "submenu row {} label starts at {}, expected {label_x}",
            item.label,
            label.x
        );
    }
}

/// An application with one local shell, so a click has a window's own state to
/// change.
fn an_app() -> TerminalApp {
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
        bindings(),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string());
    app.refresh_hits(SIZE);
    app
}

fn named(n: winit::keyboard::NamedKey) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// **A small window still reaches every menu row**.
///
/// Taller rows make the cap more likely, so the cap is measured rather than
/// assumed: in a window shorter than the 21-row table the panel is capped, the
/// count of what is not shown is reported, and the rows the window does not hold
/// are **not lost**. The keyboard walks to the last row, the window of rows
/// follows it, the row is in the hit map, and a click on it runs it — the same
/// input path the mouse sweep uses.
#[test]
fn a_small_window_still_reaches_every_menu_row() {
    const SHORT: (u32, u32) = (816, 420);
    let mut app = an_app();
    app.refresh_hits(SHORT);
    app.open_context_menu((40.0, 60.0));
    app.refresh_hits(SHORT);
    let map = app.hit_map();
    let shown = map.context_rows.len();
    let all = context_menu::ITEMS.len();
    assert!(
        shown < all,
        "a {SHORT:?} window held all {all} rows, so the cap is not what is being tested"
    );
    let hidden = all - shown;
    assert!(hidden > 0, "rows were dropped and not counted");
    assert_eq!(
        app.context.as_ref().map(|c| c.rows.items().len()),
        Some(all),
        "the menu's own row list shrank instead of being capped"
    );
    assert!(
        !map.context_rows
            .iter()
            .any(|s| s.hit == Hit::ContextItem(all - 1)),
        "the last row is in the map before the keyboard reached it"
    );

    // The keyboard walks **past** the cap, exactly as it does in a full window.
    for _ in 0..all {
        assert!(app.menu_key(named(winit::keyboard::NamedKey::ArrowDown)));
    }
    assert_eq!(
        app.context.as_ref().and_then(|c| c.selected),
        Some(all - 1),
        "`Down` did not reach the last row"
    );
    // The window of rows followed it: the last row is drawn, and clickable.
    app.refresh_hits(SHORT);
    let map = app.hit_map();
    let last = context_menu::ITEMS[all - 1].label_key;
    let spot = map
        .context_rows
        .iter()
        .find(|s| s.hit == Hit::ContextItem(all - 1))
        .unwrap_or_else(|| {
            panic!(
                "the last row (`{last}`) is not in the map after the keyboard reached it — \
                 `hidden` says {} row(s) are not shown",
                all - map.context_rows.len()
            )
        });
    assert_eq!(
        map.hit_test(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5
        ),
        Hit::ContextItem(all - 1),
        "the last row is drawn at {:?} and its centre answers something else",
        spot.band
    );
    // And a real click on it is **taken**: the row is *Move to window…*, and
    // this process has **one** window, so the row is greyed and says why.
    // The click is spent on the menu and the menu stays open — a greyed row
    // is a row a person aimed at.
    assert!(
        app.menu_click((
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5
        )),
        "the menu did not take the click"
    );
    assert!(
        !app.modal_is_open(),
        "the greyed row opened no panel: {:?}",
        app.note()
    );
    assert!(
        app.context.is_some(),
        "and the menu is still open: the click was spent on it"
    );
}

/// The seven menus and the context menu all fit the size
/// [`every_visible_menu_row_is_hit_where_it_is_drawn`] measures at: a menu that
/// lost rows to the cap there would make that test weaker without failing it.
#[test]
fn every_menu_fits_the_size_this_file_measures_at() {
    let s = settings();
    let cfg = a_config(&s);
    let font = test_font();
    let m = a_measurer(&font, &cfg);
    let metrics = context_menu::MenuMetrics::for_chrome(&cfg, &m);
    let b = bindings();
    let window = chrome::layout(SIZE, &cfg).window;
    for label in chrome::MENU_ITEMS.iter() {
        let open = OpenMenu::open(label, (10.0, 24.0), &b, &MenuBarState::default())
            .expect("the bar's label opens a menu");
        let layout = context_menu::menu_layout((10.0, 24.0), &open.rows, metrics, &m, window, None);
        assert_eq!(
            layout.hidden, 0,
            "the {label} menu does not fit {SIZE:?} at the measured rows"
        );
    }
    let layout = context_menu::menu_layout(
        (40.0, 60.0),
        &context_menu::ITEMS,
        metrics,
        &m,
        window,
        None,
    );
    assert_eq!(
        layout.hidden, 0,
        "the terminal's 21-row menu does not fit {SIZE:?} at the measured rows"
    );
}

/// The state [`a_state`] builds, with the window's `Alt` fact chosen.
fn a_state_with_alt<'a>(
    menu: &'a [String],
    toolbar: &'a [emuterra_ui::chrome::ToolbarButton],
    bar: Option<&'a OpenMenu>,
    context: Option<&'a ContextMenuState>,
    hovered: Option<Hit>,
    alt_held: bool,
) -> ChromeState<'a> {
    let mut state = a_state(menu, toolbar, bar, context, hovered);
    state.alt_held = alt_held;
    state
}

/// The **bare** letter `c` — no `Alt` — translated by the window.
fn a_letter(c: char) -> emuterra_termcore::Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Character(c.to_string().into()),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// The one hairline that marks `letter` in `label`, or nothing.
fn underline_under(
    painted: &emuterra_termgpu::pipeline::Chrome,
    label: &emuterra_termgpu::pipeline::Label,
    letter: char,
    m: &Measurer,
) -> Vec<emuterra_termgpu::pipeline::Rect> {
    let byte = label
        .text
        .find(letter)
        .unwrap_or_else(|| panic!("`{}` does not carry `{letter}`", label.text));
    let glyph = &label.text[byte..byte + letter.len_utf8()];
    let x = label.x + m.width(&label.text[..byte]);
    let y = label.y + m.ascent() + 1.0;
    let w = m.width(glyph);
    painted
        .rects
        .iter()
        .filter(|r| {
            (r.x - x).abs() < 0.01
                && (r.y - y).abs() < 0.01
                && (r.w - w).abs() < 0.01
                && (r.h - 1.0).abs() < 0.01
        })
        .cloned()
        .collect()
}

/// **A row's letter is underlined while the menu that holds it is open** — at
/// the glyph's measured place — and the **bar's** seven keep F1's rule, `Alt`
/// held only.
///
/// A person who opened the menu with the **mouse** has `Alt` up and still has to
/// see what the rows answer to, so the rows' rule is "the panel is open". The
/// bar is always on the screen, so its rule is the other one: seven permanent
/// underlines would read as links.
///
/// The rows are chosen for their **position** in the label: `Close tab` answers
/// to its second letter and `Clear Scrollback and Screen` to the fifth, so a
/// painter that underlined the first glyph, or a constant offset, fails here.
/// The underline's `x` is the label's own `x` plus the face's advance over the
/// prefix, its `y` the label's line top plus `ascent` plus the hairline, its `w`
/// the glyph's advance and its height one pixel — the same arithmetic
/// [`chrome::paint`]'s mnemonic drawing uses, asked through the same measurer.
#[test]
fn a_row_s_mnemonic_is_underlined_while_its_menu_is_open() {
    let s = settings();
    let cfg = a_config(&s);
    let font = test_font();
    let l = chrome::layout(SIZE, &cfg);
    let m = a_measurer(&font, &cfg);
    let (menu, toolbar) = bar_texts();
    let b = bindings();

    let in_the_bar = |label: &emuterra_termgpu::pipeline::Label| {
        label.y >= l.menu_bar.y && label.y < l.menu_bar.y + l.menu_bar.h
    };

    // --- the menu bar's drop-down -----------------------------------------
    let open = OpenMenu::open(
        "Terminal",
        (10.0, l.menu_bar.y + l.menu_bar.h),
        &b,
        &MenuBarState::default(),
    )
    .expect("the Terminal menu");
    let row = open
        .rows
        .iter()
        .find(|row| row.label == "Close tab")
        .expect("the Terminal menu holds Close tab");
    let letter = row.mnemonic.expect("the row answers to a letter");
    assert_ne!(
        letter,
        row.label.chars().next().unwrap(),
        "the row's letter is its first, so a constant offset would pass"
    );
    for alt_held in [false, true] {
        let state = a_state_with_alt(&menu, &toolbar, Some(&open), None, None, alt_held);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let painted = chrome::paint(
            &font,
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        );
        let label = painted
            .labels
            .iter()
            .find(|label| label.text == "Close tab")
            .expect("the drop-down draws its row");
        assert_eq!(
            underline_under(&painted, label, letter, &m).len(),
            1,
            "the drop-down drew no hairline under `{letter}` with the menu open (Alt held: \
             {alt_held})"
        );
        // The **bar's** own rule is unchanged: its seven answer to Alt.
        let bar_label = painted
            .labels
            .iter()
            .find(|label| label.text == "Terminal" && in_the_bar(label))
            .expect("the bar draws Terminal");
        let bar_lines = underline_under(&painted, bar_label, 'T', &m);
        if alt_held {
            assert_eq!(
                bar_lines.len(),
                1,
                "the bar did not underline Terminal with Alt held"
            );
        } else {
            assert!(
                bar_lines.is_empty(),
                "the bar underlined Terminal with Alt up: that is the bar's rule, not the \
                 drop-down's"
            );
        }
    }

    // --- the context menu -------------------------------------------------
    use emuterra_ui::context_menu::MenuRow;
    let context = ContextMenuState::at((40.0, 60.0));
    let item = context_menu::ITEMS
        .iter()
        .find(|item| item.label_key == "context.clear-scrollback-and-screen")
        .expect("the terminal menu holds the row");
    let letter = item.mnemonic().expect("the row answers to a letter");
    let english = emuterra_session::tr!("context.clear-scrollback-and-screen");
    assert_ne!(
        letter,
        english.chars().next().unwrap(),
        "the row's letter is its first, so a constant offset would pass"
    );
    for alt_held in [false, true] {
        let state = a_state_with_alt(&menu, &toolbar, None, Some(&context), None, alt_held);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let painted = chrome::paint(
            &font,
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        );
        let label = painted
            .labels
            .iter()
            .find(|label| label.text == "Clear scrollback")
            .expect("the context menu draws its row");
        assert_eq!(
            underline_under(&painted, label, letter, &m).len(),
            1,
            "the context menu drew no hairline under `{letter}` with the menu open (Alt held: \
             {alt_held})"
        );
    }
}

/// **A bare letter reaches the context menu's row** — with `Alt` up, which is
/// the classic gesture — and a bare `Alt` press leaves the panel open.
///
/// The row is `Clear Scrollback and Screen`, whose letter is its fifth: a
/// look-up that only tried a label's first letter would miss it. The upper-case
/// press is made too, because the character winit reports follows the layout and
/// `Shift`.
#[test]
fn a_bare_letter_reaches_the_context_row() {
    use emuterra_ui::context_menu::MenuRow as _;
    let row = context_menu::ITEMS
        .iter()
        .position(|item| item.label_key == "context.clear-scrollback-and-screen")
        .expect("the terminal menu holds the row");
    let letter = context_menu::ITEMS[row]
        .mnemonic()
        .expect("the row answers to a letter");

    let mut app = an_app();
    app.refresh_hits(SIZE);
    app.open_context_menu((40.0, 60.0));
    for pressed in [letter, letter.to_ascii_uppercase()] {
        assert!(
            app.menu_key(a_letter(pressed)),
            "the menu did not take `{pressed}`"
        );
        assert_eq!(
            app.context.as_ref().and_then(|menu| menu.selected),
            Some(row),
            "`{pressed}` did not reach `Clear Scrollback and Screen`"
        );
        assert!(
            app.context.is_some(),
            "the menu closed on a row's letter instead of reaching the row"
        );
    }
    // A bare `Alt` press is `KeyCode::F(0)` (see the drop-down's own test); it
    // must not dismiss the panel whose underlines it lets a person read.
    let alt = emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::Alt),
        winit::keyboard::ModifiersState::ALT,
    );
    assert_eq!(alt.code, emuterra_termcore::KeyCode::F(0), "the sentinel");
    assert!(app.menu_key(alt), "the Alt press was not consumed");
    assert!(
        app.context.is_some(),
        "pressing Alt closed the menu whose letters it explains"
    );
    assert_eq!(
        app.context.as_ref().and_then(|menu| menu.selected),
        Some(row),
        "the Alt press moved the highlight"
    );
}

/// **Every row of all ten context-menu tables carries the rule's letter** — the
/// guarantee the measuring test gave while the tables were being written, now
/// kept as a committed test.
///
/// The rule: the first ASCII letter of the label that no earlier
/// row of the same table took, case-insensitively; a row that is not built gets
/// `None` (no shipped row is, today — the branch is the rule for the day one
/// returns). Within a table the letters are different. The measured letterless
/// rows are `Up` in the two SFTP menus: `U` is `Upload...` and `p` is `Upload
/// folder...`, and the label has no other letter.
#[test]
fn every_context_table_row_that_has_a_free_letter_carries_it() {
    use emuterra_ui::context_menu::{MenuRow as _, Rows};
    // Measured: every table but one is complete.
    let measured: [(Rows, &[&str]); 10] = [
        (Rows::Terminal, &[]),
        (Rows::Host, &[]),
        (Rows::HostNoKey, &[]),
        (Rows::FolderRotate, &[]),
        (Rows::FolderInstall, &[]),
        (Rows::TreeEmpty, &[]),
        (Rows::SftpRow, &["context.up"]),
        (Rows::SftpEmpty, &["context.up"]),
        (Rows::Tab, &[]),
        (Rows::Split, &[]),
    ];
    for (table, letterless) in measured {
        let mut taken: Vec<char> = Vec::new();
        for row in table.items() {
            // The rule is over the **English** label; the table holds the key.
            let label = english(row.label_key);
            let expected = if row.disabled() {
                None
            } else {
                label
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .find(|c| !taken.iter().any(|t| t.eq_ignore_ascii_case(c)))
            };
            assert_eq!(
                row.mnemonic(),
                expected,
                "{table:?} / `{label}` answers to {:?} and the rule gives {:?}",
                row.mnemonic(),
                expected
            );
            if let Some(letter) = row.mnemonic() {
                assert!(
                    label.contains(letter),
                    "{table:?} / `{label}` answers to `{letter}`, which its label does not carry"
                );
                taken.push(letter);
            }
        }
        // The table's letterless rows, measured: a letter silently given to one
        // of them (or taken from a row that has one) fails here.
        let without: Vec<&str> = table
            .items()
            .iter()
            .filter(|row| row.mnemonic().is_none())
            .map(|row| row.label())
            .collect();
        assert_eq!(without, letterless, "{table:?}'s rows with no letter");
        // And the letters within a table are different.
        let mut letters: Vec<char> = table
            .items()
            .iter()
            .filter_map(|row| row.mnemonic())
            .map(|letter| letter.to_ascii_lowercase())
            .collect();
        let count = letters.len();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(
            letters.len(),
            count,
            "{table:?} gives two rows the same letter: {letters:?}"
        );
    }
}

/// A floating panel's shadow darkens the page under it in every theme, the
/// light ones included.
#[test]
fn the_shadow_is_darker_than_the_page_in_every_theme() {
    for theme in emuterra_session::themes::names() {
        for scale in [1.0f32, 1.5, 2.0] {
            let mut s = settings();
            s.set("ui.theme", theme).expect("a theme");
            let cfg = ChromeConfig::from_settings_with_scale(&s, scale);
            let mut painted =
                emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 10.0, 10.0, 80, 40);
            painted.rects.clear();
            let panel = Band {
                x: 100.0,
                y: 100.0,
                w: 200.0,
                h: 120.0,
            };
            chrome::paint_popup_panel(&mut painted, &cfg, &panel);
            let shadow = painted.rects[0].color;
            for page in [cfg.surface_0, cfg.surface_1, cfg.sunken] {
                let a = shadow[3];
                let lum = |c: [f32; 4]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                let seen = lum(shadow) * a + lum(page) * (1.0 - a);
                assert!(
                    seen < lum(page) * 0.95,
                    "{theme}: the shadow reads {seen:.3} over a page of {:.3}",
                    lum(page)
                );
            }
        }
    }
}
