//! The Files page's panes share the sidebar's **path box** and **column
//! header**.
//!
//! Every step goes through the window's own paths (the click map, the key
//! handler), so the arrow that is drawn is the arrow that is clicked.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeAction, Hit};
use emuterra_ui::file_pane::Entry;
use emuterra_ui::sidebar_columns::Column;
use emuterra_ui::transfer_queue::PaneSide;

const SIZE: (u32, u32) = (1200, 800);

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn an_app() -> TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
}

/// An application whose settings are `settings`.
fn an_app_with(settings: &emuterra_session::Settings) -> TerminalApp {
    an_app().with_settings(settings)
}

/// An open Files tab whose local pane stands in a fictional folder.
fn an_open_tab() -> TerminalApp {
    open_tab_in(an_app())
}

fn open_tab_in(mut app: TerminalApp) -> TerminalApp {
    app.run_chrome_action_value("Files…", ChromeAction::OpenFilesTab);
    assert!(app.files_is_open());
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = std::path::PathBuf::from("/srv/data/logs");
        tab.local.set_entries(vec![
            Entry::file("a.txt").with_size(10),
            Entry::file("b.txt").with_size(4096),
        ]);
    }
    app.refresh_hits(SIZE);
    app
}

/// The middle of the first target of a kind in the page's map.
fn centre_of(app: &TerminalApp, wanted: Hit) -> (f32, f32) {
    let map = app.hit_map();
    let spot = map
        .files_hits
        .iter()
        .find(|spot| spot.hit == wanted)
        .unwrap_or_else(|| panic!("no target {wanted:?} on the page"));
    (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    )
}

#[test]
fn the_arrow_opens_the_drop_down_and_enter_goes_to_the_first_folder() {
    let mut app = an_open_tab();
    let (x, y) = centre_of(&app, Hit::FilesPathArrow(PaneSide::Local));
    app.click_at(x, y);
    let page = app.files_page_model().expect("the page");
    assert_eq!(
        page.path_menu,
        Some(PaneSide::Local),
        "the arrow opened the list for the local pane"
    );
    // The list holds `/` first, then the parents nearest first.
    app.press(key(KeyCode::Enter));
    assert!(
        app.files_page_model()
            .expect("the page")
            .path_menu
            .is_none(),
        "choosing an entry closes the list"
    );
    assert_eq!(
        app.files_tab().expect("the tab").local_path,
        std::path::PathBuf::from("/"),
        "Enter went to the highlighted entry"
    );
}

#[test]
fn escape_closes_the_drop_down_and_changes_nothing() {
    let mut app = an_open_tab();
    let (x, y) = centre_of(&app, Hit::FilesPathArrow(PaneSide::Local));
    app.click_at(x, y);
    assert!(app
        .files_page_model()
        .expect("the page")
        .path_menu
        .is_some());
    app.press(key(KeyCode::Escape));
    assert!(app
        .files_page_model()
        .expect("the page")
        .path_menu
        .is_none());
    assert_eq!(
        app.files_tab().expect("the tab").local_path,
        std::path::PathBuf::from("/srv/data/logs")
    );
}

#[test]
fn a_right_click_on_a_heading_opens_the_column_menu_and_a_tick_hides_a_column() {
    let mut app = an_open_tab();
    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.local_cols,
        vec![Column::Name, Column::Size, Column::Modified, Column::Type],
        "`sftp.columns_page` starts with the four columns"
    );
    let (x, y) = centre_of(&app, Hit::FilesHeader(PaneSide::Local, 1));
    app.open_context_menu((x, y));
    // Name (disabled), Size, Modified, Type, Reset: Down three times is Type.
    for _ in 0..3 {
        app.press(key(KeyCode::Down));
    }
    app.press(key(KeyCode::Enter));
    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.local_cols,
        vec![Column::Name, Column::Size, Column::Modified],
        "ticking Type off took the column away"
    );
    assert_eq!(
        tab.remote_cols.len(),
        4,
        "the other pane keeps its own columns"
    );
    app.refresh_hits(SIZE);
    let layout = app.files_page_layout().expect("the layout");
    assert_eq!(layout.local_columns.columns.len(), 3);
    assert_eq!(layout.local_headers.len(), 3);
}

#[test]
fn reset_columns_puts_the_setting_back() {
    let mut app = an_open_tab();
    let (x, y) = centre_of(&app, Hit::FilesHeader(PaneSide::Local, 1));
    app.open_context_menu((x, y));
    for _ in 0..3 {
        app.press(key(KeyCode::Down));
    }
    app.press(key(KeyCode::Enter));
    assert_eq!(app.files_tab().expect("the tab").local_cols.len(), 3);
    app.refresh_hits(SIZE);
    let (x, y) = centre_of(&app, Hit::FilesHeader(PaneSide::Local, 1));
    app.open_context_menu((x, y));
    // Name, Size, Modified, Type, Reset.
    for _ in 0..4 {
        app.press(key(KeyCode::Down));
    }
    app.press(key(KeyCode::Enter));
    assert_eq!(
        app.files_tab().expect("the tab").local_cols,
        vec![Column::Name, Column::Size, Column::Modified, Column::Type]
    );
}

#[test]
fn the_setting_decides_the_columns_until_the_person_chooses() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("sftp.columns_page", "name,size")
        .expect("the key is in the schema");
    let mut app = open_tab_in(an_app_with(&settings));
    app.refresh_hits(SIZE);
    app.files_keep_in_view();
    assert_eq!(
        app.files_tab().expect("the tab").local_cols,
        vec![Column::Name, Column::Size],
        "the page reads `sftp.columns_page`"
    );
}

#[test]
fn a_header_click_still_sorts_by_the_visible_column() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("sftp.columns_page", "name,type,size")
        .expect("the key is in the schema");
    let mut app = open_tab_in(an_app_with(&settings));
    app.refresh_hits(SIZE);
    app.files_keep_in_view();
    app.refresh_hits(SIZE);
    let layout = app.files_page_layout().expect("the layout");
    let column = layout.local_columns.columns[2];
    let x = layout.local.x + column.x + column.w / 2.0;
    let y = layout.local.y + layout.local_columns.header.h / 2.0;
    app.click_at(x, y);
    assert_eq!(
        app.files_tab().expect("the tab").local.sort_column(),
        emuterra_ui::file_pane::SortColumn::Size,
        "the third visible column is Size here, and it is the one sorted"
    );
}

#[test]
fn a_separator_drag_sets_the_columns_width() {
    let mut app = an_open_tab();
    let before = app
        .files_page_layout()
        .expect("the layout")
        .local_columns
        .columns[1]
        .w;
    let (x, y) = centre_of(&app, Hit::FilesColumnEdge(PaneSide::Local, 1));
    app.on_pointer_moved(x, y);
    app.click_at(x, y);
    // Dragging the separator after Size to the right widens Size.
    app.on_pointer_moved(x + 20.0, y);
    app.on_button_released();
    app.refresh_hits(SIZE);
    app.files_keep_in_view();
    let after = app
        .files_page_layout()
        .expect("the layout")
        .local_columns
        .columns[1]
        .w;
    assert!(
        after > before + 10.0,
        "the column is wider: {before} before, {after} after"
    );
}

// ── The queue table: separators, fit, persistence, keys ─────────────────────

fn with_queue_rows(app: &mut TerminalApp) {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow, QueueState};
    let tab = app.files_tab_mut().expect("the tab");
    for (id, state) in [(2u64, QueueState::Running), (3, QueueState::Paused)] {
        tab.queue.push(QueueRow {
            id,
            name: "annual-report-final.pdf".to_string(),
            done: 5_000_000,
            total: 20_000_000,
            state,
            ascii: false,
            note: None,
            host: None,
            details: Some(QueueDetails {
                upload: Some(true),
                source: r"C:\Users\fictional\Documents\annual-report-final.pdf".to_string(),
                destination: "/srv/archive/annual-report-final.pdf".to_string(),
                ..QueueDetails::default()
            }),
        });
    }
    app.refresh_hits(SIZE);
}

#[test]
fn a_queue_separator_drag_sets_and_remembers_the_columns_width() {
    let mut app = an_open_tab();
    with_queue_rows(&mut app);
    // A wide window: at the test's usual size the table has no room to give.
    let wide = (2000, 900);
    app.refresh_hits(wide);
    let before = app.files_page_layout().expect("layout").queue_cols[1].1;
    let (x, y) = centre_of(&app, Hit::FilesQueueColumnEdge(1));
    app.on_pointer_moved(x, y);
    app.click_at(x, y);
    app.on_pointer_moved(x - 10.0, y);
    app.on_button_released();
    app.refresh_hits(wide);
    let after = app.files_page_layout().expect("layout").queue_cols[1].1;
    assert!(
        after < before - 5.0 && (after - (before - 10.0)).abs() < 1.5,
        "{before} -> {after}"
    );
    // The remembered width goes through the state file's own format and back.
    let widths = app.files_tab().expect("tab").queue_widths.clone();
    assert!(widths[1] > 0);
    let mut state = emuterra_session::sftp_state::SftpState::default();
    state.pane_mut("queue").widths = emuterra_ui::chrome::queue_widths_to_map(&widths);
    let text = serde_json::to_string(&state).expect("serialises");
    let back: emuterra_session::sftp_state::SftpState = serde_json::from_str(&text).expect("reads");
    let restored =
        emuterra_ui::chrome::queue_widths_from_map(&back.pane("queue").expect("pane").widths);
    assert_eq!(restored, widths);
}

#[test]
fn a_double_click_on_a_queue_separator_fits_the_column() {
    let mut app = an_open_tab();
    with_queue_rows(&mut app);
    // A wide window: at the test's usual size the table has no room to give.
    app.refresh_hits((2000, 900));
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&Default::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let page = app.files_page_model().expect("the page");
    let fit = emuterra_ui::chrome::files_queue_fit(&cfg, &m, &page)[1].ceil() as u32;
    let (x, y) = centre_of(&app, Hit::FilesQueueColumnEdge(1));
    app.on_pointer_moved(x, y);
    app.double_click_at(x, y);
    app.on_button_released();
    app.refresh_hits((2000, 900));
    let widths = app.files_tab().expect("tab").queue_widths.clone();
    assert!(widths[1] > 0 && widths[1] <= fit, "{widths:?} vs {fit}");
    let drawn = app.files_page_layout().expect("layout").queue_cols[1].1;
    assert!(
        (drawn - widths[1] as f32).abs() < 1.5,
        "{drawn} vs {widths:?}"
    );
}

#[test]
fn space_pauses_and_resumes_the_chosen_transfer_and_delete_cancels_it() {
    use emuterra_ui::transfer_queue::{FilesRegion, QueueState};
    let mut app = an_open_tab();
    with_queue_rows(&mut app);
    {
        let tab = app.files_tab_mut().expect("tab");
        tab.region = FilesRegion::Queue;
        tab.chosen = Some(2);
    }
    let state_of = |app: &TerminalApp, id: u64| {
        app.files_tab()
            .expect("tab")
            .queue
            .rows()
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.state)
            .expect("row")
    };
    assert_eq!(state_of(&app, 2), QueueState::Running);
    app.press(key(KeyCode::Char(' ')));
    assert_eq!(state_of(&app, 2), QueueState::Paused, "Space pauses");
    app.press(key(KeyCode::Enter));
    assert_ne!(state_of(&app, 2), QueueState::Paused, "Enter resumes");
    app.press(key(KeyCode::Delete));
    assert_eq!(state_of(&app, 2), QueueState::Cancelled, "Delete cancels");
}

#[test]
fn the_pointer_over_a_row_button_hovers_that_button() {
    use emuterra_ui::chrome::RowAction;
    let mut app = an_open_tab();
    with_queue_rows(&mut app);
    let wanted = Hit::FilesRowAction(3, RowAction::Resume);
    let (x, y) = centre_of(&app, wanted);
    app.on_pointer_moved(x, y);
    assert_eq!(app.hovered, Some(wanted));
}
