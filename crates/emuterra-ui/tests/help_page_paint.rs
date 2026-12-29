//! The **Help page**'s painting.
//!
//! ## What this file is for
//!
//! The page's own tests are about its **model** — the rows, the search and the
//! scroll — and nothing else in the tree proves that the page is **drawn** at
//! all: a painter that drew nothing would pass every one of them.
//!
//! So this file paints the page and reads the picture back:
//!
//! * the **rows** are drawn, with their keys and their actions;
//! * the **headings** are drawn above the first row of each section;
//! * the **foot** says how many rows are below — the table is longer than
//!   the band, and a table that stops for no visible reason is a table a
//!   person reads as complete;
//! * the **scroll** moves the drawn rows, and the rows that are scrolled out
//!   are **not** drawn.

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, ChromeConfig, ChromeState};

/// The window's size.
const SIZE: (u32, u32) = (1200, 800);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's layout and its configuration.
fn layout_and_config() -> (chrome::Layout, ChromeConfig) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout(SIZE, &cfg);
    (l, cfg)
}

/// The bindings the window would have with the default settings.
fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&Settings::default()).expect("the bindings parse")
}

/// The painted page, its layout and the words it drew.
fn paint_the_page(
    scroll: usize,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    chrome::HelpPageLayout,
    Vec<String>,
) {
    paint_the_page_with(scroll, None, emuterra_ui::help_page::HelpRegion::Rows, "")
}

/// The painted page, with a **selection** and a **query**.
fn paint_the_page_with(
    scroll: usize,
    selected: Option<usize>,
    focus: emuterra_ui::help_page::HelpRegion,
    query: &str,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    chrome::HelpPageLayout,
    Vec<String>,
) {
    paint_the_page_sized(SIZE, scroll, selected, focus, query)
}

/// The same, in a window of any size.
fn paint_the_page_sized(
    size: (u32, u32),
    scroll: usize,
    selected: Option<usize>,
    focus: emuterra_ui::help_page::HelpRegion,
    query: &str,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    chrome::HelpPageLayout,
    Vec<String>,
) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout(size, &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);

    let mut page = emuterra_ui::help_page::HelpPage::new();
    let rows = emuterra_ui::help_page::binding_rows(&bindings());
    if !query.is_empty() {
        page.set_query(query, &rows);
    }
    page.set_focus(focus);
    if let Some(index) = selected {
        page.select(index);
    }
    let total = page.lines(&rows).len();
    page.scroll_by(total, scroll as isize);
    let view = page.view(rows);
    let layout = chrome::help_page_layout(l.terminal, &cfg, &m, &view);

    let state = a_state(&view, &layout);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let words = painted
        .labels
        .iter()
        .map(|label| label.text.clone())
        .collect::<Vec<_>>();
    (painted, layout, words)
}

/// A window with **nothing** open but the page.
fn a_state<'a>(
    view: &'a emuterra_ui::help_page::HelpPageView,
    layout: &'a chrome::HelpPageLayout,
) -> ChromeState<'a> {
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: Some(chrome::HelpPageView { page: view, layout }),
        menu: &[],
        alt_held: false,
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        sftp: None,
        tunnels: None,
        macros: None,
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        tab_scroll: 0,
        tiles: None,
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
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
        side_tab: chrome::SideTab::Sessions,
        dividers: &[],
        pane_bands: &[],
        scrollbar: chrome::Scrollbar {
            history: 0,
            rows: 0,
            viewport_top: 0,
            unseen: 0,
            visible: false,
        },
        search: None,
        modal: None,
    }
}

/// The page's **rows** are drawn — with their keys and their actions.
#[test]
fn the_rows_are_drawn() {
    let (_painted, _layout, words) = paint_the_page(0);
    let all = words.join("\n");
    assert!(
        all.contains("New tab"),
        "the first row of the table is drawn:\n{all}"
    );
    assert!(
        all.contains("Ctrl+Shift+T"),
        "and its key is the person's own:\n{all}"
    );
}

/// The **headings** are drawn above the first row of each section.
#[test]
fn the_headings_are_drawn() {
    let (_painted, _layout, words) = paint_the_page(0);
    let all = words.join("\n");
    assert!(
        all.contains("Keyboard"),
        "the keyboard's heading is drawn:\n{all}"
    );
    // The rows breathe (28 px pitch), so the mouse's heading is
    // below the fold of the first page: scroll to find it.
    let seen = (0..120)
        .step_by(4)
        .any(|scroll| paint_the_page(scroll).2.iter().any(|w| w == "Mouse"));
    assert!(seen, "and the mouse's: no page of the scroll draws it");
}

/// The foot says how many rows are **below**.
///
/// The table is longer than the band, and a table that stops for no visible
/// reason is a table a person reads as complete.
#[test]
fn the_foot_says_how_many_rows_are_below() {
    let (_painted, layout, words) = paint_the_page(0);
    let all = words.join("\n");
    assert!(
        layout.total > layout.visible,
        "the table is longer than the band: {} lines, {} visible",
        layout.total,
        layout.visible
    );
    let below = layout.total - layout.visible;
    assert!(
        all.contains(&below.to_string()),
        "the foot names what is below ({below} rows):\n{all}"
    );
}

/// The **selected** row is marked — the window's own plate and focus ring.
///
/// A selection nobody can see is a selection of nothing: the person presses
/// `Down` and cannot tell which row the page is on.
#[test]
fn the_selected_row_is_marked() {
    let (painted, layout, _words) =
        paint_the_page_with(0, Some(0), emuterra_ui::help_page::HelpRegion::Rows, "");
    let band = layout
        .lines
        .iter()
        .find_map(|(entry, band)| match entry {
            emuterra_ui::help_page::HelpLine::Row(index) if *index == 0 => Some(*band),
            _ => None,
        })
        .expect("the first row is drawn");
    let cfg = layout_and_config().1;
    assert!(
        painted.rects.iter().any(|rect| {
            rect.border > 0.0
                && rect.border_color == cfg.accent
                && (rect.x - band.x).abs() < 2.0
                && (rect.y - band.y).abs() < 2.0
                && (rect.w - band.w).abs() < 2.0
                && (rect.h - band.h).abs() < 2.0
        }),
        "the selected row wears the window's focus ring: {band:?}"
    );
}

/// A search with **no hits** says so.
///
/// An empty table and a table that found nothing look the same on the
/// screen, and a person who typed a chord and sees nothing would think the
/// page is broken.
#[test]
fn a_search_with_no_hits_says_so() {
    let (_painted, _layout, words) = paint_the_page_with(
        0,
        None,
        emuterra_ui::help_page::HelpRegion::Search,
        "zzzz nothing matches this",
    );
    let all = words.join("\n");
    assert!(
        all.contains("zzzz nothing matches this"),
        "the page says what it did not find:\n{all}"
    );
}

/// The **scroll** moves the drawn rows.
#[test]
fn the_scroll_moves_the_drawn_rows() {
    let (_painted, _layout, top) = paint_the_page(0);
    let (_painted, _layout, scrolled) = paint_the_page(20);
    assert_ne!(
        top, scrolled,
        "the page scrolled and the picture did not change: the rows are the same"
    );
    let top_all = top.join("\n");
    let scrolled_all = scrolled.join("\n");
    assert!(
        !top_all.contains("New tab") || !scrolled_all.contains("New tab"),
        "the first row is not on the screen in both places:\n{scrolled_all}"
    );
}

/// At 640x480 the About link and "N more rows below" were drawn on the same pixels.
#[test]
fn the_about_link_and_the_more_rows_note_do_not_overlap_in_a_small_window() {
    let (painted, _layout, _words) = paint_the_page_sized(
        (640, 480),
        0,
        None,
        emuterra_ui::help_page::HelpRegion::Rows,
        "",
    );
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let note = painted
        .labels
        .iter()
        .find(|l| l.text.contains("more rows below"))
        .expect("the note is drawn");
    let about = painted
        .labels
        .iter()
        .find(|l| l.text.starts_with("About this") || l.text.starts_with("Keyboard shortcuts"))
        .expect("the About link is drawn");
    assert!(
        about.x + m.width(&about.text) <= note.x,
        "the link ({} + {}) runs into the note at {}",
        about.x,
        m.width(&about.text),
        note.x
    );
}

/// The page's rows keep the design system's **16 px** from the pane's edge.
///
/// The unified design system: a page has 16 px of padding, and a row of text
/// that touches the pane's edge is text the window reads as a caption and not
/// as a page.
#[test]
fn the_pages_rows_keep_sixteen_pixels_from_the_edge() {
    let (painted, layout, _words) = paint_the_page(0);
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let pad = cfg.units(4.0);
    let row = painted
        .labels
        .iter()
        .find(|label| label.x > layout.rows.x)
        .expect("the page draws a row");
    assert!(
        row.x - layout.rows.x >= pad - 0.5,
        "the row starts at {}, {} px from the pane's edge ({}): the page has no padding",
        row.x,
        row.x - layout.rows.x,
        layout.rows.x
    );
}

/// The Help page has a **title** and a **search field with its icon**.
///
/// The unified design system: a page has a **title** at its top-left and the
/// Help page's search is "the field component with its icon".
#[test]
fn the_help_page_has_a_title_and_a_search_icon() {
    let (painted, layout, _words) = paint_the_page(0);
    // The **title**, in the strong face and at the top-left.
    let title = painted
        .labels
        .iter()
        .find(|label| label.text == "Help")
        .expect("the page's title is drawn");
    assert!(
        title.x <= layout.search.x + 8.0,
        "the title is not at the page's top-left: {:?}",
        title
    );
    assert!(
        title.y < layout.search.y + 1.0,
        "the title is not above the search: {:?} and {:?}",
        title,
        layout.search
    );
    // The **icon** inside the well, and the text after it.
    let icon = layout.search_icon;
    assert!(icon.w >= 12.0, "the search icon is {} px wide", icon.w);
    assert!(
        layout.search_text.x >= icon.x + icon.w - 0.5,
        "the search's text starts at {} and the icon ends at {}",
        layout.search_text.x,
        icon.x + icon.w
    );
}

/// The search fields of the Help page and of the table pages are the shared
/// field, keep a gap to what follows, and the foot link is a whole button.
#[test]
fn the_page_search_fields_are_framed_and_the_about_link_is_a_button() {
    use emuterra_ui::look::FormTokens;
    for theme in emuterra_session::themes::names() {
        for scale in [1.0f32, 1.5, 2.0] {
            let mut settings = Settings::default();
            settings.set("ui.theme", theme).expect("a theme");
            let cfg = ChromeConfig::from_settings_with_scale(&settings, scale);
            let tokens = FormTokens::from(&cfg);
            let size = ((1200.0 * scale) as u32, (800.0 * scale) as u32);
            let l = chrome::layout(size, &cfg);
            let font = a_font();
            let m = chrome::Measurer::new(&font, cfg.font_px);
            let page = emuterra_ui::help_page::HelpPage::new();
            let view = page.view(emuterra_ui::help_page::binding_rows(&bindings()));
            let layout = chrome::help_page_layout(l.terminal, &cfg, &m, &view);
            assert!(
                layout.rows.y >= layout.search.y + layout.search.h + tokens.button_gap - 0.1,
                "{theme} at {scale}: the rows touch the search field"
            );
            assert!(
                (layout.about.h - tokens.button_h).abs() < 0.1,
                "{theme} at {scale}: the About link is {} px high",
                layout.about.h
            );
            let state = a_state(&view, &layout);
            let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
            let painted = chrome::paint(
                &font,
                &mut emuterra_ui::icons::no_icons(),
                &l,
                &cfg,
                &state,
                &map,
            );
            let framed = |rects: &[emuterra_termgpu::pipeline::Rect], y: f32| {
                rects.iter().any(|r| {
                    r.color == tokens.field_fill
                        && r.border == tokens.hairline
                        && (r.y - y).abs() < 0.1
                })
            };
            assert!(
                framed(&painted.rects, layout.search_well.y),
                "{theme} at {scale}: the Help search has no field frame"
            );
        }
    }
}

/// *About this build* shows a long label or value whole, on as many lines as
/// it takes.
#[test]
fn long_build_facts_wrap_whole() {
    use emuterra_ui::help::{AboutFact, AboutSection};
    let path =
        "/home/a-person-with-a-long-name/.config/emuterra/profiles/the-second-one/settings.toml";
    for scale in [1.0f32, 1.5, 2.0] {
        let cfg = ChromeConfig::from_settings_with_scale(&Settings::default(), scale);
        let size = ((900.0 * scale) as u32, (700.0 * scale) as u32);
        let l = chrome::layout(size, &cfg);
        let font = a_font();
        let m = chrome::Measurer::new(&font, cfg.font_px);
        let mut page = emuterra_ui::help_page::HelpPage::new();
        page.set_about(vec![
            AboutFact {
                section: AboutSection::Build,
                label: "Settings file".into(),
                value: path.into(),
            },
            AboutFact {
                section: AboutSection::Build,
                label: "Logs".into(),
                value: "short".into(),
            },
        ]);
        page.set_about_open(true);
        let view = page.view(Vec::new());
        let layout = chrome::help_page_layout(l.terminal, &cfg, &m, &view);
        let state = a_state(&view, &layout);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let painted = chrome::paint(
            &font,
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        );
        let inside: Vec<_> = painted
            .labels
            .iter()
            .filter(|t| t.x >= layout.rows.x && t.y >= layout.rows.y && t.y < layout.about.y)
            .collect();
        let all: String = inside.iter().map(|t| t.text.as_str()).collect();
        assert!(all.contains(path), "at {scale}: the path is cut: {all}");
        for t in &inside {
            assert!(
                t.x + m.width(&t.text) <= layout.rows.x + layout.rows.w + 0.5,
                "at {scale}: {:?} runs off the page",
                t.text
            );
        }
        let logs = inside
            .iter()
            .find(|t| t.text == "Logs")
            .expect("the next fact");
        let last = inside
            .iter()
            .filter(|t| path.ends_with(t.text.as_str()))
            .map(|t| t.y)
            .fold(0.0, f32::max);
        assert!(
            logs.y > last,
            "at {scale}: the next fact lies over the path"
        );
    }
}
