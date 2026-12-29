//! The **Files page**'s painting.
//!
//! ## What this file is for
//!
//! The page is drawn in the terminal band, over the terminal, and the
//! terminal behind it keeps running. Nothing else in the
//! tree proves that the page is **drawn** at all: the page's tests are about
//! its model, its geometry and its keyboard, and a painter that drew nothing
//! would pass every one of them.
//!
//! So this file paints the page and reads the picture back:
//!
//! * the **two panes** are drawn, each with its **Name · Size · Modified**
//!   headings and its rows;
//! * the **Transfers** area is at the foot, with its heading and the queue's
//!   own buttons;
//! * the **keyboard's place is visible** — the focused button wears the
//!   focused look, and the pane that has the keyboard wears the focus ring
//!   on its cursor and the other one does not.
//!
//! The last one is the point of the **region** model: a page with five
//! regions and no mark on any of them is a page a person has to guess.

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState};
use emuterra_ui::transfer_queue::{FilesRegion, FilesTab};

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

/// A **Files tab** with a row in each pane and one in the queue.
fn a_tab() -> FilesTab {
    let settings = emuterra_ui::transfer_queue::FilesSettings::from_settings(&Settings::default());
    let mut tab = FilesTab::from_settings(&settings);
    tab.local.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("report.txt").with_size(2048)
    ]);
    tab.remote.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("run.bin").with_size(9)
    ]);
    tab.local_path = std::path::PathBuf::from("/home/user");
    tab.remote_path = "/srv/log".to_string();
    // The cursors are on the **first** row of each pane: a pane with no
    // cursor has nothing for the focus ring to be drawn around.
    tab.local.move_cursor(0);
    tab.remote.move_cursor(0);
    tab.queue.push(emuterra_ui::transfer_queue::QueueRow {
        id: 1,
        name: "report.txt".to_string(),
        done: 11,
        total: 11,
        state: emuterra_ui::transfer_queue::QueueState::Done,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    tab
}

/// The painted page and the layout it was painted with.
fn paint_the_page(
    tab: &FilesTab,
    region: FilesRegion,
    button: usize,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    chrome::FilesPageLayout,
    chrome::HitMap,
    ChromeConfig,
) {
    paint_the_page_at(SIZE, tab, region, button)
}

/// [`paint_the_page`], at the window size the test asks for.
fn paint_the_page_at(
    size: (u32, u32),
    tab: &FilesTab,
    region: FilesRegion,
    button: usize,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    chrome::FilesPageLayout,
    chrome::HitMap,
    ChromeConfig,
) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout(size, &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);

    let mut tab = tab.clone();
    tab.region = region;
    tab.button = button;
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);

    let state = a_state(&page, &layout);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    // The icons are **real** here: the test measures their edge, so the
    // resolver hands out a picture for every use (the window's own resolver
    // rasterises them).
    let mut every_icon =
        |_id: emuterra_ui::icons::IconId, _px: u32| emuterra_termgpu::image::ImageId::from_slot(0);
    let painted = chrome::paint(&font, &mut every_icon, &l, &cfg, &state, &map);
    (painted, layout, map, cfg)
}

/// A window with **nothing** open but the page.
fn a_state<'a>(
    page: &'a emuterra_ui::transfer_queue::FilesPage,
    layout: &'a chrome::FilesPageLayout,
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
        files_page: Some(chrome::FilesPageView {
            page,
            layout,
            float: None,
        }),
        sidebar_filter: None,
        transfer_line: None,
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

/// Whether an **accent border** is drawn at the band's own place.
///
/// The accent is a **border** and not a fill:
/// [`crate::look::Interaction::Focused`] is "no fill, an `accent` border", and a
/// look with no fill is drawn by [`crate::chrome::outline`] — a rectangle with
/// no colour of its own and the accent in its border.
fn has_accent_border_over(
    painted: &emuterra_termgpu::pipeline::Chrome,
    band: &Band,
    cfg: &ChromeConfig,
) -> bool {
    painted.rects.iter().any(|r| {
        r.border > 0.0
            && r.border_color == cfg.accent
            && (r.x - band.x).abs() < 2.0
            && (r.y - band.y).abs() < 2.0
            && (r.w - band.w).abs() < 2.0
            && (r.h - band.h).abs() < 2.0
    })
}

/// The band of one of the page's rows, from the frame's own hit map.
fn row_band(
    map: &chrome::HitMap,
    side: emuterra_ui::transfer_queue::PaneSide,
    index: usize,
) -> Band {
    map.files_hits
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                chrome::Hit::FilesRow(whose, i) if whose == side && i == index
            )
        })
        .map(|spot| spot.band)
        .unwrap_or_else(|| panic!("the page has no row {index} of {side:?}"))
}

/// The page is **drawn**: the two panes' headings, their rows, the
/// **Transfers** area's heading and the queue's row are all in the picture.
#[test]
fn the_page_is_drawn_in_the_band() {
    let tab = a_tab();
    let (painted, _layout, _map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();

    for expected in [
        "Name",
        "Size",
        "Modified",
        "Type",
        "report.txt",
        "run.bin",
        "Transfers",
    ] {
        assert!(
            words.iter().any(|word| word.contains(expected)),
            "the picture has no {expected:?}: {words:?}"
        );
    }
    let file_kind = emuterra_session::tr!("file-ops.kind.file");
    assert!(
        words.iter().any(|word| word == &file_kind),
        "the Type column uses the localized entry kind {file_kind:?}: {words:?}"
    );
}

/// File rows use a compact 22 px rhythm at the default scale.
#[test]
fn file_rows_are_compact_at_the_default_scale() {
    let tab = a_tab();
    let (_painted, layout, map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    assert_eq!(layout.local_columns.row_h, 22.0);
    let local = row_band(&map, emuterra_ui::transfer_queue::PaneSide::Local, 0);
    let next = layout.pane_row(emuterra_ui::transfer_queue::PaneSide::Local, 1);
    if let Some(next) = next {
        assert_eq!(next.y - local.y, 22.0);
    }
}

/// Each pane owns its labelled action controls and keeps its path in its header.
#[test]
fn pane_headers_and_toolbars_are_owned_by_their_pane() {
    let tab = a_tab();
    let (painted, layout, map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    assert_eq!(layout.local_path.y, layout.local_panel.y);
    assert_eq!(layout.remote_path.y, layout.remote_panel.y);
    assert_eq!(layout.local_tools.x, layout.local_panel.x);
    assert_eq!(layout.remote_tools.x, layout.remote_panel.x);
    assert_eq!(
        layout.local_tool_buttons.len(),
        chrome::files_pane_toolbar(emuterra_ui::transfer_queue::PaneSide::Local).len()
    );
    assert_eq!(
        layout.remote_tool_buttons.len(),
        chrome::files_pane_toolbar(emuterra_ui::transfer_queue::PaneSide::Remote).len()
    );
    // The **local** pane's toolbar is a target in every case.
    for tool in chrome::files_pane_toolbar(emuterra_ui::transfer_queue::PaneSide::Local) {
        assert!(
            map.files_hits.iter().any(|spot| {
                spot.hit
                    == chrome::Hit::FilesTool(emuterra_ui::transfer_queue::PaneSide::Local, tool)
            }),
            "the local pane has no hit for {tool:?}"
        );
    }
    // The **remote** pane's toolbar is a target only when the session has a
    // remote side.
    let mut remote_tab = a_tab();
    remote_tab.remote_available = true;
    let (_remote_painted, _remote_layout, remote_map, _cfg) =
        paint_the_page(&remote_tab, FilesRegion::Local, 0);
    for tool in chrome::files_pane_toolbar(emuterra_ui::transfer_queue::PaneSide::Remote) {
        assert!(
            remote_map.files_hits.iter().any(|spot| {
                spot.hit
                    == chrome::Hit::FilesTool(emuterra_ui::transfer_queue::PaneSide::Remote, tool)
            }),
            "the remote pane has no hit for {tool:?}"
        );
    }
    let words: Vec<&str> = painted
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    for label in ["Local", "Remote"] {
        assert!(
            words.iter().any(|word| word.contains(label)),
            "{label}: {words:?}"
        );
    }
}

/// **The command set does not change** — the pane's row and its *More* menu
/// hold **every** command the pane had.
///
/// The unified design system moves the commands that do not fit in the row
/// into the *More* menu: "⋯ More menu (Upload folder, Move, Sync,
/// Properties, Permissions, Edit, Copy)". A command that went missing in the
/// move is a command nobody has any more — and the row and the menu together
/// are what the pane offers.
#[test]
fn the_row_and_the_more_menu_hold_every_command() {
    for side in [
        emuterra_ui::transfer_queue::PaneSide::Local,
        emuterra_ui::transfer_queue::PaneSide::Remote,
    ] {
        let mut commands: Vec<chrome::FilesPageTool> =
            chrome::files_pane_toolbar(side).into_iter().collect();
        commands.extend(chrome::files_pane_more_menu(side));
        // The **More** button is a door and not a command.
        commands.retain(|tool| *tool != chrome::FilesPageTool::More);
        let mut sorted = commands.clone();
        sorted.sort_by_key(|tool| tool.name());
        let mut expected: Vec<chrome::FilesPageTool> = chrome::FILES_PAGE_TOOLS.to_vec();
        expected.sort_by_key(|tool| tool.name());
        assert_eq!(
            sorted, expected,
            "{side:?}: the row and the menu do not hold every command"
        );
        // And **no command is offered twice**.
        let mut names: Vec<&str> = commands.iter().map(|tool| tool.name()).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before, "{side:?}: a command is offered twice");
    }
}

/// The **More** menu's rows are the page's own commands — and every one of
/// them is the command it names.
#[test]
fn the_more_menu_holds_the_pages_own_commands() {
    use emuterra_ui::context_menu::{ContextAction, Rows};
    for (rows, expected) in [
        (Rows::FilesMoreLocal, chrome::FilesPageTool::Download),
        (Rows::FilesMoreRemote, chrome::FilesPageTool::Upload),
    ] {
        let items = rows.items();
        assert_eq!(items.len(), 8, "the menu holds the eight commands");
        let first = items[0].action;
        assert_eq!(first, ContextAction::FilesTool(expected));
        for item in items {
            let ContextAction::FilesTool(tool) = item.action else {
                panic!("the menu's row is not a Files page command: {item:?}");
            };
            assert!(
                chrome::FILES_PAGE_TOOLS.contains(&tool),
                "{tool:?} is not one of the page's commands"
            );
        }
    }
}

/// The **Transfers** area is at the foot — **below** the two panes — and it
/// is there whatever the queue holds.
#[test]
fn the_transfers_area_is_at_the_foot() {
    let tab = a_tab();
    let (painted, layout, _map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    assert!(
        layout.transfers.y >= layout.local.y + layout.local.h - 1.0,
        "the area is below the panes: {layout:?}"
    );
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        words.iter().any(|word| word.contains("Transfers")),
        "the heading is drawn: {words:?}"
    );
}

/// The **keyboard's place is visible**: the focused button wears the
/// focused look — an `accent` border — and no other button does.
#[test]
fn the_focused_button_wears_the_focused_look() {
    let tab = a_tab();

    // The **toolbar** has the keyboard, and its **first** button is focused.
    let (painted, layout, _map, cfg) = paint_the_page(&tab, FilesRegion::Toolbar, 0);
    let first = layout.tool_buttons[0];
    assert!(
        has_accent_border_over(&painted, &first, &cfg),
        "the focused button wears the accent border: {first:?}"
    );
    let second = layout.tool_buttons[1];
    assert!(
        !has_accent_border_over(&painted, &second, &cfg),
        "and the next one does not: {second:?}"
    );

    // The **queue's** buttons have the keyboard now, and **its** first button
    // is the one that wears it.
    //
    // The queue's buttons are **buttons**, so the keyboard's mark is the
    // **focus ring outside** the plate and not an accent border over it.
    let (painted, layout, _map, cfg) = paint_the_page(&tab, FilesRegion::QueueButtons, 0);
    let first = layout.queue_buttons[0];
    assert!(
        has_accent_border_over(&painted, &chrome::focus_ring_band(first, &cfg), &cfg),
        "the queue's focused button wears the accent ring: {first:?}"
    );
    let second = layout.queue_buttons[1];
    assert!(
        !has_accent_border_over(&painted, &chrome::focus_ring_band(second, &cfg), &cfg),
        "and the next one does not: {second:?}"
    );
}

/// The page's controls and their words are **parallel**: each control draws
/// the word of **its own** key.
///
/// The catalogue's keys are written **once** — the tools' in the enum's own
/// `label_key`, the queue's buttons' and the answers' in two const lists —
/// and the words are read out of them. A list that was swapped would give a
/// button its neighbour's word: a person would read it, and the parity table
/// would name it wrongly.
#[test]
fn every_control_draws_the_word_of_its_own_key() {
    // The **tools** — the pane's own toolbar.
    let tools = [
        ("context.up", "Up"),
        ("context.refresh", "Refresh"),
        ("context.download", "Download…"),
        ("context.upload", "Upload…"),
        ("context.upload-folder", "Upload folder…"),
        ("context.new-folder", "New folder…"),
        ("transfer-queue.rename-entry", "Rename… (F2)"),
        ("transfer-queue.copy", "Copy (F5)"),
        ("transfer-queue.move", "Move (F6)"),
        ("transfer-queue.sync", "Sync... (F9)"),
        ("transfer-queue.properties", "Properties…"),
        ("transfer-queue.permissions", "Permissions…"),
        ("transfer-queue.edit", "Edit…"),
    ];
    for (index, (key, word)) in tools.iter().enumerate() {
        let tool = emuterra_ui::chrome::FILES_PAGE_TOOLS[index];
        assert_eq!(tool.label_key(), *key, "the tool {index} names another key");
        assert_eq!(
            tool.label(),
            emuterra_session::tr!(key),
            "the tool {index} draws another button's word"
        );
        assert!(
            word.chars().count() > 0,
            "the table of the tools names no word for {key}"
        );
    }

    // The **queue's own buttons** — the ones that act on the chosen row.
    let queue = [
        ("transfer-queue.pause", "Pause"),
        ("transfer-queue.resume", "Resume"),
        ("transfer-queue.cancel-selected", "Cancel selected"),
        ("transfer-queue.cancel-all", "Cancel all"),
    ];
    for (index, (key, word)) in queue.iter().enumerate() {
        assert_eq!(
            emuterra_ui::chrome::FILES_QUEUE_BUTTON_KEYS[index],
            *key,
            "the queue's button {index} names another key"
        );
        assert_eq!(
            emuterra_ui::chrome::files_queue_button_label(
                emuterra_ui::chrome::FILES_QUEUE_BUTTONS[index]
            ),
            emuterra_session::tr!(key),
            "the queue's button {index} draws another button's word"
        );
        assert!(
            word.chars().count() > 0,
            "the table of the queue names no word for {key}"
        );
    }

    // The **answers** a row's question offers.
    let answers = [
        (
            emuterra_ui::transfer_queue::ConflictAnswer::Overwrite,
            "transfer-queue.overwrite",
            "Overwrite",
        ),
        (
            emuterra_ui::transfer_queue::ConflictAnswer::Skip,
            "transfer-queue.skip",
            "Skip",
        ),
        (
            emuterra_ui::transfer_queue::ConflictAnswer::Rename,
            "transfer-queue.rename",
            "Rename",
        ),
    ];
    for (index, (answer, key, word)) in answers.iter().enumerate() {
        assert_eq!(
            emuterra_ui::chrome::FILES_ANSWER_KEYS[index],
            *key,
            "the answer {index} names another key"
        );
        assert_eq!(
            emuterra_ui::chrome::conflict_answer_label(*answer),
            emuterra_session::tr!(key),
            "the answer {index} draws another answer's word"
        );
        assert!(
            word.chars().count() > 0,
            "the table of the answers names no word for {key}"
        );
    }
}

/// The **empty states** are **drawn** — the sentence and the action, where
/// the rows would be.
///
/// The page's model carries them (`crates/emuterra-ui/tests/empty_states.rs`
/// proves the model carries the **table's** words), and this proves the
/// **painter** draws them: a pane with no rows and no sentence is a blank
/// rectangle, and a blank rectangle says nothing about what the pane is for
/// or what fills it.
#[test]
fn the_empty_states_are_drawn_where_the_rows_would_be() {
    // A page with **nothing** in it: no rows in either pane and no row in the
    // queue.
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    tab.remote_available = true;
    let (painted, _layout, _map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    let text = words.join("\n");

    // The dock is hidden while the queue is empty (Files redesign, part 5):
    // no "no transfers yet" sentence, no area.
    assert!(
        !text.contains(
            &emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::FilesQueue)
                .sentence
        ),
        "an empty queue draws no sentence: {text}"
    );
    assert!(_layout.transfers.h == 0.0, "an empty dock has no height");

    for list in [
        emuterra_ui::empty_states::ListId::FilesLocal,
        emuterra_ui::empty_states::ListId::RemoteListing,
    ] {
        let state = emuterra_ui::empty_states::empty_state(list);
        assert!(
            starts_with(&words, &state.sentence),
            "the page does not draw the {list:?} sentence\n  sentence: {}\n  drawn: {text}",
            state.sentence
        );
        if let Some(action) = state.action.as_deref() {
            assert!(
                starts_with(&words, action),
                "the page does not say what fills the {list:?} list: {action}\n  drawn: {text}"
            );
        }
    }
}

/// Whether one of the drawn words **starts** with the sentence.
///
/// The **start** and not the whole: a sentence longer than the pane is
/// ellipsized, exactly as the sidebar's own empty state is — and a word that
/// was cut is still the sentence, as long as it begins with it.
fn starts_with(words: &[&str], sentence: &str) -> bool {
    let head: String = sentence.chars().take(24).collect();
    words.iter().any(|word| word.starts_with(&head))
}

/// The **pane that has the keyboard** wears the focus ring on its cursor,
/// and the other one does not: two rings would say two panes have it, and
/// none would say which.
#[test]
fn only_the_pane_with_the_keyboard_wears_the_ring() {
    let tab = a_tab();

    // The **local** pane has the keyboard.
    let (painted, _layout, map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let local_row = row_band(&map, emuterra_ui::transfer_queue::PaneSide::Local, 0);
    let remote_row = row_band(&map, emuterra_ui::transfer_queue::PaneSide::Remote, 0);
    assert!(
        has_accent_border_over(&painted, &local_row, &cfg),
        "the pane that has the keyboard wears the ring: {local_row:?}"
    );
    assert!(
        !has_accent_border_over(&painted, &remote_row, &cfg),
        "and the other one does not: {remote_row:?}"
    );
}

/// The **sorted column wears the arrow**.
///
/// A header that says *which* column the listing is sorted by and not
/// *which way* leaves the person to guess the order they are looking at.
#[test]
fn the_sorted_column_wears_the_arrow() {
    let mut tab = a_tab();
    tab.local.sort_by(emuterra_ui::file_pane::SortColumn::Size);
    let (painted, _layout, _map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        words.iter().any(|word| word.contains('\u{2191}')),
        "the rising arrow is drawn on the sorted column: {words:?}"
    );

    // And the **other** way round when the order is reversed.
    let mut tab = a_tab();
    tab.local.sort_by(emuterra_ui::file_pane::SortColumn::Size);
    tab.local.sort_by(emuterra_ui::file_pane::SortColumn::Size);
    let (painted, _layout, _map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        words.iter().any(|word| word.contains('\u{2193}')),
        "the falling arrow is drawn when the order is reversed: {words:?}"
    );
}

/// The **Name column takes the rest** of the pane, and a long name is cut
/// in the **middle** with its **extension still visible**.
///
/// At 816 px the old picture cut `settings…`/`window…` from the right, so
/// two different files read the same. The Name column is what Size and
/// Modified leave of the pane's width, and the cut keeps both ends of the
/// name — the extension above all, because it is what says what the file is.
#[test]
fn a_long_name_is_cut_in_the_middle_and_keeps_its_extension() {
    let long = "very_long_configuration_backup_2026.json";
    let mut tab = a_tab();
    tab.local.set_entries(vec![
        emuterra_ui::file_pane::Entry::file(long).with_size(2048)
    ]);
    let (painted, layout, _map, _cfg) = paint_the_page_at((816, 600), &tab, FilesRegion::Local, 0);

    // The Name column is the pane's width minus the other two columns.
    let columns = &layout.local_columns;
    let content = columns.columns.iter().map(|band| band.w).sum::<f32>();
    let name_w = columns.columns[0].w;
    let others: f32 = columns.columns.iter().skip(1).map(|band| band.w).sum();
    assert!(
        (name_w - (content - others)).abs() < 1.0,
        "the Name column takes what the other two leave: {columns:?}"
    );

    // The row's Name cell: the label drawn inside the first column's band.
    let row = layout
        .pane_row(emuterra_ui::transfer_queue::PaneSide::Local, 0)
        .expect("the row is shown");
    let column = columns.columns[0];
    let name_x = layout.local.x + column.x;
    let cell = painted
        .labels
        .iter()
        .find(|label| {
            label.x >= name_x
                && label.x < name_x + column.w
                && label.y >= row.y
                && label.y < row.y + row.h
        })
        .unwrap_or_else(|| panic!("the Name cell is drawn: {:?}", painted.labels));
    assert_ne!(cell.text, long, "the name does not fit at 816 px");
    assert!(
        cell.text.contains('…'),
        "the cut carries an ellipsis: {:?}",
        cell.text
    );
    assert!(
        !cell.text.ends_with('…'),
        "the ellipsis is in the middle, not at the end: {:?}",
        cell.text
    );
    assert!(
        cell.text.ends_with(".json"),
        "the extension stays visible: {:?}",
        cell.text
    );
}

#[test]
fn two_resume_offers_get_two_stacked_rows() {
    use emuterra_transfer::journal::{JournalState, JournalTask, TransferDirection};

    let mut tab = a_tab();
    tab.offer_tasks = vec![
        JournalTask::new("one", "demo", "demo")
            .with_paths("/tmp/one", "/srv/one")
            .with_state(JournalState::Running)
            .with_direction(TransferDirection::ToServer),
        JournalTask::new("two", "demo", "demo")
            .with_paths("/tmp/two", "/srv/two")
            .with_state(JournalState::Paused)
            .with_direction(TransferDirection::ToServer),
    ];
    let (painted, layout, _, _) = paint_the_page(&tab, FilesRegion::Local, 0);
    assert_eq!(layout.offer_rows.len(), 2);
    assert!(layout.offer_rows[1].y > layout.offer_rows[0].y);
    assert!(layout.offer_rows[1].y + layout.offer_rows[1].h <= layout.queue.y);
    let labels: Vec<_> = painted
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    assert!(labels.iter().any(|text| text.contains("one")));
    assert!(labels.iter().any(|text| text.contains("two")));
}

/// **No two targets of the Files page overlap.**
///
/// The page carries a lot of small targets in a small space - the pane's
/// toolbar of icons, the page's own cross, the Transfers panel's buttons and
/// the queue's rows - and two of them on the same pixels are two targets a
/// person cannot tell apart.
///
/// The **cross** and the remote pane's **More** button were the pair: the
/// cross stands at the pane's right edge and the toolbar stood beside it, and
/// the picture read '...x'.
#[test]
fn no_two_targets_of_the_files_page_overlap() {
    for (size, scale) in [((1169u32, 635u32), 1.0f32), ((1169, 635), 1.5)] {
        let mut settings = Settings::default();
        settings
            .set("ui.ui_scale", &format!("{scale}"))
            .expect("the scale is a number");
        let cfg = ChromeConfig::from_settings(&settings);
        let l = chrome::layout(size, &cfg);
        let font = a_font();
        let m = chrome::Measurer::new(&font, cfg.font_px);
        let tab = a_tab();
        let page = tab.page(
            std::time::Duration::from_secs(0),
            emuterra_ui::clock::offset_at(0),
        );
        let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
        let state = a_state(&page, &layout);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let spots = &map.files_hits;
        for (index, spot) in spots.iter().enumerate() {
            for other in &spots[index + 1..] {
                let overlap_x = spot.band.x < other.band.x + other.band.w - 0.5
                    && other.band.x < spot.band.x + spot.band.w - 0.5;
                let overlap_y = spot.band.y < other.band.y + other.band.h - 0.5
                    && other.band.y < spot.band.y + spot.band.h - 0.5;
                assert!(
                    !(overlap_x && overlap_y),
                    "{size:?} at {scale}: {:?} ({:?}) and {:?} ({:?}) share pixels",
                    spot.hit,
                    spot.band,
                    other.hit,
                    other.band
                );
            }
        }
    }
}

/// The **Transfers panel's** buttons are 32 x 32 (the control height) ghost icon buttons with 16 px
/// icons.
///
/// WCAG 2.5.8 asks for a target of at least 24 px, and the unified design system gives the icon
/// button 28 x 28 with a 16 px icon in it.
#[test]
fn the_transfers_buttons_are_thirty_two_by_thirty_two_with_sixteen_pixel_icons() {
    let tab = a_tab();
    let (painted, layout, map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(tokens.button_h, 32.0, "the token table's control height");
    for (index, band) in layout.queue_buttons.iter().enumerate() {
        // The four buttons that wear their word are as tall as the others
        // and as wide as their word, and carry no icon.
        let labelled = emuterra_ui::chrome::FILES_QUEUE_BUTTON_ICONS[index].is_empty();
        assert!(
            (band.h - 32.0).abs() < 0.5 && (labelled || (band.w - 32.0).abs() < 0.5),
            "the queue's button {index} is {band:?} and not 32 x 32"
        );
        if labelled {
            continue;
        }
        let icons: Vec<_> = painted
            .icons
            .iter()
            .filter(|icon| {
                icon.x >= band.x - 0.5
                    && icon.x + icon.w <= band.x + band.w + 0.5
                    && icon.y >= band.y - 0.5
                    && icon.y + icon.h <= band.y + band.h + 0.5
            })
            .collect();
        assert_eq!(
            icons.len(),
            1,
            "the button {index} has {} icons",
            icons.len()
        );
        assert!(
            (icons[0].w - 16.0).abs() < 0.1 && (icons[0].h - 16.0).abs() < 0.1,
            "the button {index} carries a {} px icon, not 16",
            icons[0].w
        );
    }
    let _ = map;
}

/// The Transfers panel keeps **12 px** of padding: the title and the totals
/// line do not touch the panel's border.
#[test]
fn the_transfers_panel_keeps_twelve_pixels_inside() {
    let tab = a_tab();
    let (_painted, layout, _map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let pad = cfg.units(3.0);
    assert_eq!(pad, 12.0, "the panel's padding");
    assert!(
        layout.transfers_heading.x - layout.transfers.x >= pad - 0.5,
        "the title starts at {} and the panel at {}",
        layout.transfers_heading.x,
        layout.transfers.x
    );
    assert!(
        layout.aggregate.x - layout.transfers.x >= pad - 0.5,
        "the totals line starts at {} and the panel at {}",
        layout.aggregate.x,
        layout.transfers.x
    );
}

/// The **icons** are monochrome at rest - the danger colour is for the danger,
/// under the pointer.
#[test]
fn the_destructive_icons_are_monochrome_at_rest() {
    let manifest = emuterra_ui::icons::manifest();
    for id in ["files_delete", "files_delete_danger"] {
        let entry = manifest
            .get(emuterra_ui::icons::IconId(id))
            .unwrap_or_else(|| panic!("the manifest has no {id}"));
        assert!(entry.tint.is_some(), "{id} has no tint");
    }
    // The **at rest** one is the neutral grey.
    let grey = manifest
        .get(emuterra_ui::icons::IconId("files_delete"))
        .expect("the manifest has the delete icon")
        .tint;
    assert_eq!(
        grey,
        Some(emuterra_session::themes::Role::IconGrey),
        "the delete icon wears a colour of its own at rest"
    );
    // And the danger one is the danger.
    let danger = manifest
        .get(emuterra_ui::icons::IconId("files_delete_danger"))
        .expect("the manifest has the danger delete icon")
        .tint;
    assert_eq!(
        danger,
        Some(emuterra_session::themes::Role::IconRed),
        "the danger copy of the delete icon is not the danger role"
    );
}

/// A **local-only session** has no remote side, and the remote pane's toolbar
/// is **disabled**: the buttons are drawn in the disabled look and they are
/// not targets.
///
/// A button that acts on a pane that is not there is a button that does
/// nothing.
#[test]
fn the_remote_toolbar_is_disabled_without_a_remote_side() {
    let mut tab = a_tab();
    // The session is **local**: there is no remote side at all.
    tab.remote_available = false;
    let (_painted, layout, map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let remote_tool = map.files_hits.iter().any(|spot| {
        matches!(
            spot.hit,
            chrome::Hit::FilesTool(emuterra_ui::transfer_queue::PaneSide::Remote, _)
        )
    });
    assert!(
        !remote_tool,
        "the remote pane's toolbar is a target although there is no remote side"
    );
    // And the **local** pane's toolbar still is.
    assert!(
        map.files_hits.iter().any(|spot| {
            matches!(
                spot.hit,
                chrome::Hit::FilesTool(emuterra_ui::transfer_queue::PaneSide::Local, _)
            )
        }),
        "the local pane's toolbar is not a target"
    );
    let _ = layout;
}

/// The empty state's **action** is a **button** and not a line of text, and it
/// is a target of its own.
///
/// The unified design system: an empty state is "centred in its panel: 32 px
/// muted icon, 13 px semibold title, one 12 px muted line, optional
/// secondary/primary button. No link-text actions."
#[test]
fn the_empty_states_action_is_a_button_and_a_target() {
    let mut tab = a_tab();
    // The **remote** pane has no rows and no remote side: its empty state is
    // the one with the action.
    tab.remote.set_entries(Vec::new());
    tab.remote_available = false;
    let (painted, layout, map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let band = layout
        .remote_empty_action
        .expect("the remote pane's empty state has an action");
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        (band.h - tokens.button_h).abs() < 0.5,
        "the action is {} px tall and not the control height",
        band.h
    );
    // And it is a **target**.
    assert!(
        map.files_hits.iter().any(|spot| {
            spot.hit == chrome::Hit::FilesEmptyAction(emuterra_ui::transfer_queue::PaneSide::Remote)
        }),
        "the empty state's action is not a target"
    );
    // And the picture draws a **plate** under it (the secondary button's fill).
    let plate = painted.rects.iter().any(|rect| {
        (rect.x - band.x).abs() < 0.6
            && (rect.y - band.y).abs() < 0.6
            && (rect.w - band.w).abs() < 0.6
            && (rect.h - band.h).abs() < 0.6
    });
    assert!(plate, "the action is drawn without a plate: {band:?}");
}

// ── the remote pane's failure block and reserved rows (Files redesign) ──────

use emuterra_core::sftp::SftpFault;
use emuterra_ui::chrome::Hit;
use emuterra_ui::file_pane::ListingState;
use emuterra_ui::file_state::{StateBlock, StateButton, StateSurface};
use emuterra_ui::transfer_queue::PaneSide;

fn remote_row_bands(map: &chrome::HitMap) -> Vec<(f32, f32, f32, f32)> {
    map.files_hits
        .iter()
        .filter(|s| matches!(s.hit, Hit::FilesRow(PaneSide::Remote, _)))
        .map(|s| (s.band.x, s.band.y, s.band.w, s.band.h))
        .collect()
}

#[test]
fn the_pane_rectangles_are_identical_while_loading_slow_loaded_and_failed() {
    let ready = a_tab();
    let mut loading = a_tab();
    loading.remote_state = ListingState::Loading;
    loading.remote_listing_since = Some(std::time::Instant::now());
    let mut slow = a_tab();
    slow.remote_state = ListingState::Loading;
    slow.remote_listing_since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(12));
    let mut failed = a_tab();
    failed.remote_state = ListingState::Failed;
    failed.remote.set_entries(Vec::new());
    failed.remote_fault = Some(StateBlock::from_fault(
        &SftpFault::Refused("Permission denied".into()),
        "/srv/log",
        Some("demo-1"),
    ));

    let paint = |tab: &FilesTab| paint_the_page(tab, FilesRegion::Remote, 0);
    let (_c0, base, map0, _cfg) = paint(&ready);
    for (name, tab) in [("loading", &loading), ("slow", &slow), ("failed", &failed)] {
        let (_c, layout, map, _cfg) = paint(tab);
        assert_eq!(
            layout.remote, base.remote,
            "{name}: the remote rows area moved"
        );
        assert_eq!(
            layout.remote_status, base.remote_status,
            "{name}: the status row moved"
        );
        assert_eq!(layout.local, base.local, "{name}: the local pane moved");
        assert_eq!(
            layout.remote_bar, base.remote_bar,
            "{name}: the scrollbar moved"
        );
        if name != "failed" {
            assert_eq!(
                remote_row_bands(&map),
                remote_row_bands(&map0),
                "{name}: a row moved"
            );
        }
    }
    assert!(
        base.remote_status.h > 0.0,
        "the status row is reserved when nothing runs"
    );
}

#[test]
fn a_slow_listing_says_who_it_waits_for_and_offers_cancel() {
    let mut slow = a_tab();
    slow.remote_state = ListingState::Loading;
    slow.remote_alias = Some("demo-1".to_string());
    slow.remote_listing_since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(12));
    let (c, layout, map, _cfg) = paint_the_page(&slow, FilesRegion::Remote, 0);
    let wanted = emuterra_ui::file_state::still_waiting(Some("demo-1"));
    let label = c
        .labels
        .iter()
        .find(|t| t.text == wanted)
        .expect("the slow line is drawn");
    assert!(
        label.y >= layout.remote_status.y - 0.01
            && label.y < layout.remote_status.y + layout.remote_status.h
    );
    assert!(map.files_hits.iter().any(|s| matches!(
        s.hit,
        Hit::StateButton(StateSurface::PageRemote, StateButton::Cancel)
    )));

    // 5 s in: not slow yet, and no Cancel.
    let mut quick = slow.clone();
    quick.remote_listing_since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(5));
    let (c, _layout, map, _cfg) = paint_the_page(&quick, FilesRegion::Remote, 0);
    assert!(!c.labels.iter().any(|t| t.text == wanted));
    assert!(!map
        .files_hits
        .iter()
        .any(|s| matches!(s.hit, Hit::StateButton(..))));
}

#[test]
fn a_denied_remote_folder_shows_title_reason_remedy_retry_details_and_copy() {
    let raw = "Permission denied: the policy of demo-1 forbids listing /srv/log for this account";
    let mut failed = a_tab();
    failed.remote_state = ListingState::Failed;
    failed.remote.set_entries(Vec::new());
    failed.remote_fault = Some(StateBlock::from_fault(
        &SftpFault::Refused(raw.into()),
        "/srv/log",
        Some("demo-1"),
    ));
    let block = failed.remote_fault.clone().expect("set");
    let (c, layout, map, _cfg) = paint_the_page(&failed, FilesRegion::Remote, 0);
    let drawn = |text: &str| c.labels.iter().any(|t| t.text == text);
    assert!(drawn(&block.title), "the title: {}", block.title);
    assert!(c
        .labels
        .iter()
        .any(|t| block.remedy.starts_with(&t.text) && !t.text.is_empty()));
    let buttons: Vec<StateButton> = map
        .files_hits
        .iter()
        .filter_map(|s| match s.hit {
            Hit::StateButton(StateSurface::PageRemote, b) => Some(b),
            _ => None,
        })
        .collect();
    assert!(buttons.contains(&StateButton::Retry) && buttons.contains(&StateButton::Details));
    assert!(!buttons.contains(&StateButton::Copy));
    // The generic sentence and the settings key are gone from the pane.
    assert!(!c.labels.iter().any(|t| t.text.contains("refresh_key")));
    assert!(layout.remote_block.is_some());

    // With the details open, Copy appears and the raw text is on the page.
    failed.remote_details_open = true;
    let (c, _layout, map, _cfg) = paint_the_page(&failed, FilesRegion::Remote, 0);
    assert!(map.files_hits.iter().any(|s| matches!(
        s.hit,
        Hit::StateButton(StateSurface::PageRemote, StateButton::Copy)
    )));
    let all: String = c
        .labels
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    for word in raw.split_whitespace() {
        assert!(all.contains(word), "`{word}` of the raw text is missing");
    }
    assert!(
        !all.contains("could not be read"),
        "the generic sentence is back"
    );
}

/// **A first listing shows skeleton rows after a second, and no sentence.**
///
/// The remote pane has no old rows to keep. For the first second it shows
/// nothing but the load bar's reserved band; then skeleton rows stand where the
/// rows will be. The old "Listing …" sentence with the generic document icon is
/// gone (Files redesign, loading state).
#[test]
fn a_first_listing_shows_skeleton_rows_after_a_second_and_no_sentence() {
    let mut tab = a_tab();
    tab.remote.set_entries(Vec::new());
    tab.remote_available = true;
    tab.remote_state = emuterra_ui::file_pane::ListingState::Loading;

    tab.remote_listing_since = Some(std::time::Instant::now());
    let (quiet, _, _, _) = paint_the_page(&tab, FilesRegion::Remote, 0);
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    assert!(!page.remote_skeleton, "no skeleton in the first second");
    assert!(page.remote_empty.is_none(), "no sentence while listing");

    tab.remote_listing_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    let (waited, _, _, _) = paint_the_page(&tab, FilesRegion::Remote, 0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    assert!(page.remote_skeleton, "a skeleton after a second");
    assert!(
        waited.rects.len() > quiet.rects.len(),
        "the skeleton rows are drawn: {} vs {}",
        waited.rects.len(),
        quiet.rects.len()
    );
    for painted in [&quiet, &waited] {
        assert!(
            !painted
                .labels
                .iter()
                .any(|label| label.text.starts_with("Listing")),
            "the old sentence is gone"
        );
    }

    // Old rows are kept (dimmed) and never replaced by a skeleton.
    tab.remote
        .set_entries(vec![emuterra_ui::file_pane::Entry::file("old.txt")]);
    assert!(!tab.remote_skeleton_at(std::time::Instant::now()));
}

/// **The local pane draws the same loading state** (CODE-A-9): the load bar's
/// reserved band while the worker reads, dimmed old rows, skeleton rows after
/// a second when there are none, and no "Listing …" sentence.
#[test]
fn a_slow_local_listing_shows_the_same_loading_state() {
    let mut tab = a_tab();
    tab.local.set_entries(Vec::new());
    tab.local_state = emuterra_ui::file_pane::ListingState::Loading;
    tab.local_listing_since = Some(std::time::Instant::now());

    let (quiet, _, _, _) = paint_the_page(&tab, FilesRegion::Local, 0);
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    assert!(!page.local_skeleton, "no skeleton in the first second");
    assert!(page.local_empty.is_none(), "no sentence while listing");
    assert!(page.local_load.dims_rows(), "the old rows are dimmed");

    tab.local_listing_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    let (waited, _, _, _) = paint_the_page(&tab, FilesRegion::Local, 0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    assert!(page.local_skeleton, "a skeleton after a second");
    assert!(page.local_load.shows_bar(), "the load bar runs");
    assert!(
        waited.rects.len() > quiet.rects.len(),
        "the skeleton rows are drawn: {} vs {}",
        waited.rects.len(),
        quiet.rects.len()
    );
    for painted in [&quiet, &waited] {
        assert!(
            !painted
                .labels
                .iter()
                .any(|label| label.text.starts_with("Listing")),
            "the old sentence is gone"
        );
    }

    // Old rows are kept (dimmed) and never replaced by a skeleton.
    tab.local
        .set_entries(vec![emuterra_ui::file_pane::Entry::file("old.txt")]);
    assert!(!tab.local_skeleton_at(std::time::Instant::now()));
}

/// **The path is a path box**: the folder is one text between a folder icon
/// and a drop-down arrow, and no host alias is baked into it.
#[test]
fn the_path_is_one_text_in_a_box_with_an_arrow_and_without_the_alias_in_it() {
    let mut tab = a_tab();
    tab.remote_available = true;
    tab.remote_path = "/srv/data/logs".to_string();
    tab.remote_alias = Some("fixture".to_string());
    let (painted, _, _, _) = paint_the_page(&tab, FilesRegion::Remote, 0);
    let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        texts.iter().any(|t| t.ends_with("/srv/data/logs")),
        "the folder is one text: {texts:?}"
    );
    assert!(texts.contains(&"fixture:"), "the alias is its own label");
    assert!(
        !texts.iter().any(|t| t.contains("fixture:/")),
        "the alias is not baked into the path"
    );
    assert!(
        !texts.contains(&"›"),
        "there is no breadcrumb separator any more: {texts:?}"
    );
}

/// A long path keeps its **last** segments and puts a `…` in front.
#[test]
fn a_long_path_keeps_its_last_segments_and_cuts_the_front() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let crumbs = emuterra_ui::breadcrumb::crumbs("/srv/releases/2026/east/data/logs");
    let area = Band {
        x: 0.0,
        y: 0.0,
        w: 160.0,
        h: 24.0,
    };
    let laid = emuterra_ui::breadcrumb::layout(&m, area, &crumbs, 4.0);
    assert!(laid.overflow.is_some(), "the front is cut");
    let last = laid.shown.last().expect("a segment").0;
    assert_eq!(last, crumbs.len() - 1, "the folder the pane is in is kept");
    let right = laid.shown.last().map(|(_, b)| b.x + b.w).unwrap_or(0.0);
    assert!(right <= area.x + area.w + 0.5, "nothing runs past the area");
    // The blank space after the last segment is where a click edits.
    assert!(laid.blank.x >= right - 0.5);
}

/// **Both browsers**: a selected row wears the accent bar only while its
/// pane has the keyboard; the other pane dims its selection.
#[test]
fn the_inactive_pane_dims_its_selection_and_has_no_accent_bar() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 200.0,
        h: 24.0,
    };
    let mut active = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 80, 24);
    chrome::paint_file_selection_for_test(&mut active, &cfg, &band, true, false, true);
    let mut inactive = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 80, 24);
    chrome::paint_file_selection_for_test(&mut inactive, &cfg, &band, true, false, false);
    assert!(
        active.rects.len() > inactive.rects.len(),
        "the active selection has the accent bar"
    );
    assert_ne!(
        active.rects[0].color, inactive.rects[0].color,
        "the inactive selection plate is dimmer"
    );
    let mut plain = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 80, 24);
    chrome::paint_file_selection_for_test(&mut plain, &cfg, &band, false, false, true);
    assert!(plain.rects.is_empty(), "an unselected row has no plate");
}

/// The dock's rows carry their own buttons by state, and the dock offers
/// *Clear done* once something is done (Files redesign, part 5).
#[test]
fn the_dock_rows_have_buttons_by_state_and_a_clear_done() {
    use emuterra_ui::chrome::{Hit, RowAction};
    use emuterra_ui::transfer_queue::{QueueRow, QueueState};
    let mut tab = a_tab();
    for (id, state) in [(3, QueueState::Paused), (4, QueueState::Failed)] {
        tab.queue.push(QueueRow {
            id,
            name: format!("file{id}.bin"),
            done: 1,
            total: 4,
            state,
            ascii: false,
            note: Some("connection reset by peer".to_string()),
            host: None,
            details: None,
        });
    }
    let (_painted, _layout, map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let has = |hit: Hit| map.files_hits.iter().any(|spot| spot.hit == hit);
    let mut running = a_tab();
    running.queue.remove(1);
    running.queue.push(QueueRow {
        id: 2,
        name: "file2.bin".to_string(),
        done: 1,
        total: 4,
        state: QueueState::Running,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    let (_p, _l, rmap, _c) = paint_the_page(&running, FilesRegion::Local, 0);
    let rhas = |hit: Hit| rmap.files_hits.iter().any(|spot| spot.hit == hit);
    assert!(rhas(Hit::FilesRowAction(2, RowAction::Pause)));
    assert!(rhas(Hit::FilesRowAction(2, RowAction::Cancel)));
    assert!(has(Hit::FilesRowAction(3, RowAction::Resume)));
    assert!(has(Hit::FilesRowAction(4, RowAction::Retry)));
    assert!(has(Hit::FilesRowAction(4, RowAction::Details)));
    assert!(has(Hit::FilesRowAction(0, RowAction::ClearDone)));
    assert!(
        !has(Hit::FilesRowAction(1, RowAction::Cancel)),
        "a done row has no buttons"
    );
}

/// *Clear done* removes the done rows and nothing else.
#[test]
fn clear_done_removes_only_the_done_rows() {
    use emuterra_ui::transfer_queue::{QueueRow, QueueState};
    let mut tab = a_tab();
    tab.queue.push(QueueRow {
        id: 2,
        name: "keep.bin".to_string(),
        done: 1,
        total: 4,
        state: QueueState::Paused,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    assert_eq!(tab.clear_done(), 1);
    assert_eq!(tab.queue.rows().len(), 1);
    assert_eq!(tab.queue.rows()[0].id, 2);
}

fn a_row(
    id: u64,
    state: emuterra_ui::transfer_queue::QueueState,
) -> emuterra_ui::transfer_queue::QueueRow {
    emuterra_ui::transfer_queue::QueueRow {
        id,
        name: format!("file{id}.bin"),
        done: 104,
        total: 362,
        state,
        ascii: false,
        note: None,
        host: None,
        details: Some(emuterra_ui::transfer_queue::QueueDetails {
            speed_bps: 11 * 1024 * 1024,
            eta_seconds: Some(23),
            ..Default::default()
        }),
    }
}

/// A cancelled row is over: global Resume must not turn it into "waiting",
/// and Pause refuses it too.
#[test]
fn a_cancelled_row_is_not_resumed_or_paused_by_the_queue_buttons() {
    use emuterra_ui::transfer_queue::QueueState;
    let mut tab = a_tab();
    tab.queue.push(a_row(7, QueueState::Cancelled));
    let at = tab.queue.rows().iter().position(|r| r.id == 7);
    tab.chosen = Some(7);
    assert!(!tab.can_resume_chosen(at));
    assert!(!tab.can_pause_chosen(at));
    let note = tab.resume_chosen(at);
    assert!(note.contains("file7.bin"));
    assert_eq!(tab.queue.rows()[at.unwrap()].state, QueueState::Cancelled);
    tab.pause_chosen(at);
    assert_eq!(tab.queue.rows()[at.unwrap()].state, QueueState::Cancelled);
    // A paused row still resumes, and a running one still pauses.
    tab.queue.push(a_row(8, QueueState::Paused));
    let p = tab.queue.rows().iter().position(|r| r.id == 8);
    assert!(tab.can_resume_chosen(p));
    tab.resume_chosen(p);
    assert_eq!(tab.queue.rows()[p.unwrap()].state, QueueState::Queued);
    assert!(tab.can_pause_chosen(p));
}

/// The dock buttons per state: cancelled and failed rows can be started again
/// and removed; a cancelled row has no Pause/Resume/Cancel.
#[test]
fn cancelled_and_failed_rows_carry_restart_retry_and_remove() {
    use emuterra_ui::chrome::{row_action_set, RowAction as A};
    use emuterra_ui::transfer_queue::QueueState as S;
    assert_eq!(row_action_set(S::Cancelled), &[A::Restart, A::Remove]);
    assert_eq!(
        row_action_set(S::Failed),
        &[A::Retry, A::Details, A::Remove]
    );
    assert_eq!(row_action_set(S::Paused), &[A::Resume, A::Cancel]);
    assert_eq!(row_action_set(S::Running), &[A::Pause, A::Cancel]);
    assert!(row_action_set(S::Done).is_empty());
}

/// *Clear finished* removes done and cancelled rows; failed and paused stay.
#[test]
fn clear_finished_removes_done_and_cancelled_rows_only() {
    use emuterra_ui::transfer_queue::QueueState as S;
    let mut tab = a_tab(); // row 1 is done
    for (id, st) in [
        (2, S::Cancelled),
        (3, S::Failed),
        (4, S::Paused),
        (5, S::Running),
    ] {
        tab.queue.push(a_row(id, st));
    }
    assert_eq!(tab.clear_done(), 2);
    let ids: Vec<u64> = tab.queue.rows().iter().map(|r| r.id).collect();
    assert_eq!(ids, vec![3, 4, 5]);
}

/// A finished-by-the-person row shows no speed and no ETA.
#[test]
fn cancelled_and_failed_rows_show_no_speed_or_eta() {
    use emuterra_ui::transfer_queue::QueueState as S;
    let running = a_row(1, S::Running).text();
    assert!(running.contains("MiB/s"), "{running}");
    for st in [S::Cancelled, S::Failed] {
        let text = a_row(1, st).text();
        assert!(!text.contains("MiB/s"), "{text}");
        assert!(!text.contains("left"), "{text}");
    }
}

/// The queue buttons are disabled when they would do nothing.
#[test]
fn queue_buttons_are_disabled_when_they_would_do_nothing() {
    use emuterra_ui::transfer_queue::{self as q, QueueState as S};
    let mut tab = a_tab(); // one done row
    tab.chosen = Some(1);
    let cancel = emuterra_ui::file_ops_dialog::CANCEL;
    for key in [q::PAUSE, q::RESUME, cancel, q::CANCEL_ALL] {
        assert!(!tab.queue_button_enabled(key), "{key} with only a done row");
    }
    tab.queue.push(a_row(2, S::Cancelled));
    tab.chosen = Some(2);
    for key in [q::PAUSE, q::RESUME, cancel, q::CANCEL_ALL] {
        assert!(!tab.queue_button_enabled(key), "{key} on a cancelled row");
    }
    tab.queue.push(a_row(3, S::Paused));
    tab.chosen = Some(3);
    assert!(tab.queue_button_enabled(q::RESUME));
    assert!(tab.queue_button_enabled(cancel));
    assert!(!tab.queue_button_enabled(q::PAUSE));
    assert!(tab.queue_button_enabled(q::CANCEL_ALL));
    tab.queue.push(a_row(4, S::Running));
    tab.chosen = Some(4);
    assert!(tab.queue_button_enabled(q::PAUSE));
    assert!(!tab.queue_button_enabled(q::RESUME));
}

/// The row's text stands inside the row: clear of the left edge (the bar and
/// the ring are drawn on it), and the row is taller than its text.
#[test]
fn the_queue_rows_text_is_inside_the_row_and_clear_of_the_outline() {
    use emuterra_ui::transfer_queue::QueueState as S;
    let mut tab = a_tab();
    tab.queue.push(a_row(2, S::Cancelled));
    tab.chosen = Some(2);
    let (painted, layout, map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let index = tab.queue.rows().iter().position(|r| r.id == 2).unwrap();
    let band = map
        .files_hits
        .iter()
        .find(|s| matches!(s.hit, chrome::Hit::FilesQueueRow(i) if i == index))
        .map(|s| s.band)
        .expect("the row is a target");
    let label = painted
        .labels
        .iter()
        .find(|l| l.text.starts_with("file2.bin"))
        .expect("the row's text is drawn");
    let bar = (3.0 * cfg.scale).round().max(1.0);
    assert!(
        label.x >= band.x + bar + 1.0,
        "the text ({}) touches the row's left edge ({})",
        label.x,
        band.x
    );
    assert!(
        has_accent_border_over(&painted, &band, &cfg),
        "the ring is on the row's edge"
    );
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    assert!(band.h > m.line_height(), "the row is taller than its text");
    assert!(label.y >= band.y && label.y + m.line_height() <= band.y + band.h + 0.5);
    let _ = layout;
}

/// The path's text sits **inside** the path field, whole, at every scale: the
/// top of `C:\ > Users > ...` must not be cut off in the Local pane's header.
#[test]
fn the_path_text_is_drawn_whole_inside_its_field_at_every_scale() {
    for scale in [1.0f32, 1.25, 1.5] {
        let mut tab = a_tab();
        tab.local_path = std::path::PathBuf::from("C:\\Users\\fixture");
        let cfg = ChromeConfig::from_settings_with_scale(&Settings::default(), scale);
        let l = chrome::layout(SIZE, &cfg);
        let font = a_font();
        let m = chrome::Measurer::new(&font, cfg.font_px);
        let zone = emuterra_ui::clock::offset_at(0);
        let page = tab.page(std::time::Duration::from_secs(0), zone);
        let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
        let state = a_state(&page, &layout);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let mut icon = |_id: emuterra_ui::icons::IconId, _px: u32| {
            emuterra_termgpu::image::ImageId::from_slot(0)
        };
        let painted = chrome::paint(&font, &mut icon, &l, &cfg, &state, &map);
        let field = layout.local_field;
        let line = m.line_height();
        {
            let word = "fixture";
            let label = painted
                .labels
                .iter()
                .find(|label| {
                    label.text.ends_with(word) && label.x >= field.x && label.x <= field.x + field.w
                })
                .unwrap_or_else(|| panic!("{word} is drawn at scale {scale}"));
            assert!(
                label.y >= field.y - 0.01 && label.y + line <= field.y + field.h + 0.01,
                "scale {scale}: {word} at y={} (line {line}) leaves the field {field:?}",
                label.y
            );
        }
    }
}

/// The panes' header stands **directly** under the last strip, whether the
/// toolbar shares the path's row or has a row of its own: no empty band of a
/// row's height sits between the toolbar and the header.
#[test]
fn the_panes_start_directly_under_the_last_strip() {
    for size in [(1169u32, 635u32), (1600, 900), (900, 600)] {
        let tab = a_tab();
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let l = chrome::layout(size, &cfg);
        let font = a_font();
        let m = chrome::Measurer::new(&font, cfg.font_px);
        let zone = emuterra_ui::clock::offset_at(0);
        let page = tab.page(std::time::Duration::from_secs(0), zone);
        let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
        let strip_bottom = (layout.local_path.y + layout.local_path.h)
            .max(layout.local_tools.y + layout.local_tools.h);
        assert!(
            (layout.local.y - strip_bottom).abs() < 0.01,
            "at {size:?} the pane starts at {} and the last strip ends at {strip_bottom}",
            layout.local.y
        );
    }
}

// ── The queue table (columns, elision, row actions) ─────────────────────────

/// A tab with a running and a paused transfer whose paths are long.
fn a_queue_tab() -> FilesTab {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow, QueueState};
    let mut tab = a_tab();
    tab.queue.remove(1);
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
                source: r"C:\Users\fictional\Documents\projects\quarterly\annual-report-final.pdf"
                    .to_string(),
                destination: "/srv/archive/2026/quarterly/reports/annual-report-final.pdf"
                    .to_string(),
                speed_bps: 1_500_000,
                eta_seconds: Some(12),
                ..QueueDetails::default()
            }),
        });
    }
    tab
}

fn layout_at(tab: &FilesTab, size: (u32, u32)) -> chrome::FilesPageLayout {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout(size, &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let page = tab.page(
        std::time::Duration::from_secs(0),
        emuterra_ui::clock::offset_at(0),
    );
    chrome::files_page_layout(l.terminal, &cfg, &m, &page)
}

#[test]
fn the_queue_columns_share_the_spare_width_and_never_go_under_their_minimum() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let actions = chrome::queue_actions_width(&cfg);
    let mins = chrome::queue_floor_mins(1.0);
    for total in [700.0f32, 1000.0, 1536.0, 2400.0] {
        let w = chrome::queue_column_widths(total, actions, 1.0, &[], &mins);
        let sum: f32 = w.iter().sum();
        assert!(sum <= total - actions + 0.5, "{total}: {sum}");
        if total >= 1000.0 {
            assert!((w[1] - w[2]).abs() <= 1.5, "Source and Destination share");
            for (i, width) in w.iter().enumerate() {
                assert!(*width >= mins[i] - 0.5, "{total}: {i}");
            }
            assert!(
                w[6] >= 140.0,
                "the progress cell holds a bar and its percent"
            );
        }
    }
    // A remembered width is the width (and never below the minimum).
    let w = chrome::queue_column_widths(1536.0, actions, 1.0, &[0, 300, 0, 0, 0, 0, 10], &mins);
    assert_eq!(w[1], 300.0);
    assert_eq!(w[6], mins[6]);
}

#[test]
fn after_a_fit_to_content_no_cell_text_is_cut() {
    let mut tab = a_queue_tab();
    let size = (2600, 900);
    let fit = {
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let font = a_font();
        let m = chrome::Measurer::new(&font, cfg.font_px);
        let page = tab.page(
            std::time::Duration::from_secs(0),
            emuterra_ui::clock::offset_at(0),
        );
        chrome::files_queue_fit(&cfg, &m, &page)
    };
    tab.queue_widths = fit.iter().map(|w| w.ceil() as u32).collect();
    let layout = layout_at(&tab, size);
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let page = tab.page(
        std::time::Duration::from_secs(0),
        emuterra_ui::clock::offset_at(0),
    );
    for row in page.queue.iter() {
        let cells = chrome::queue_cells(&page, row);
        let texts = [
            &cells.operation,
            &cells.source,
            &cells.destination,
            &cells.transferred,
            &cells.speed,
            &cells.eta,
        ];
        for (i, text) in texts.iter().enumerate() {
            assert!(
                m.width(text) <= layout.queue_cols[i].1,
                "column {i}: {text:?} is {} wide in {}",
                m.width(text),
                layout.queue_cols[i].1
            );
        }
    }
}

#[test]
fn a_path_cut_in_the_middle_keeps_its_start_and_its_file_name() {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let path = r"C:\Users\fictional\Documents\projects\quarterly\annual-report-final.pdf";
    let whole = m.width(path);
    for fraction in [0.8f32, 0.6, 0.45] {
        let shown = chrome::ellipsize_path_keep_name(&m, path, whole * fraction);
        assert!(shown.ends_with("annual-report-final.pdf"), "{shown}");
        assert!(shown.starts_with("C:"), "{shown}");
        assert!(shown.contains('…'), "{shown}");
        assert!(m.width(&shown) <= whole * fraction + 0.5, "{shown}");
    }
}

#[test]
fn the_row_buttons_are_24_px_targets_that_touch_neither_each_other_nor_the_progress_cell() {
    use emuterra_ui::chrome::RowAction;
    let mut tab = a_queue_tab();
    tab.queue.push(emuterra_ui::transfer_queue::QueueRow {
        id: 4,
        name: "bad.bin".to_string(),
        done: 0,
        total: 9,
        state: emuterra_ui::transfer_queue::QueueState::Failed,
        ascii: false,
        note: Some("reset".to_string()),
        host: None,
        details: None,
    });
    for size in [(1536u32, 900u32), (1169, 635), (900, 600)] {
        let layout = layout_at(&tab, size);
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let (px, pw) = layout.queue_cols[6];
        let (ax, aw) = layout.queue_cols[7];
        assert!(
            px + pw <= ax + 0.5,
            "{size:?}: the Actions column is its own"
        );
        let buttons: Vec<_> = layout
            .row_actions
            .iter()
            .filter(|(_, action, _)| *action != RowAction::ClearDone)
            .collect();
        assert!(
            buttons.len() >= 7,
            "{size:?}: pause, cancel, resume, cancel, retry..."
        );
        for (i, (_, _, a)) in buttons.iter().enumerate() {
            assert!(a.w >= 24.0 * cfg.scale - 0.5 && a.h >= 24.0 * cfg.scale - 0.5);
            assert!(
                a.x >= ax - 0.5 && a.x + a.w <= ax + aw + 0.5,
                "{size:?}: inside the column"
            );
            for (_, _, b) in &buttons[i + 1..] {
                let apart = a.x + a.w <= b.x + 0.01
                    || b.x + b.w <= a.x + 0.01
                    || a.y + a.h <= b.y + 0.01
                    || b.y + b.h <= a.y + 0.01;
                assert!(apart, "{size:?}: {a:?} and {b:?} overlap");
            }
        }
    }
}

#[test]
fn a_hovered_row_button_gets_a_plate_and_the_state_word_sits_in_the_progress_cell() {
    use emuterra_ui::chrome::{Hit, RowAction};
    let tab = a_queue_tab();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout((1800, 900), &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let page = tab.page(
        std::time::Duration::from_secs(0),
        emuterra_ui::clock::offset_at(0),
    );
    let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
    let paint = |hovered: Option<Hit>| {
        let mut state = a_state(&page, &layout);
        state.hovered = hovered;
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let mut icons = |_id: emuterra_ui::icons::IconId, _px: u32| {
            emuterra_termgpu::image::ImageId::from_slot(0)
        };
        chrome::paint(&font, &mut icons, &l, &cfg, &state, &map)
    };
    let (_, _, band) = *layout
        .row_actions
        .iter()
        .find(|(id, action, _)| *id == 2 && *action == RowAction::Pause)
        .expect("a running row has Pause");
    let inside = |r: &emuterra_termgpu::pipeline::Rect| {
        r.x >= band.x - 0.5
            && r.y >= band.y - 0.5
            && r.x + r.w <= band.x + band.w + 0.5
            && r.y + r.h <= band.y + band.h + 0.5
    };
    let rest = paint(None);
    let hover = paint(Some(Hit::FilesRowAction(2, RowAction::Pause)));
    assert_eq!(
        rest.rects.iter().filter(|r| inside(r)).count(),
        0,
        "no plate at rest"
    );
    assert!(
        hover.rects.iter().filter(|r| inside(r)).count() >= 1,
        "a plate under the pointer"
    );
    // The paused row says so inside its Progress cell, and no label is the bare
    // word glued to a button any more.
    let (px, pw) = layout.queue_cols[6];
    assert!(
        rest.labels
            .iter()
            .any(|l| l.text == "paused" && l.x >= px && l.x < px + pw),
        "{:?}",
        rest.labels
            .iter()
            .map(|l| (&l.text, l.x))
            .collect::<Vec<_>>()
    );
    assert!(!rest
        .labels
        .iter()
        .any(|l| l.text == "Pause" || l.text == "Resume"));
}

#[test]
fn the_progress_cell_has_a_gap_between_bar_percent_and_word_and_the_percents_line_up() {
    let tab = a_queue_tab();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let (painted, layout, _map, _cfg) = paint_the_page_at((1800, 900), &tab, FilesRegion::Local, 0);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let (px, pw) = layout.queue_cols[6];
    let percents: Vec<_> = painted
        .labels
        .iter()
        .filter(|l| l.text.ends_with(" %") && l.x >= px && l.x < px + pw)
        .collect();
    assert_eq!(percents.len(), 2, "a running and a paused row");
    let right = |l: &&emuterra_termgpu::pipeline::Label| l.x + m.width(&l.text);
    assert!(
        (right(&percents[0]) - right(&percents[1])).abs() < 0.5,
        "right-aligned in a fixed part"
    );
    let word = painted
        .labels
        .iter()
        .find(|l| l.text == "paused" && l.x >= px && l.x < px + pw)
        .expect("the paused word");
    assert!(word.x - right(&percents[1]) >= chrome::queue_progress_gap(&cfg) - 0.5);
}

#[test]
fn at_900_px_no_number_and_no_heading_is_elided() {
    let tab = a_queue_tab();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout((900, 600), &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    // The page of a 900 px window has no sidebar beside it (the left rail only).
    let mut full = l.terminal;
    full.x = 45.0;
    full.w = 855.0;
    let page = tab.page(
        std::time::Duration::from_secs(0),
        emuterra_ui::clock::offset_at(0),
    );
    let layout = chrome::files_page_layout(full, &cfg, &m, &page);
    let inner = cfg.units(1.0);
    for i in [0usize, 3, 4, 5] {
        let (_, w) = layout.queue_cols[i];
        let lead = chrome::queue_cell_lead(&cfg, i);
        let title = emuterra_session::tr!(chrome::QUEUE_COL_TITLES[i]);
        assert!(
            m.width(&title) + lead + inner <= w + 0.5,
            "heading {title:?} in {w}"
        );
        for row in page.queue.iter() {
            let cells = chrome::queue_cells(&page, row);
            let text = [
                &cells.operation,
                &cells.source,
                &cells.destination,
                &cells.transferred,
                &cells.speed,
                &cells.eta,
            ][i];
            assert!(m.width(text) + lead + inner <= w + 0.5, "{text:?} in {w}");
        }
        // The widest value a cell can hold fits too.
        assert!(layout.queue_cols[i].1 >= layout.queue_mins[i] - 0.5);
    }
}

/// The arrow stands right after the word of the column it belongs to.
#[test]
fn the_sort_arrow_follows_the_heading_word() {
    let tab = a_tab();
    let (painted, _layout, _map, cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let arrow = painted
        .labels
        .iter()
        .find(|label| label.text == "\u{2191}")
        .expect("the arrow");
    let word = painted
        .labels
        .iter()
        .filter(|label| label.y == arrow.y && label.x < arrow.x)
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .expect("the heading's word");
    let gap = arrow.x - (word.x + m.width(&word.text));
    assert!(
        (0.0..=8.0 * cfg.scale).contains(&gap),
        "the arrow is {gap} from {:?}",
        word.text
    );
}

/// *Time left* holds the minute form as well as the hour form.
#[test]
fn the_time_left_column_holds_minutes_and_hours() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let mins = chrome::queue_col_mins(&cfg, &m);
    for seconds in [59, 59 * 60, 99 * 3600] {
        let text = emuterra_ui::transfer_queue::eta_label(seconds);
        let need = m.width(&text) + chrome::queue_cell_lead(&cfg, 5) + cfg.units(1.0);
        assert!(mins[5] >= need, "{text:?} needs {need}, has {}", mins[5]);
    }
}

/// A batch's disclosure mark is drawn, with its own room, and is no character.
#[test]
fn a_batch_row_shows_a_drawn_chevron() {
    let mut tab = a_queue_tab();
    for (index, row) in tab.queue.rows_mut().iter_mut().enumerate() {
        let details = row.details.as_mut().expect("details");
        details.group = Some(2);
        details.file_count = Some(2);
        details.file_number = Some(index + 1);
    }
    let size = (2600, 900);
    let (painted, ..) = paint_the_page_at(size, &tab, FilesRegion::Queue, 0);
    let words: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    assert!(
        words.contains(&"Upload"),
        "the operation has no mark in it: {words:?}"
    );
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let layout = layout_at(&tab, size);
    let (x, _) = layout.queue_cols[0];
    let word = painted
        .labels
        .iter()
        .find(|label| label.text == "Upload")
        .expect("the word");
    assert!(
        word.x >= x + chrome::queue_cell_lead(&cfg, 0) + 10.0 * cfg.scale,
        "room is kept for the chevron"
    );
}

/// **A session with no remote side has no remote folder**: the path box is
/// empty and is not a target, like the toolbar under it.
#[test]
fn the_remote_path_box_is_empty_and_disabled_without_a_remote_side() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut tab = a_tab();
    tab.remote_available = false;
    let (painted, layout, map, _cfg) = paint_the_page(&tab, FilesRegion::Local, 0);
    let field = layout.remote_field;
    let inside: Vec<&str> = painted
        .labels
        .iter()
        .filter(|l| {
            l.x >= field.x && l.x < field.x + field.w && l.y >= field.y && l.y < field.y + field.h
        })
        .map(|l| l.text.as_str())
        .filter(|text| !text.is_empty())
        .collect();
    assert!(inside.is_empty(), "the remote path box says {inside:?}");
    let targets = |side: PaneSide| {
        map.files_hits
            .iter()
            .filter(|spot| {
                spot.hit == chrome::Hit::FilesPath(side)
                    || spot.hit == chrome::Hit::FilesPathArrow(side)
            })
            .count()
    };
    assert_eq!(targets(PaneSide::Remote), 0, "the remote box is a target");
    assert_eq!(targets(PaneSide::Local), 2, "the local box lost a target");
}
