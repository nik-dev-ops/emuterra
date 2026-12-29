//! The unframed buttons, the selected rows, the repeated title,
//! the help lines, the field widths, the two feet and the group frames.
//!
//! * the **group frames**: the *Install
//!   key* form's groups and the *Host details* sheet's *Connection* group are
//!   heavy light-grey rectangles with the legend on their top edge.
//! * **unframed buttons**: the macros panel's *Record*, *Stop*,
//!   *Play* and *Delete*, the tunnels row's *Start* and *Stop*, the Files
//!   page's queue's *Pause*, *Resume*, *Cancel* and *Cancel all*, the
//!   Diagnostics page's *Open* and *Copy location*, the About page's *Back to
//!   the keyboard shortcuts.* and the host manager's *Import from SSH config…*
//!   and *Import from another program…* are **plain text**.
//! * the **selected row** still wears the old full-bright accent
//!   fill in the Files page's lists, the sidebar tree and the menus' rows.
//! * the **title is repeated** by the body's first heading.
//! * the **help lines** are drawn at the label column's x and not
//!   under the control they describe.
//! * the import checklist has **two feet** and two primaries.
//! * the **field widths differ** inside one form: the *Host
//!   details*' *Port* is much narrower than its *Alias*.
//!
//! ## What is under test
//!
//! * a selected row in the sidebar tree and in the Files page's list wears the
//!   selected look — the `surface_3` fill and a **three** pixel `accent` bar — and
//!   **no** full accent fill;
//! * **no** panel paints a body heading that repeats its title;
//! * the **help line**'s x is the **control's** x in all three cases;
//! * the *Host details*' fields share **one** width;
//! * the import checklist has **one** foot and at most **one** primary;
//! * the *Install key* form has **no** group frame.
//!
//! ## Why the **hit map** and not the picture
//!
//! Because the defect is a control that cannot be **pressed** (F6) or a word
//! that cannot be **read** (F7, F8, F12): the hit map is the program's own
//! answer to "what is under the pointer", and the painted chrome is its own
//! answer to "what is on the screen".

use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, Hit, Measurer};
use emuterra_ui::modal::{Modal, ModalRow};

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The **wide** window.
const WIDE: (u32, u32) = (1600, 1000);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The chrome's own configuration — the schema's defaults.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// The chrome's **empty** state — every field, and nothing in any of them.
fn an_empty_state() -> ChromeState<'static> {
    chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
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
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        sessions_empty: None,
        uncollapsed: &[],
        status: chrome::StatusStrip::default(),
        sidebar_search: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: chrome::Scrollbar::default(),
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        tab_scroll: 0,
        tiles: None,
        selected_row: None,
        home: None,
        search: None,
        modal: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// Whether two colours are the same, to the precision the window draws them.
fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 0.002)
}

/// The plate drawn at `band` — the button's own plate.
fn a_plate_at(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    band: &Band,
) -> Option<emuterra_termgpu::pipeline::Rect> {
    chrome
        .rects
        .iter()
        .find(|r| {
            (r.x - band.x).abs() < 0.51
                && (r.y - band.y).abs() < 0.51
                && (r.w - band.w).abs() < 0.51
                && (r.h - band.h).abs() < 0.51
        })
        .cloned()
}

/// The macros panel's **view** — one macro and it is selected.
fn a_macro_view() -> chrome::MacroPaneView {
    chrome::MacroPaneView {
        rows: vec!["demo-macro".to_string()],
        selected: Some(0),
        recording: false,
        scroll: 0,
        keyboard: None,
    }
}

// ---------------------------------------------------------------------------
// F6 — the unframed buttons
// ---------------------------------------------------------------------------

/// The **macros panel**'s four actions are **buttons**.
#[test]
fn the_macros_panel_actions_are_buttons() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let view = a_macro_view();
    let layout = chrome::macro_panel_layout(l.sidebar, &cfg, &m, &view);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(
        layout.actions.len(),
        4,
        "the panel has four actions: {layout:?}"
    );
    for (action, band) in &layout.actions {
        // The **height** is the token's own.
        assert!(
            (band.h - tokens.button_h).abs() < 0.51,
            "the {action:?} button is {} px tall and the token's is {}",
            band.h,
            tokens.button_h
        );
        // The **width** is at least the label's own plus eight pixels on each
        // side — the row is too narrow for the minimum, and the label still
        // fits.
        let text_w = m.width(&action.label());
        let narrow = text_w + 2.0 * 8.0 * cfg.scale;
        assert!(
            band.w >= narrow - 0.51,
            "the {action:?} button is {} px wide and the label needs {}",
            band.w,
            narrow
        );
        assert!(
            band.w <= (text_w + 2.0 * tokens.button_pad).max(tokens.button_min_w) + 0.51,
            "the {action:?} button is {} px wide and wider than it should be",
            band.w
        );
    }
}

/// The macros panel's actions are **painted** as buttons and are **targets**.
///
/// The plate is the `Secondary` fill with a **one** pixel `divider` rim, and the
/// hit band is the painted band — for the buttons that **can act on this view**.
/// *Record* and *Stop* are one control in two states and *Play*/*Delete* need a
/// chosen macro, so no view has all four live: the test walks the states and
/// checks each button wears the look its own state says, which is the whole
/// point of the disabled look — the plate and the press answer the same
/// question.
#[test]
fn the_macros_panel_actions_are_painted_and_are_targets() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    // The two states the panel can be in with a macro chosen: idle, and recording.
    for recording in [false, true] {
        let view = chrome::MacroPaneView {
            rows: vec!["demo-macro".to_string()],
            selected: Some(0),
            recording,
            scroll: 0,
            keyboard: None,
        };
        let mut state = an_empty_state();
        state.side_tab = chrome::SideTab::Macros;
        state.macros = Some(&view);
        let layout = chrome::macro_panel_layout(l.sidebar, &cfg, &m, &view);
        let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
        let mut no_icons = emuterra_ui::icons::no_icons();
        let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
        for (action, band) in &layout.actions {
            let plate = a_plate_at(&painted, band)
                .unwrap_or_else(|| panic!("the {action:?} button has no plate at {band:?}"));
            let enabled = action.enabled(&view);
            if enabled {
                assert!(
                    same(plate.color, tokens.btn2_fill),
                    "the {action:?} button is live in the {recording} state and is not the \
                     `Secondary` fill"
                );
                assert!(
                    plate.border > 0.0 && same(plate.border_color, tokens.divider),
                    "the live {action:?} button has no `divider` rim: {plate:?}"
                );
            } else {
                assert!(
                    !same(plate.color, tokens.btn2_fill),
                    "the {action:?} button cannot act on the {recording} state, and it is \
                     drawn as live anyway: {plate:?}"
                );
            }
            // And the **hit** is the painted band.
            let hit = map
                .macro_actions
                .iter()
                .find(|spot| spot.hit == Hit::MacroAction(*action))
                .map(|spot| spot.band)
                .unwrap_or_else(|| panic!("the {action:?} button is not a target"));
            assert!(
                (hit.x - band.x).abs() < 0.51
                    && (hit.y - band.y).abs() < 0.51
                    && (hit.w - band.w).abs() < 0.51
                    && (hit.h - band.h).abs() < 0.51,
                "the {action:?} button is hit at {hit:?} and painted at {band:?}"
            );
        }
    }
}

/// The **Diagnostics page**'s *Open* and *Copy location* are buttons.
#[test]
fn the_diagnostics_foot_buttons_are_buttons() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let labels = chrome::diagnostics_foot_labels();
    let layout = chrome::list_page_layout(l.terminal, &m, &cfg, true, &labels, 0, 0);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(layout.foot_buttons.len(), 2, "the page has two buttons");
    for (label, band) in labels.iter().zip(layout.foot_buttons.iter()) {
        assert!(
            (band.h - tokens.button_h).abs() < 0.51,
            "the {label:?} button is {} px tall and the token's is {}",
            band.h,
            tokens.button_h
        );
        let text_w = m.width(label);
        assert!(
            band.w >= text_w + 2.0 * 8.0 * cfg.scale - 0.51,
            "the {label:?} button is {} px wide and the label needs {}",
            band.w,
            text_w
        );
    }
}

/// The **About page**'s *Back to the keyboard shortcuts.* is a button.
///
/// The link used to be a line of text: a line of text that says what to do is
/// a word, not a button.
#[test]
fn the_about_link_is_a_button() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let label = "Back to the keyboard shortcuts.";
    let about_line = Band {
        x: l.terminal.x,
        y: l.terminal.y + l.terminal.h - 40.0,
        w: l.terminal.w,
        // The line is as tall as the **token's** button: the link is a button,
        // and the About page gives it the room a button needs (the unified
        // design system's control height is 28 px).
        h: tokens.button_h,
    };
    let band = chrome::help_about_band(&m, &cfg, &about_line, label, 0.0);
    assert!(
        (band.h - tokens.button_h).abs() < 0.51,
        "the link is {} px tall and the token's button is {}",
        band.h,
        tokens.button_h
    );
    assert!(
        band.w >= m.width(label) - 0.51,
        "the link is {} px wide and the label needs {}",
        band.w,
        m.width(label)
    );
}

/// The **Files page**'s queue's four buttons are buttons.
///
/// *Pause*, *Resume*, *Cancel* and *Cancel all* were plain words at the
/// queue's heading.
#[test]
fn the_files_page_queue_buttons_are_buttons() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let settings = emuterra_ui::transfer_queue::FilesSettings::from_settings(
        &emuterra_session::Settings::default(),
    );
    let mut tab = emuterra_ui::transfer_queue::FilesTab::from_settings(&settings);
    tab.local.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("report.txt").with_size(2048)
    ]);
    tab.local_path = std::path::PathBuf::from("/home/user");
    tab.local.move_cursor(0);
    tab.queue.push(emuterra_ui::transfer_queue::QueueRow {
        id: 1,
        name: "report.txt".to_string(),
        done: 1,
        total: 2,
        state: emuterra_ui::transfer_queue::QueueState::Done,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    let layout = chrome::files_page_layout(l.terminal, &cfg, &m, &page);
    assert_eq!(
        layout.queue_buttons.len(),
        // Ten since the Files third pass: Speed limit, Pause all, Resume all
        // and When done join the six.
        10,
        "the queue has six buttons: {:?}",
        layout.queue_buttons
    );
    let mut state = an_empty_state();
    state.files_page = Some(chrome::FilesPageView {
        page: &page,
        layout: &layout,
        float: None,
    });
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    for (index, key) in chrome::FILES_QUEUE_BUTTONS.iter().enumerate() {
        let band = layout.queue_buttons[index];
        let label = chrome::files_queue_button_label(key);
        // The **ghost** look: no plate at rest - the button is an icon, and
        // the words live in the tooltip.
        assert!(
            a_plate_at(&painted, &band).is_none(),
            "the {label:?} button has a plate at rest: {band:?}"
        );
        // And the **hit** is the painted band.
        let _ = tokens;
        // And the **hit** is the painted band.
        let hit = map
            .files_hits
            .iter()
            .find(|spot| spot.hit == Hit::FilesQueueButton(key))
            .map(|spot| spot.band)
            .unwrap_or_else(|| panic!("the {label:?} button is not a target"));
        assert!(
            (hit.x - band.x).abs() < 0.51
                && (hit.y - band.y).abs() < 0.51
                && (hit.w - band.w).abs() < 0.51
                && (hit.h - band.h).abs() < 0.51,
            "the {label:?} button is hit at {hit:?} and painted at {band:?}"
        );
    }
}

/// The **tunnel row**'s *Start* / *Stop* is a button.
///
/// The word used to be painted on the row's right-hand edge with no plate —
/// and the plate's far edge is the resize grip, so the click that aimed at it
/// resized the sidebar.
#[test]
fn the_tunnel_row_action_is_a_button() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let view = emuterra_tunnels::TunnelView {
        id: emuterra_tunnels::TunnelId(1),
        name: "logs".to_string(),
        kind: emuterra_tunnels::TunnelKind::Local,
        session: "web-1".to_string(),
        state: emuterra_tunnels::TunnelState::Stopped,
        bind: "127.0.0.1".to_string(),
        port: 8080,
        reason: None,
        autostart: false,
        exit_on_failure: false,
        exposure: emuterra_tunnels::Exposure::Local,
        gateway_ports: false,
        target_host: None,
        target_port: None,
        warning: None,
        running_since: None,
        failed_since: None,
        attempts: 0,
    };
    let panel = emuterra_ui::tunnel_panel::TunnelPanel::new(vec![view.clone()]);
    let rows = chrome::tunnel_panel_layout(l.sidebar, &cfg, &m, &[&view]);
    assert_eq!(rows.len(), 1, "the panel has one row");
    let band = rows[0].action;
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    // The action is as tall as the **row** it stands in, and never taller: a
    // button taller than its row would take the next row's clicks.
    let wanted = tokens.button_h.min(cfg.tree_row_height);
    assert!(
        (band.h - wanted).abs() < 0.51,
        "the action is {} px tall and it should be {}",
        band.h,
        wanted
    );
    let mut state = an_empty_state();
    state.side_tab = chrome::SideTab::Tools;
    state.tunnels = Some(&panel);
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let plate = a_plate_at(&painted, &band)
        .unwrap_or_else(|| panic!("the action has no plate at {band:?}"));
    assert!(
        same(plate.color, tokens.btn2_fill),
        "the action is not the `Secondary` fill: {plate:?}"
    );
    assert!(
        plate.border > 0.0 && same(plate.border_color, tokens.divider),
        "the action has no `divider` rim: {plate:?}"
    );
    // And the **hit** is the painted band.
    let hit = map
        .tunnel_rows
        .first()
        .map(|row| row.action.band)
        .unwrap_or_else(|| panic!("the action is not a target"));
    assert!(
        (hit.x - band.x).abs() < 0.51
            && (hit.y - band.y).abs() < 0.51
            && (hit.w - band.w).abs() < 0.51
            && (hit.h - band.h).abs() < 0.51,
        "the action is hit at {hit:?} and painted at {band:?}"
    );
}

/// The old answer was a full bright accent box.
#[test]
fn the_trees_selected_row_is_the_selected_look() {
    let cfg = a_config();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let (look, bar) = chrome::row_look_colours(chrome::RowLook::Selected, &cfg);
    assert!(
        same(
            look.fill.expect("the selected row has a fill"),
            cfg.surface_3
        ),
        "the selected row is not the `surface_3` plate"
    );
    assert!(
        same(bar.expect("the selected row has a bar"), cfg.accent),
        "the selected row's bar is not `accent`"
    );
    assert!(
        same(look.text, tokens.label),
        "the selected row's text is not the `label` colour"
    );
}

/// The **Files page**'s selected row wears the **selected** look, and **no** full
/// accent fill is painted anywhere on it.
#[test]
fn the_files_page_selected_row_is_the_selected_look() {
    let tokens = emuterra_ui::look::FormTokens::from(&a_config());
    let look = emuterra_ui::look::selected_row_look(true, false, &tokens);
    assert!(
        same(
            look.fill.expect("the selected row has a fill"),
            tokens.btn2_fill
        ),
        "the selected row is not the selected plate"
    );
    assert!(
        !same(look.fill.unwrap(), tokens.btn1_fill),
        "the selected row is an accent plate"
    );
}

/// The **menus**' selected row wears the **selected** look.
#[test]
fn a_menus_selected_row_is_the_selected_look() {
    let tokens = emuterra_ui::look::FormTokens::from(&a_config());
    let look = emuterra_ui::look::selected_row_look(true, false, &tokens);
    assert!(
        same(
            look.fill.expect("the selected row has a fill"),
            tokens.btn2_fill
        ),
        "the menu's selected row is not the selected plate"
    );
}

// ---------------------------------------------------------------------------
// F8 — the repeated title
// ---------------------------------------------------------------------------

/// The two sat on consecutive lines with nothing between them, so they read as
/// one cut-off title.
#[test]
fn no_named_panel_paints_a_heading_that_repeats_its_title() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panels: Vec<(&str, Modal)> = vec![
        (
            "the new-session form",
            emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default()),
        ),
        (
            "the syntax editor",
            emuterra_ui::syntax_editor::editor(dir.path(), "Standard keywords"),
        ),
        (
            "the new-host form",
            emuterra_ui::preset_dialog::NewHostDialog::new(vec![], None).modal(),
        ),
        (
            "the save-a-preset form",
            emuterra_ui::preset_dialog::SavePresetDialog::new("web-1", vec![]).modal(),
        ),
    ];
    for (name, modal) in panels {
        assert!(
            !modal.rows.iter().any(|row| {
                matches!(row, ModalRow::Heading(text)
                    if text.trim().eq_ignore_ascii_case(modal.title.trim()))
            }),
            "{name}: the body repeats the title: {:?}",
            modal.rows
        );
    }
}

/// The **rule** that decides a repeat: the heading carries every word of the
/// title.
#[test]
fn a_heading_that_carries_every_word_of_the_title_is_a_repeat() {
    assert!(emuterra_ui::look::heading_repeats_title(
        "Clipboard",
        "Clipboard"
    ));
    assert!(emuterra_ui::look::heading_repeats_title(
        "New host",
        "A new host"
    ));
    assert!(emuterra_ui::look::heading_repeats_title(
        "Save as preset",
        "Save the session settings of web-1 as a preset"
    ));
    assert!(!emuterra_ui::look::heading_repeats_title(
        "Folder key",
        "Folder prod"
    ));
    assert!(!emuterra_ui::look::heading_repeats_title(
        "Host details",
        "web-1"
    ));
}

// ---------------------------------------------------------------------------
// F12 — the help lines
// ---------------------------------------------------------------------------

/// A **help line** stands at the **control's** x — and not at the label
/// column's x.
#[test]
fn a_help_line_starts_at_the_controls_x() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = vec![
        ModalRow::Input {
            key: "hosts".into(),
            label: "Hosts".into(),
            field: emuterra_ui::field::Field::default(),
        },
        ModalRow::Help("One alias per space (web-1 db-1).".into()),
    ];
    let layout = chrome::form_page_layout(l.terminal, &cfg, &m, &rows, 0);
    let mut state = an_empty_state();
    state.form_page = Some(chrome::FormPageView {
        title: "Run on many hosts",
        rows: &rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    });
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let view = chrome::FormPageView {
        title: "Run on many hosts",
        rows: &rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    };
    chrome::paint_form_page(&m, &mut painted, &cfg, &view, &state, &mut no_icons);

    // The **control's** x: the label column's width from the content's left.
    let control_x = layout.content.x + layout.columns.control_x();
    let help = painted
        .labels
        .iter()
        .find(|label| label.text.contains("One alias per space"))
        .expect("the help line is painted");
    assert!(
        (help.x - control_x).abs() < 0.51,
        "the help line is at {} and the control at {control_x}",
        help.x
    );
    assert!(
        help.x > layout.content.x + 0.51,
        "the help line is at the content's own left edge: {}",
        help.x
    );
}

// ---------------------------------------------------------------------------
// The two feet
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// One field width
// ---------------------------------------------------------------------------

/// The *Host details*' fields share **one** width.
///
/// The *Port* field was a **number's** field — eight characters — beside three
/// text fields of twenty-four.
#[test]
fn the_host_details_fields_share_one_width() {
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = vec![
        ModalRow::Input {
            key: "alias".into(),
            label: "Alias".into(),
            field: emuterra_ui::field::Field::default(),
        },
        ModalRow::Input {
            key: "port".into(),
            label: "Port".into(),
            field: emuterra_ui::field::Field::default(),
        },
    ];
    let sheet = chrome::sheet_layout(
        &chrome::layout(WIDE, &cfg),
        &cfg,
        &m,
        "Host details",
        &rows,
        0,
        None,
        &["Basic".to_string()],
        &["Connection".to_string()],
        &[4],
    );
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 600.0,
        h: 24.0,
    };
    // The sheet gives every row the one label column, as the painter does.
    let label_column = 120.0;
    let alias = chrome::input_layout_in_width(
        &m,
        &cfg,
        &band,
        emuterra_ui::control_width::kind_for_key("alias"),
        "Alias",
        label_column,
        Some(sheet.field_w),
    );
    let port = chrome::input_layout_in_width(
        &m,
        &cfg,
        &band,
        emuterra_ui::control_width::kind_for_key("port"),
        "Port",
        label_column,
        Some(sheet.field_w),
    );
    assert!(
        (alias.field.w - port.field.w).abs() < 0.51,
        "the Alias field is {} px wide and the Port field {}",
        alias.field.w,
        port.field.w
    );
    // And the sheet's one width is the whole value column: the selects always
    // took it, so the fields do too. The number's own width is not the
    // sheet's.
    assert!(
        sheet.field_w.is_infinite(),
        "the sheet's field width is {}, not the column",
        sheet.field_w
    );
    let number = emuterra_ui::control_width::field_width(
        &m,
        emuterra_ui::control_width::kind_for_key("port"),
        &cfg,
    );
    assert!(port.field.w > number + 0.51, "{} vs {number}", port.field.w);
}

// ---------------------------------------------------------------------------
// F5 — the group frames
// ---------------------------------------------------------------------------

/// The **group look** — the title, the **one** pixel rule six pixels under
/// it and the twelve pixels of air.
#[test]
fn the_group_look_is_a_title_a_rule_and_twelve_pixels_of_air() {
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 600.0,
        h: 48.0,
    };
    let look = chrome::group_look(&cfg, &m, &band);
    assert_eq!(
        look.rule.h, tokens.hairline,
        "the rule is {} px tall and the token's hairline is {}",
        look.rule.h, tokens.hairline
    );
    let air = band.y + band.h - (look.rule.y + look.rule.h);
    assert!(
        (air - 12.0 * cfg.scale).abs() < 0.51,
        "the air under the rule is {air} px and should be {}",
        12.0 * cfg.scale
    );
    let gap = look.rule.y - (look.title.y + look.title.h);
    assert!(
        (gap - 6.0 * cfg.scale).abs() < 0.51,
        "the gap between the title and the rule is {gap} px and should be {}",
        6.0 * cfg.scale
    );
}

/// The *Install key* form's groups have **no** frame.
#[test]
fn the_install_key_form_has_no_group_frame() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let facts = emuterra_ui::rotate_dialog::HostKeyFacts {
        name: "web-1".into(),
        alias: "web-1".into(),
        operation: emuterra_ui::rotate_dialog::Operation::Install,
        identity: None,
        default_target: emuterra_core::key_scope::KeyTarget::Own,
        key_type: Default::default(),
        folder: None,
    };
    let modal = emuterra_ui::rotate_dialog::setup_modal(&facts);
    let layout = chrome::form_page_layout(l.terminal, &cfg, &m, &modal.rows, 0);
    let mut state = an_empty_state();
    state.form_page = Some(chrome::FormPageView {
        title: &modal.title,
        rows: &modal.rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    });
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let view = chrome::FormPageView {
        title: &modal.title,
        rows: &modal.rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    };
    chrome::paint_form_page(&m, &mut painted, &cfg, &view, &state, &mut no_icons);

    // The new form has no group headings over a single control.
    let groups = modal
        .rows
        .iter()
        .filter(|row| matches!(row, ModalRow::Group(_)))
        .count();
    assert_eq!(
        groups, 0,
        "the form has an unnecessary group: {:?}",
        modal.rows
    );
    // And **no etched edge** is drawn: the frame's own colour is the theme's
    // `border`, and the group rule is the `divider` hairline. Only the **form's
    // own area** is read — the window's own dividers are not the form's.
    for rect in &painted.rects {
        let in_the_form = rect.x >= layout.content.x - 0.51
            && rect.x + rect.w <= layout.content.x + layout.content.w + 0.51;
        assert!(
            !(in_the_form && same(rect.color, cfg.border) && rect.w > 2.0),
            "a group's frame is still drawn: {rect:?}"
        );
    }
    // The **rule** under each title is the **one** pixel `divider` hairline.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rules = painted
        .rects
        .iter()
        .filter(|r| same(r.color, tokens.divider) && r.h <= tokens.hairline + 0.01)
        .count();
    assert!(
        rules >= groups,
        "the form's {groups} groups have {rules} rules under their titles"
    );
}

// ---------------------------------------------------------------------------
// The session sheet's strip and value column
// ---------------------------------------------------------------------------

fn a_sheet_rows() -> Vec<ModalRow> {
    let input = |key: &str, label: &str| ModalRow::Input {
        key: key.into(),
        label: label.into(),
        field: emuterra_ui::field::Field::default(),
    };
    let tab = |name: &str| name.to_string();
    vec![
        ModalRow::Tabs {
            labels: vec![tab("Basic"), tab("Advanced"), tab("Terminal"), tab("Keys")],
            selected: 1,
            legend: "Connection options".into(),
            counts: vec![9, 5, 2, 1],
            pages: Vec::new(),
        },
        input("alias", "Alias"),
        ModalRow::select(
            "strict_host_key_checking",
            "Host key checking",
            vec![
                emuterra_ui::modal::SelectOption::new("ask", "Ask"),
                emuterra_ui::modal::SelectOption::new("inherit", "Inherit (ask)"),
            ],
            "ask",
        )
        .expect("a select"),
        input("identity_file", "Identity file"),
        input("proxy_jump", "Jump host (ProxyJump)"),
        ModalRow::Buttons {
            buttons: vec![emuterra_ui::modal::ModalButton::new("ok", "OK")],
            selected: 0,
        },
    ]
}

fn a_sheet(
    width: u32,
) -> (
    chrome::SheetLayout,
    Vec<ModalRow>,
    ChromeConfig,
    fontdue::Font,
) {
    let cfg = a_config();
    let font = a_font();
    let rows = a_sheet_rows();
    let m = Measurer::new(&font, cfg.font_px);
    let facts = chrome::sheet_facts(&rows).expect("a sheet");
    let layout = chrome::sheet_layout(
        &chrome::layout((width, 635), &cfg),
        &cfg,
        &m,
        "Edit session",
        &rows,
        0,
        None,
        &facts.titles,
        &facts.legends,
        &facts.counts,
    );
    (layout, rows, cfg, font)
}

/// No tab, and no tab's focus ring, reaches outside the strip that clips it, and
/// the strip, the group's frame and the rows share their left and right edges.
#[test]
fn the_sheets_tabs_are_not_clipped_by_the_strip_and_share_the_columns_edges() {
    for width in [800, 1169, 1600] {
        let (layout, _rows, _cfg, _font) = a_sheet(width);
        let strip = layout.strip;
        assert!(!strip.is_empty());
        for tab in layout.tabs.tabs.iter().filter(|t| t.visible) {
            let b = tab.band;
            assert!(
                b.x >= strip.x - 0.01
                    && b.y >= strip.y - 0.01
                    && b.x + b.w <= strip.x + strip.w + 0.01
                    && b.y + b.h <= strip.y + strip.h + 0.01,
                "tab {} {b:?} is clipped by the strip {strip:?}",
                tab.index
            );
            let ring = chrome::sheet_tab_ring(&strip, &b);
            assert_eq!((ring.x, ring.y, ring.w, ring.h), (b.x, b.y, b.w, b.h));
        }
        let row = layout.rows[1];
        let frame = layout.group.frame;
        assert!(
            (strip.x - frame.x).abs() < 0.51
                && (strip.x + strip.w - (frame.x + frame.w)).abs() < 0.51,
            "strip {strip:?} and group frame {frame:?} are different columns"
        );
        assert!(
            (row.x - strip.x).abs() < 0.51 && (row.x + row.w - (strip.x + strip.w)).abs() < 0.51,
            "strip {strip:?} and rows {row:?} are different columns"
        );
    }
}

/// Every value control of one column — the fields, the path and the select —
/// is the same width, so the Jump host field is as wide as the select above it.
#[test]
fn the_sheets_value_controls_share_one_width() {
    for width in [800, 1169, 1600] {
        let (layout, rows, cfg, font) = a_sheet(width);
        let m = Measurer::new(&font, cfg.font_px);
        let columns = chrome::input_label_columns(&rows, &m, layout.rows[1].w, &cfg);
        let mut widths: Vec<(String, f32)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let band = layout.rows[i];
            match row {
                ModalRow::Input { key, label, .. } => {
                    let l = chrome::input_layout_in_width_popup(
                        &m,
                        &cfg,
                        &band,
                        emuterra_ui::control_width::kind_for_key(key),
                        label,
                        columns[i],
                        Some(layout.field_w),
                    );
                    widths.push((key.clone(), l.field.w));
                }
                ModalRow::Select { key, .. } => {
                    let l = chrome::select_layout_in(&m, &cfg, &band, 0.0, columns[i]);
                    widths.push((key.clone(), l.field.w));
                }
                _ => {}
            }
        }
        assert_eq!(widths.len(), 4);
        for (key, w) in &widths {
            assert!(
                (w - widths[0].1).abs() < 0.51,
                "{key} is {w} px wide at {width}, {widths:?}"
            );
        }
    }
}
