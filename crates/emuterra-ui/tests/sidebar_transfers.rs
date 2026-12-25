//! The sidebar's **transfer panel**: progress and control for the transfers
//! started from the SFTP sidebar.
//!
//! The panel draws rows of the one queue the Files page draws, and its buttons
//! are the table's own targets, so these tests pin: the panel appears and goes
//! with the queue, it stands between the list and the status row, every number
//! and word in it is whole at every sidebar width and in both languages, nothing
//! is drawn or clickable outside the sidebar or at its very left edge, the
//! drag handle is at least 6 px, and the Size column never cuts a size.

use emuterra_termgpu::image::ImageId;
use emuterra_ui::chrome::{
    hit_map, layout, paint, sftp_pane_layout_for, ChromeConfig, ChromeState, Hit, HitMap, Measurer,
    QueueBulk, RowAction, SftpPaneView, SftpRows, SideTab, SidebarQueueRow, SidebarQueueView,
    StatusStrip,
};
use emuterra_ui::transfer_queue::QueueState;

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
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

// ── fixtures ────────────────────────────────────────────────────────────────

const LONG_RUNNING: &str = "ubuntu-24.04.1-desktop-amd64-with-a-very-long-name.iso";
const LONG_FAILED: &str = "database-backup-2026-12-18-full-snapshot-compressed.tar.gz";

fn transfer(index: usize, name: &str, state: QueueState, done: u64, total: u64) -> SidebarQueueRow {
    SidebarQueueRow {
        index,
        id: 100 + index as u64,
        name: name.to_string(),
        state,
        done,
        total,
        speed: (state == QueueState::Running).then(|| "7.6 MiB/s".to_string()),
        eta: (state == QueueState::Running).then(|| "12 min left".to_string()),
        error: (state == QueueState::Failed).then(|| "the server closed the channel".to_string()),
        chosen: false,
    }
}

/// One running, one paused and one failed transfer, with long names.
fn three_transfers() -> SidebarQueueView {
    SidebarQueueView {
        totals: vec![
            "1 active".to_string(),
            "7.6 MiB/s".to_string(),
            "1 paused".to_string(),
            "1 failed".to_string(),
        ],
        rows: vec![
            transfer(2, LONG_FAILED, QueueState::Failed, 100, 4000),
            transfer(1, "notes.txt", QueueState::Paused, 1500, 3000),
            transfer(0, LONG_RUNNING, QueueState::Running, 2_000_000, 8_000_000),
        ],
        pref_rows: 3,
        bulk: Some(QueueBulk::PauseAll),
        focused: false,
    }
}

fn listing_row(name: &str, size: u64) -> emuterra_ui::sftp_pane::PaneRow {
    emuterra_ui::sftp_pane::PaneRow {
        name: name.to_string(),
        kind: emuterra_ui::file_pane::EntryKind::File,
        size,
        modified: None,
        owner: None,
        permissions: None,
        target: None,
        faded: false,
        selected: false,
    }
}

fn columns() -> Vec<emuterra_ui::chrome::SftpColumnView> {
    use emuterra_ui::sidebar_columns::Column;
    [Column::Name, Column::Size, Column::Modified]
        .into_iter()
        .map(|column| emuterra_ui::chrome::SftpColumnView {
            column,
            label: column.label(),
            width: 0,
            sorted: (column == Column::Name).then_some(false),
        })
        .collect()
}

fn pane(queue: SidebarQueueView) -> SftpPaneView {
    SftpPaneView {
        queue,
        rows: vec![
            listing_row("kernel.img", 466_100_000_000),
            listing_row("small.txt", 12),
            listing_row("middle.bin", 216_600_000),
            listing_row("tera.dat", 1_048_000_000_000),
        ],
        total: 4,
        columns: columns(),
        status: "4 items".to_string(),
        ..view("/srv/releases", false)
    }
}

fn cut_free(text: &str) -> bool {
    !text.ends_with('…')
}

// ── the panel and the queue ─────────────────────────────────────────────────

#[test]
fn the_panel_appears_with_the_queue_and_goes_with_it() {
    let _lock = crate::language::hold();
    let (c, cfg, l, map) = painted_with_map(480.0, &pane(SidebarQueueView::default()));
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let none = sftp_pane_layout_for(
        &l,
        &cfg,
        &m,
        SftpRows::of(&pane(SidebarQueueView::default())),
    );
    assert!(!none.panel.is_shown(), "an empty queue has a panel");
    assert!(
        !map.sftp_extras
            .iter()
            .any(|s| matches!(s.hit, Hit::SidebarTransfersGrip | Hit::FilesRowAction(..))),
        "an empty queue has panel targets"
    );
    assert!(!c.labels.iter().any(|t| t.text == "1 active"));

    let with = pane(three_transfers());
    let (c, cfg, l, _map) = painted_with_map(480.0, &with);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    assert!(place.panel.is_shown());
    assert_eq!(place.panel.shown, 3);
    assert!(c.labels.iter().any(|t| t.text.starts_with("1 active")));
}

#[test]
fn the_panel_stands_between_the_list_and_the_status_row() {
    let _lock = crate::language::hold();
    let with = pane(three_transfers());
    let (_c, cfg, l, map) = painted_with_map(480.0, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    let panel = place.panel.panel;
    assert!(
        (panel.y + panel.h - place.status.y).abs() < 0.01,
        "the panel stands on the status row: {panel:?} against {:?}",
        place.status
    );
    for spot in &map.sftp_rows {
        assert!(
            spot.band.y + spot.band.h <= panel.y + 0.01,
            "a list row runs into the panel: {:?}",
            spot.band
        );
    }
    assert!(place.panel.grip.y <= place.panel.totals.y);
    assert!(place.panel.totals.y < place.panel.buttons.y);
    assert!(place.panel.buttons.y < place.panel.rows[0].y);
    assert!(
        place.panel.rows[0].y < place.panel.rows[1].y
            && place.panel.rows[1].y < place.panel.rows[2].y
    );
}

#[test]
fn rows_beyond_the_wanted_count_become_a_more_line() {
    let _lock = crate::language::hold();
    let mut view = three_transfers();
    view.pref_rows = 2;
    let with = pane(view);
    let (c, cfg, l, map) = painted_with_map(480.0, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    assert_eq!(place.panel.shown, 2);
    assert!(!place.panel.more.is_empty());
    assert!(c.labels.iter().any(|t| t.text == "+1 more"), "no more line");
    assert!(map
        .sftp_extras
        .iter()
        .any(|s| s.hit == Hit::SidebarTransfers && s.band == place.panel.more));
}

#[test]
fn the_panel_never_takes_the_whole_list() {
    let _lock = crate::language::hold();
    let with = pane(three_transfers());
    let face = font();
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let m = Measurer::new(&face, cfg.font_px);
    // A short window: the panel gives rows back so two list rows remain.
    let l = layout((1200, 360), &cfg);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    if place.panel.is_shown() {
        assert!(
            place.rows >= 2,
            "the list has {} rows left beside the panel",
            place.rows
        );
    }
}

// ── the actions are the queue table's own ───────────────────────────────────

#[test]
fn the_icon_actions_are_the_tables_targets_in_the_tables_order() {
    let _lock = crate::language::hold();
    let with = pane(three_transfers());
    let (_c, cfg, l, map) = painted_with_map(480.0, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    let side = 24.0 * cfg.scale;
    let actions_of = |id: u64| -> Vec<(RowAction, emuterra_ui::chrome::Band)> {
        let mut found: Vec<_> = map
            .sftp_extras
            .iter()
            .filter_map(|s| match s.hit {
                Hit::FilesRowAction(i, a) if i == id => Some((a, s.band)),
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        found
    };
    // The most recent transfer is first: failed, paused, running.
    let failed = actions_of(102);
    let paused = actions_of(101);
    let running = actions_of(100);
    let words =
        |v: &[(RowAction, emuterra_ui::chrome::Band)]| v.iter().map(|a| a.0).collect::<Vec<_>>();
    assert_eq!(words(&running), vec![RowAction::Pause, RowAction::Cancel]);
    assert_eq!(words(&paused), vec![RowAction::Resume, RowAction::Cancel]);
    assert_eq!(
        words(&failed),
        vec![RowAction::Retry, RowAction::Details, RowAction::Remove],
        "primary first, the destructive one last"
    );
    for (_, band) in running.iter().chain(&paused).chain(&failed) {
        assert!(band.w >= side - 0.01 && band.h >= side - 0.01, "{band:?}");
        assert!(band.x >= l.sidebar.x && band.x + band.w <= l.sidebar.x + l.sidebar.w + 0.01);
    }
    // Every row's first button starts at the same x: a predictable place.
    assert!((running[0].1.x - paused[0].1.x).abs() < 0.01);
    assert!((running[0].1.x - failed[0].1.x).abs() < 0.01);
    // The row's own target is the table's row hit, by queue index.
    assert!(map
        .sftp_extras
        .iter()
        .any(|s| s.hit == Hit::FilesQueueRow(0)));
    // *Pause all* is the queue's own button.
    assert!(map
        .sftp_extras
        .iter()
        .any(|s| s.hit == Hit::FilesQueueButton(emuterra_ui::transfer_queue::PAUSE_ALL)));
    let _ = place;
}

#[test]
fn the_handle_is_at_least_six_pixels_and_a_target() {
    let _lock = crate::language::hold();
    let with = pane(three_transfers());
    let (_c, cfg, l, map) = painted_with_map(480.0, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    assert!(place.panel.grip.h >= 6.0);
    let spot = map
        .sftp_extras
        .iter()
        .find(|s| s.hit == Hit::SidebarTransfersGrip)
        .expect("the handle is a target");
    assert_eq!(spot.band, place.panel.grip);
    assert_eq!(spot.band.w, l.sidebar.w);
}

#[test]
fn the_panels_height_is_remembered_in_the_state_file() {
    let mut state = emuterra_session::sftp_state::SftpState::default();
    assert!(state.is_empty());
    state.sidebar_queue_rows = Some(4);
    assert!(!state.is_empty());
    let text = serde_json::to_string(&state).expect("serialises");
    let back: emuterra_session::sftp_state::SftpState = serde_json::from_str(&text).expect("reads");
    assert_eq!(back.sidebar_queue_rows, Some(4));
}

// ── nothing is cut, nothing is past an edge ─────────────────────────────────

/// The edge sweep: at every sidebar width and in both languages, no label of
/// the sidebar is drawn past its edges or at its very left edge, no number or
/// word of the panel is cut (only a name is, in the middle, with its extension),
/// the Size column shows whole values, and no target leaves the sidebar.
#[test]
fn nothing_in_the_sidebar_is_cut_or_past_an_edge_at_any_width_in_either_language() {
    use emuterra_session::i18n;
    let lock = crate::language::hold();
    for language in ["en", "sr-Latn"] {
        let _installed = lock.install(i18n::Translator::for_language(language));
        let mut running_only = three_transfers();
        running_only.rows.truncate(1);
        for queue in [three_transfers(), running_only] {
            for width in [
                160.0, 180.0, 200.0, 240.0, 280.0, 320.0, 400.0, 480.0, 520.0,
            ] {
                sweep_one(language, width, &queue);
            }
        }
    }
}

fn sweep_one(language: &str, width: f32, queue: &SidebarQueueView) {
    let with = pane(queue.clone());
    let (c, cfg, l, map) = painted_with_map(width, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    let tag = format!("{language} at {width} px (sidebar {})", l.sidebar.w);
    let pad = cfg.units(1.0);
    let right = l.sidebar.x + l.sidebar.w;
    assert!(place.panel.is_shown(), "{tag}: no panel");

    // Every label that starts in the sidebar stays in it, and none starts at
    // its very left edge.
    for label in &c.labels {
        let inside = label.x >= l.sidebar.x
            && label.x < right
            && label.y >= l.sidebar.y
            && label.y < l.sidebar.y + l.sidebar.h;
        if !inside {
            continue;
        }
        let w = m.width(&label.text);
        assert!(
            label.x + w <= right + 0.5,
            "{tag}: {:?} runs past the right edge ({} + {w} > {right})",
            label.text,
            label.x
        );
        let in_panel =
            label.y >= place.panel.panel.y && label.y < place.panel.panel.y + place.panel.panel.h;
        if in_panel {
            assert!(
                label.x >= l.sidebar.x + pad - 0.01,
                "{tag}: {:?} starts at the sidebar's edge ({})",
                label.text,
                label.x
            );
            if !cut_free(&label.text) {
                // Only a name is cut, in the middle, and it keeps its extension.
                assert!(
                    label.text.ends_with(".iso") || label.text.ends_with(".gz"),
                    "{tag}: {:?} is cut and is not a name with its extension",
                    label.text
                );
            }
        }
    }

    // The Size column: the widest value and the heading are whole.
    let size_heading = emuterra_ui::sidebar_columns::Column::Size.label();
    assert!(
        c.labels.iter().any(|t| t.text == size_heading),
        "{tag}: the Size heading is cut"
    );
    for size in [466_100_000_000_u64, 216_600_000, 1_048_000_000_000] {
        let whole = emuterra_ui::sidebar_columns::human_size(size);
        assert!(
            c.labels.iter().any(|t| t.text == whole),
            "{tag}: the size {whole} is cut"
        );
    }

    // No target leaves the sidebar, and the buttons are real targets.
    for spot in map.sftp_extras.iter().chain(&map.sftp_rows) {
        assert!(
            spot.band.x >= l.sidebar.x - 0.01 && spot.band.x + spot.band.w <= right + 0.51,
            "{tag}: {:?} leaves the sidebar: {:?}",
            spot.hit,
            spot.band
        );
        if matches!(spot.hit, Hit::FilesRowAction(..)) {
            assert!(
                spot.band.w >= 24.0 * cfg.scale - 0.01,
                "{tag}: a row action is smaller than 24 px: {:?}",
                spot.band
            );
        }
    }

    // The words of the panel's second line are whole: the percentage and the
    // state words are never replaced by a cut copy of themselves.
    for label in &c.labels {
        if label.y >= place.panel.rows[0].y && label.y < place.panel.panel.y + place.panel.panel.h {
            if label.text.ends_with(".iso") || label.text.ends_with(".gz") {
                continue;
            }
            assert!(!label.text.contains('…'), "{tag}: {:?}", label.text);
        }
    }
    // Both buttons are reachable: *Open in Files* always, the bulk button when
    // the width allows it.
    assert!(
        map.sftp_extras
            .iter()
            .any(|s| s.hit == Hit::SidebarTransfers && s.band.y == place.panel.buttons.y),
        "{tag}: no way to open the queue"
    );
    // The totals are whole parts.
    let totals = c
        .labels
        .iter()
        .find(|t| t.y >= place.panel.totals.y && t.y < place.panel.totals.y + place.panel.totals.h)
        .unwrap_or_else(|| panic!("{tag}: no totals line"));
    assert!(
        queue.totals.join(" · ").starts_with(&totals.text) || totals.text == queue.totals[0],
        "{tag}: the totals {:?} are not whole parts",
        totals.text
    );
}

#[test]
fn the_status_row_and_the_path_start_inside_the_toolbars_padding() {
    let _lock = crate::language::hold();
    let with = pane(three_transfers());
    let (c, cfg, l, _map) = painted_with_map(280.0, &with);
    let face = font();
    let m = Measurer::new(&face, cfg.font_px);
    let place = sftp_pane_layout_for(&l, &cfg, &m, SftpRows::of(&with));
    let toolbar_pad = place.tools[0].x - l.sidebar.x;
    let path_pad = emuterra_ui::chrome::sftp_path_field(place.path, &cfg).x - l.sidebar.x;
    assert!(
        (toolbar_pad - path_pad).abs() < 0.51,
        "{toolbar_pad} vs {path_pad}"
    );
    let status = c
        .labels
        .iter()
        .find(|t| t.text == "4 items")
        .expect("the status line");
    assert!((status.x - l.sidebar.x - toolbar_pad).abs() < 0.51);
    for label in &c.labels {
        if label.y >= place.panel.panel.y && label.y < place.panel.panel.y + place.panel.panel.h {
            assert!(
                (label.x - l.sidebar.x) >= toolbar_pad - 0.51,
                "{:?}",
                label.text
            );
        }
    }
}

// ── the Size column ─────────────────────────────────────────────────────────

#[test]
fn the_size_column_is_never_narrower_than_its_widest_value_and_heading() {
    let _lock = crate::language::hold();
    let face = font();
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let m = Measurer::new(&face, cfg.font_px);
    let cols = columns();
    let floors = emuterra_ui::chrome::sftp_column_floors(&m, &cfg, &cols);
    let floor = floors[&emuterra_ui::sidebar_columns::Column::Size];
    for unit in [
        "999.9 KiB",
        "999.9 MiB",
        "999.9 GiB",
        "999.9 TiB",
        "206.6 MiB",
        "434.1 GiB",
        "000.0 MiB",
        "888.8 MiB",
    ] {
        assert!(
            floor >= m.width(unit) + 2.0 * cfg.units(1.0),
            "{floor} is narrower than {unit}"
        );
    }
    assert!(floor >= m.width(&cols[1].label), "{floor}");
    for width in [160.0_f32, 200.0, 280.0, 480.0] {
        let band = emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: width,
            h: 20.0,
        };
        let bands = emuterra_ui::chrome::sftp_column_bands(&m, &cfg, band, &cols);
        assert!(bands[1].w >= floor - 0.01, "at {width}: {:?}", bands[1]);
        let sum: f32 = bands.iter().map(|b| b.w).sum();
        assert!((sum - (width - cfg.scrollbar_width)).abs() < 0.5 || sum <= width);
    }
}

#[test]
fn a_narrow_sidebar_leaves_the_date_out_instead_of_cutting_it() {
    use emuterra_ui::sidebar_columns::Column;
    let _lock = crate::language::hold();
    let face = font();
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let m = Measurer::new(&face, cfg.font_px);
    let cols = columns();
    let band = |w: f32| emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w,
        h: 20.0,
    };
    let narrow = emuterra_ui::chrome::sftp_column_bands(&m, &cfg, band(160.0), &cols);
    assert_eq!(narrow[2].w, 0.0, "the date is cut in a 160 px sidebar");
    assert!(narrow[1].w > 0.0, "the size is left out");
    let wide = emuterra_ui::chrome::sftp_column_bands(&m, &cfg, band(480.0), &cols);
    assert!(wide[2].w >= Column::Modified.default_chars() * m.width("0") - 1.0);
    let sum: f32 = narrow.iter().map(|b| b.w).sum();
    assert!(sum <= 160.0 - cfg.scrollbar_width + 0.5);
}

// ── the window's side: one queue, shared with the Files page ─────────────────

fn an_app() -> emuterra_ui::app::TerminalApp {
    emuterra_ui::app::TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(font()),
        emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
            .expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&emuterra_session::Settings::default()),
    )
}

fn queue_row(id: u64, name: &str, state: QueueState) -> emuterra_ui::transfer_queue::QueueRow {
    emuterra_ui::transfer_queue::QueueRow {
        id,
        name: name.to_string(),
        done: 4,
        total: 8,
        state,
        ascii: false,
        note: None,
        host: None,
        details: None,
    }
}

#[test]
fn the_panel_shows_the_rows_of_the_files_pages_own_queue() {
    let _lock = crate::language::hold();
    let mut app = an_app();
    app.open_files_tab();
    assert!(
        app.sftp_queue_view().rows.is_empty(),
        "an empty queue has a panel"
    );

    let tab = app.files_tab_mut().expect("the Files tab");
    tab.queue.push(queue_row(7, "run.bin", QueueState::Running));
    tab.queue
        .push(queue_row(8, "old.bin", QueueState::Cancelled));
    tab.queue
        .push(queue_row(9, "later.bin", QueueState::Queued));
    tab.chosen = Some(9);
    let view = app.sftp_queue_view();
    // Most recent first; a cancelled transfer has no place in the panel.
    let names: Vec<&str> = view.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["later.bin", "run.bin"]);
    assert_eq!(view.rows[0].index, 2, "the index is the queue's own");
    assert!(view.rows[0].chosen && !view.rows[1].chosen);
    assert_eq!(view.bulk, Some(QueueBulk::PauseAll));
    assert_eq!(view.totals[0], "1 active");

    // The page and the panel read one queue: pausing the row in the queue (what
    // the page's and the panel's *Pause* both end in) is what the panel shows.
    let tab = app.files_tab_mut().expect("the Files tab");
    for row in tab.queue.rows_mut() {
        if row.state.is_active() {
            row.state = QueueState::Paused;
        }
    }
    let view = app.sftp_queue_view();
    assert!(view.rows.iter().all(|r| r.state == QueueState::Paused));
    assert_eq!(view.bulk, Some(QueueBulk::ResumeAll));
}

#[test]
fn a_finished_transfer_lingers_and_a_failed_one_stays_with_its_reason() {
    let _lock = crate::language::hold();
    let mut app = an_app();
    app.open_files_tab();
    let tab = app.files_tab_mut().expect("the Files tab");
    tab.queue.push(queue_row(1, "done.bin", QueueState::Done));
    let mut failed = queue_row(2, "bad.bin", QueueState::Failed);
    failed.note = Some("the server closed the channel".to_string());
    tab.queue.push(failed);
    let view = app.sftp_queue_view();
    assert_eq!(
        view.rows.len(),
        2,
        "a transfer that has just finished is on show"
    );
    let bad = view.rows.iter().find(|r| r.name == "bad.bin").unwrap();
    assert_eq!(bad.error.as_deref(), Some("the server closed the channel"));
    assert_eq!(
        app.sidebar_queue_tooltip(1).as_deref(),
        Some("bad.bin — the server closed the channel")
    );
    // Nothing is moving and nothing is paused: no bulk button.
    assert_eq!(view.bulk, None);
}
