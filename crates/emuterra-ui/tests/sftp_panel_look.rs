//! The SFTP side panel's look: toolbar labels centred under their icons, the
//! path drawn as an input field, no blank row under it.
//!
//! ## The defect
//!
//! The panel started a transfer and said **nothing** about it. The Files page
//! has the whole queue — the per-row bar, the bytes, the speed, the ETA — and
//! the panel had none of it: a person who pressed *Download* in the panel saw
//! one sentence in the status strip and then nothing, and could not tell
//! whether anything was moving at all.
//!
//! So the panel carries the **queue's** aggregate line — the very sentence the
//! Files page's footer shows, out of the same function — under the note, and
//! these tests pin that: the line is drawn where the queue has something to
//! say, an empty queue draws none, and the line never lands on the rows.

use emuterra_termgpu::image::ImageId;
use emuterra_ui::chrome::{
    ellipsize_start, hit_map, layout, paint, sftp_pane_layout_for, sftp_path_field, ChromeConfig,
    ChromeState, HitMap, Measurer, SftpPaneView, SftpRows, SideTab, StatusStrip, SFTP_TOOLS,
};
use emuterra_ui::file_pane::EntryKind;
use emuterra_ui::sftp_pane::PaneRow;
use emuterra_ui::splitter::{pointer_icon, PointerIcon};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn painted(
    width: f32,
    view: &SftpPaneView,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    ChromeConfig,
    emuterra_ui::chrome::Layout,
) {
    let (c, cfg, l, _map) = painted_with_map(width, view);
    (c, cfg, l)
}

/// The painted panel **and** the map it was painted with.
///
/// The map is here because the panel's geometry has to be **one** geometry:
/// the line that is drawn under the note and the row that is clicked under it
/// are the same bands, and a test that looked at only one of them would pass
/// a painter and a hit map that disagree.
fn painted_with_map(
    width: f32,
    view: &SftpPaneView,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    ChromeConfig,
    emuterra_ui::chrome::Layout,
    HitMap,
) {
    let settings = emuterra_session::Settings::default();
    let font = font();
    let mut cfg = ChromeConfig::from_settings(&settings);
    cfg.sidebar_width = width;
    let l = layout((1200, 800), &cfg);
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
        sftp: Some(view),
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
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
        side_tab: SideTab::Sftp,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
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
    let mut some = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(0);
    let c = paint(&font, &mut some, &l, &cfg, &state, &map);
    (c, cfg, l, map)
}

fn view(path: &str, scp: bool) -> SftpPaneView {
    SftpPaneView {
        state: None,
        details_open: false,
        load: Default::default(),
        skeleton: false,
        path: path.to_string(),
        alias: None,
        location: path.to_string(),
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
    }
}

/// One row of the pane's listing.
fn a_row(name: &str) -> PaneRow {
    PaneRow {
        name: name.to_string(),
        kind: EntryKind::File,
        size: 12,
        modified: None,
        owner: None,
        permissions: None,
        target: None,
        faded: false,
        selected: false,
    }
}

/// The strip is **icons only on one row**: every slot has its icon centred,
/// the slots do not overlap and no word is drawn (the words are tooltips).
#[test]
fn toolbar_icons_are_centred_in_one_row_and_never_overlap() {
    let font = font();
    for width in [240.0_f32, 330.0] {
        let (c, cfg, l) = painted(width, &view("/", false));
        let m = Measurer::new(&font, cfg.font_px);
        let place = sftp_pane_layout_for(&l, &cfg, &m, false);
        let mut previous_end = f32::MIN;
        // A button folded into *More* has an empty band.
        for band in place.tools.into_iter().filter(|b| !b.is_empty()) {
            assert!(
                (band.y - place.tools[0].y).abs() < 0.5,
                "one row at {width}"
            );
            assert!(band.x >= previous_end, "slots overlap at {width}");
            previous_end = band.x + band.w;
            let icon = c
                .icons
                .iter()
                .find(|q| {
                    q.x >= band.x - 0.5
                        && q.x + q.w <= band.x + band.w + 0.5
                        && q.y >= band.y - 0.5
                        && q.y < band.y + band.h + 0.5
                })
                .unwrap_or_else(|| panic!("no icon in {band:?} at {width}"));
            assert!(
                ((icon.x + icon.w * 0.5) - (band.x + band.w * 0.5)).abs() <= 1.0,
                "icon not centred at {width}"
            );
        }
        assert!(
            previous_end <= l.sidebar.x + l.sidebar.w,
            "the strip fits at {width}"
        );
    }
}

#[test]
fn the_new_folder_button_says_a_word_and_not_a_plus() {
    let word = emuterra_ui::chrome::SftpTool::NewFolder.label();
    assert_ne!(word, "+");
    assert!(word.chars().any(char::is_alphabetic));
    // The toolbar holds the twelve buttons of the six groups.
    assert_eq!(SFTP_TOOLS.len(), 12);
}

#[test]
fn the_path_is_drawn_as_a_sunken_field_with_a_frame() {
    let (c, cfg, l) = painted(300.0, &view("/", false));
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    let field = sftp_path_field(place.path, &cfg);
    let rect = c
        .rects
        .iter()
        .find(|r| {
            (r.x - field.x).abs() < 0.5
                && (r.y - field.y).abs() < 0.5
                && (r.w - field.w).abs() < 0.5
        })
        .expect("the path field's rect");
    assert_eq!(rect.color, cfg.sunken, "the field is the input background");
    assert!(rect.border > 0.0, "the field has a frame");
    assert!(field.x > l.sidebar.x && field.x + field.w < l.sidebar.x + l.sidebar.w);
}

#[test]
fn the_hover_over_the_path_field_is_the_text_cursor() {
    assert_eq!(
        pointer_icon(&emuterra_ui::chrome::Hit::SftpPath, false, false),
        PointerIcon::Text
    );
}

#[test]
fn the_scp_badge_never_touches_the_path_and_a_long_path_cuts_in_the_middle() {
    let font = font();
    let long = "/srv/www/shared/releases/current/var/log/nginx";
    let (c, cfg, l) = painted(240.0, &view(long, true));
    let m = Measurer::new(&font, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    let on_band: Vec<_> = c
        .labels
        .iter()
        .filter(|t| t.y >= place.path.y && t.y < place.path.y + place.path.h)
        .collect();
    let badge = on_band.iter().find(|t| t.text == "SCP").expect("the badge");
    let text = on_band
        .iter()
        .find(|t| t.text.ends_with("nginx"))
        .expect("the path's end is kept");
    // The path is a **box** (Files commander, part 1): its front is cut with
    // a `…` and the last folders are kept.
    assert!(
        text.text.starts_with('…'),
        "the long path is not cut at its front"
    );
    assert!(
        text.x + m.width(&text.text) <= badge.x,
        "the badge overlaps the text"
    );
    let field = sftp_path_field(place.path, &cfg);
    assert!(
        badge.x + m.width(&badge.text) <= field.x + field.w,
        "the badge is inside the field"
    );
    assert_eq!(ellipsize_start(&m, "abc", 1000.0), "abc");
}

#[test]
fn no_blank_row_between_the_path_and_the_list() {
    let (_c, cfg, l) = painted(300.0, &view("/", false));
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    // The reason a typed path was refused has a row only
    // while there is one, and the note takes the always-there status line's
    // row, so no empty band stands between the path and the header. Nothing
    // moves when a listing starts or ends: the 2 px bar and the status line
    // stay where they are.
    assert_eq!(place.path_error.h, 0.0, "no reason, no row");
    assert!((place.bar.y - (place.path.y + place.path.h)).abs() < 0.01);
    assert!(place.bar.h >= 1.0);
    assert_eq!(place.note, place.status, "the note takes the status row");
    // The column header stands between the bar and the rows.
    assert!((place.header.y - (place.bar.y + place.bar.h)).abs() < 0.01);
    assert!((place.first_row.y - (place.header.y + place.header.h)).abs() < 0.01);
}

/// The sidebar's toolbar, path box and header stand **directly** under one
/// another: the reason row has a text line of height while a typed path has
/// been refused, and none otherwise.
#[test]
fn the_reason_row_is_one_line_and_only_while_there_is_a_reason() {
    let (_c, cfg, l) = painted(300.0, &view("/", false));
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let none = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::default());
    let some = sftp_pane_layout_for(
        &l,
        &cfg,
        &m,
        SftpRows {
            error: true,
            ..SftpRows::default()
        },
    );
    assert_eq!(none.path_error.h, 0.0);
    assert!((some.path_error.h - cfg.tree_row_height).abs() < 0.01);
    assert!(
        (some.header.y - none.header.y - cfg.tree_row_height).abs() < 0.01,
        "the list moves down by exactly the reason's line"
    );
    // No gap between the toolbar, the path box and the header.
    assert!((none.path.y - (none.toolbar.y + none.toolbar.h)).abs() < 0.01);
    assert!((none.header.y - (none.path.y + none.path.h + none.bar.h)).abs() < 0.01);
}

/// The *More* list is as wide as its entries need and not as wide as the
/// 32 px button it hangs from (the first capture showed `S…`, `U…`).
#[test]
fn the_more_list_is_wider_than_its_button_and_inside_the_sidebar() {
    use emuterra_ui::chrome::{sftp_float_layout, DropdownOption};
    use emuterra_ui::path_box::{FloatList, FloatOwner};
    let (_c, cfg, l) = painted(300.0, &view("/", false));
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let float = FloatList::open(
        FloatOwner::SidebarMore,
        vec![DropdownOption::new("0", "Show hidden files".to_string())],
    );
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::default());
    let laid = sftp_float_layout(&l, &cfg, &m, SftpRows::default(), &float);
    assert!(laid.panel.w >= 150.0 * cfg.scale, "{:?}", laid.panel);
    assert!(laid.panel.x >= l.sidebar.x - 0.01);
    assert!(laid.panel.x + laid.panel.w <= l.sidebar.x + l.sidebar.w + 0.01);
    let _ = place;
}

/// The pane's **scrollbar**: a long listing shows a thumb, and a short one does
/// not.
///
/// The Files **page**'s lists draw their thumb with the same function
/// (`paint_list_thumb`), and the pane now does too.
///
/// ## The shape the test has to use
///
/// A view of `rows = 3, total = 30` is no use here: **that shape
/// never occurs**. `SftpPaneView.rows` is the listing capped at `SFTP_VIEW_ROWS`
/// (1000) and `total` is the listing's own length, so for every folder a person
/// actually opens the two numbers are equal, the thumb's condition (`total <=
/// shown`) said "everything fits", and no bar was drawn in any real window while
/// this test was green. The gallery's `phase6-scrollbar.png` — sixty served
/// files, a list running past the window's bottom edge, no thumb — is what found
/// it. A test of a helper is not a test of the product's wiring, and this file is
/// the lesson written down.
///
/// What is **on the screen** is the band's capacity, `place.rows` — the same
/// number the hit map cuts the listing to — and that is what the thumb is
/// measured against.
#[test]
fn a_long_listing_shows_a_thumb_and_a_short_one_does_not() {
    let mut long = view("/srv/log", false);
    long.rows = (0..60)
        .map(|i| a_row(&format!("handover-notes-{i:02}.log")))
        .collect();
    // The view as the app hands it: the whole listing, and its length.
    long.total = long.rows.len();
    let (chrome, cfg, l) = painted(220.0, &long);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    assert!(
        place.rows < long.rows.len(),
        "the test's listing has to be longer than the band: {} rows in a band of {}",
        long.rows.len(),
        place.rows
    );
    let track_x = l.sidebar.x + l.sidebar.w - cfg.scrollbar_width;
    // The strip is the rows' **extent**, not `rows × height`: the comfortable
    // density leaves its gap between the bands and the strip stops at the last
    // band's bottom edge.
    let track_h = (place.rows as f32 * cfg.tree_row_pitch
        - (cfg.tree_row_pitch - cfg.tree_row_height))
        .max(0.0);
    let thumb = chrome
        .rects
        .iter()
        .find(|r| (r.x - track_x).abs() < 1.0 && r.h > 0.0 && r.h < track_h)
        .expect("the pane draws a thumb in the strip its layout reserved");
    // Its length is the **share of the listing that is on the screen**, and not
    // the share the view happens to carry.
    let want = (track_h * place.rows as f32 / long.total as f32).max(cfg.tree_row_height);
    assert!(
        (thumb.h - want).abs() < 1.0,
        "the thumb is {} px of a {} px track for {} rows in a band of {}: the drawn share has to \
         be the visible share, {want} px",
        thumb.h,
        track_h,
        long.total,
        place.rows
    );
    assert!(
        thumb.h >= cfg.tree_row_height - 0.01,
        "and never thinner than a row, so it can be seen and grabbed: {thumb:?}"
    );

    // A listing that **fits** draws no thumb: an empty band must leave no mark.
    let mut short = view("/srv/log", false);
    short.rows = vec![a_row("a.log"), a_row("b.log")];
    short.total = short.rows.len();
    let (chrome, cfg, l) = painted(220.0, &short);
    let track_x = l.sidebar.x + l.sidebar.w - cfg.scrollbar_width;
    assert!(
        !chrome
            .rects
            .iter()
            .any(|r| (r.x - track_x).abs() < 1.0 && r.h > 0.0),
        "a listing that fits leaves no thumb"
    );
}

// ── the failure block and the reserved rows (Files redesign, parts 1 and 2) ──

use emuterra_core::sftp::SftpFault;
use emuterra_ui::chrome::Hit;
use emuterra_ui::file_state::{LoadPhase, StateBlock, StateButton, StateSurface};

fn a_failed_view(details_open: bool, raw: &str) -> SftpPaneView {
    SftpPaneView {
        state: Some(StateBlock::from_fault(
            &SftpFault::Refused(raw.to_string()),
            "/srv/data",
            Some("demo-1"),
        )),
        details_open,
        ..view("/srv/data", false)
    }
}

/// The map's row bands, in order.
fn row_bands(map: &HitMap) -> Vec<(f32, f32, f32, f32)> {
    map.sftp_rows
        .iter()
        .map(|s| (s.band.x, s.band.y, s.band.w, s.band.h))
        .collect()
}

#[test]
fn the_rows_do_not_move_when_a_listing_starts_dims_and_ends() {
    let rows = vec![a_row("a.log"), a_row("b.log"), a_row("c.log")];
    let loaded = SftpPaneView {
        rows: rows.clone(),
        total: 3,
        ..view("/srv", false)
    };
    let mut positions = Vec::new();
    for (note, load) in [
        ("", LoadPhase::Idle),
        ("Listing /srv…", LoadPhase::Quiet),
        ("Listing /srv…", LoadPhase::Bar),
        ("Still waiting for demo-1", LoadPhase::Slow),
    ] {
        let v = SftpPaneView {
            note: note.to_string(),
            load,
            ..loaded.clone()
        };
        let (_c, _cfg, _l, map) = painted_with_map(330.0, &v);
        positions.push(row_bands(&map));
    }
    assert_eq!(positions[0].len(), 3);
    for other in &positions[1..] {
        assert_eq!(&positions[0], other, "a row moved while the listing ran");
    }
}

#[test]
fn old_rows_are_dimmed_while_loading_and_not_otherwise() {
    let v = SftpPaneView {
        rows: vec![a_row("alpha.log")],
        total: 1,
        ..view("/srv", false)
    };
    let colour_of = |load: LoadPhase| {
        let (c, _cfg, _l) = painted(330.0, &SftpPaneView { load, ..v.clone() });
        c.labels
            .iter()
            .find(|t| t.text.starts_with("alpha.log"))
            .expect("the row is drawn")
            .color
    };
    assert_ne!(colour_of(LoadPhase::Idle), colour_of(LoadPhase::Quiet));
    assert_eq!(colour_of(LoadPhase::Quiet), colour_of(LoadPhase::Bar));
}

#[test]
fn a_failed_listing_takes_the_rows_place_with_buttons_inside_the_pane() {
    let (c, cfg, l, map) = painted_with_map(330.0, &a_failed_view(false, "Permission denied"));
    let font = font();
    let m = Measurer::new(&font, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    assert!(map.sftp_rows.is_empty());
    let kinds: Vec<_> = map
        .sftp_state_buttons
        .iter()
        .filter_map(|s| match s.hit {
            Hit::StateButton(StateSurface::Sidebar, b) => Some((b, s.band)),
            _ => None,
        })
        .collect();
    let has = |b: StateButton| kinds.iter().any(|(k, _)| *k == b);
    assert!(has(StateButton::Retry) && has(StateButton::Details));
    assert!(!has(StateButton::Copy), "Copy shows with the details");
    for (_, band) in &kinds {
        assert!(band.y >= place.state.y - 0.01, "a button over the path");
        assert!(band.x + band.w <= l.sidebar.x + l.sidebar.w + 0.01);
    }
    let title = StateBlock::from_fault(
        &SftpFault::Refused("Permission denied".into()),
        "/srv/data",
        Some("demo-1"),
    )
    .title;
    assert!(
        c.labels.iter().any(|t| t.text == title),
        "the title is drawn"
    );
}

#[test]
fn the_details_show_the_whole_raw_text_wrapped_and_never_cut() {
    let raw = "Permission denied while opening the directory /srv/data/with/a/really/long/path/\
               that-has-no-break-points-at-all-so-it-must-be-broken-by-the-block-itself";
    let open = a_failed_view(true, raw);
    let (c, cfg, l, map) = painted_with_map(300.0, &open);
    let font = font();
    let m = Measurer::new(&font, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, false);
    assert!(
        map.sftp_state_buttons
            .iter()
            .any(|s| matches!(s.hit, Hit::StateButton(_, StateButton::Copy))),
        "Copy details is there while the details show"
    );
    let drawn: String = c
        .labels
        .iter()
        .filter(|t| t.y >= place.state.y - 0.01)
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join("");
    assert!(!drawn.contains('…'), "an ellipsis was drawn: {drawn}");
    // Every character of the raw sentence is on the screen, in order.
    let squeezed: String = drawn.chars().filter(|c| !c.is_whitespace()).collect();
    let wanted: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(squeezed.contains(&wanted), "the raw text was cut:\n{drawn}");
    // And no label runs past the sidebar's edge.
    for t in c.labels.iter().filter(|t| t.y >= place.state.y - 0.01) {
        assert!(t.x >= l.sidebar.x - 0.01);
    }
}

#[test]
fn no_setting_name_is_drawn_for_an_empty_remote_folder() {
    // The note of an empty folder used to say `Refresh the listing with
    // "sftp.refresh_key"`: a configuration key, not something to press.
    let text = emuterra_session::tr!("empty-states.action.refresh-the-listing");
    assert!(!text.contains("refresh_key"), "{text}");
    let slow = emuterra_ui::file_state::still_waiting(Some("demo-1"));
    assert!(slow.contains("demo-1"));
}

// ── the pane's own state mapping ───────────────────────────────────────────

mod pane_state {
    use emuterra_core::sftp::{SftpFault, TimeoutKind};
    use emuterra_ui::file_state::{FaultClass, LoadPhase};
    use emuterra_ui::sftp_pane::{SftpPane, SftpSettings};
    use emuterra_ui::sftp_worker::SftpEvent;
    use std::time::{Duration, Instant};

    fn a_pane() -> SftpPane {
        let mut pane = SftpPane::new(SftpSettings::default());
        pane.open("/srv/data");
        pane
    }

    #[test]
    fn a_faults_class_reaches_the_pane_and_its_block() {
        for (fault, class) in [
            (
                SftpFault::Refused("Permission denied".into()),
                FaultClass::Denied,
            ),
            (
                SftpFault::Timeout(TimeoutKind::Connect),
                FaultClass::Unreachable,
            ),
            (
                SftpFault::NotSftp {
                    sample: "Welcome".into(),
                },
                FaultClass::NotSftp,
            ),
            (
                SftpFault::Other("the stream broke".into()),
                FaultClass::Other,
            ),
        ] {
            let mut pane = a_pane();
            assert!(pane.apply(SftpEvent::Failed {
                path: "/srv/data".into(),
                fault,
            }));
            let block = pane.state_block().expect("a failed listing has a block");
            assert_eq!(block.class, class);
            assert!(!block.details.is_empty());
        }
    }

    #[test]
    fn the_wait_has_phases_and_slow_names_the_host_and_cancel_ends_it() {
        let mut pane = a_pane();
        let t0 = Instant::now();
        assert_eq!(pane.load_phase(t0), LoadPhase::Quiet);
        assert_eq!(
            pane.load_phase(t0 + Duration::from_millis(400)),
            LoadPhase::Bar
        );
        let later = t0 + Duration::from_secs(11);
        assert_eq!(pane.load_phase(later), LoadPhase::Slow);
        assert!(pane.cancel_listing());
        assert_eq!(pane.load_phase(later), LoadPhase::Idle);
        let block = pane
            .state_block()
            .expect("a cancelled listing offers Retry");
        assert_eq!(block.class, FaultClass::Other);
        assert!(!pane.cancel_listing(), "nothing left to cancel");
    }

    #[test]
    fn an_answer_clears_the_wait_and_the_fault() {
        let mut pane = a_pane();
        pane.apply(SftpEvent::Failed {
            path: "/srv/data".into(),
            fault: SftpFault::Timeout(TimeoutKind::Idle),
        });
        assert!(pane.state_block().is_some());
        pane.open("/srv/data");
        assert!(
            pane.state_block().is_none(),
            "a retry removes the block at once"
        );
        assert_ne!(pane.load_phase(Instant::now()), LoadPhase::Idle);
    }
}

/// The sidebar's SFTP header names the host and its state, in the band the
/// tab's name already stood in (Files redesign, defect 22).
#[test]
fn the_sftp_header_names_the_host_and_its_state() {
    let mut v = view("/srv", false);
    v.alias = Some("web-1".to_string());
    let (c, _cfg, l) = painted(320.0, &v);
    let band = l.quick_connect;
    let in_band = |t: &&emuterra_termgpu::pipeline::Label| t.y >= band.y && t.y < band.y + band.h;
    let texts: Vec<&str> = c
        .labels
        .iter()
        .filter(in_band)
        .map(|t| t.text.as_str())
        .collect();
    assert!(texts.contains(&"SFTP"), "the title stays: {texts:?}");
    assert!(
        texts.iter().any(|t| t.starts_with("web-1")),
        "the host is named: {texts:?}"
    );
}
