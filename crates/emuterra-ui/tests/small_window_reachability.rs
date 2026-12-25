//! Nothing may be unreachable at 800×600.
//!
//! Three things would make
//! the program unusable in a small window:
//!
//! * a form page at 800×600 **loses its tail rows** and cannot scroll:
//!   the rows below the fold are neither drawn nor in the hit map, and `Tab`
//!   does not reach them. A foot that does not fit one line **drops** its
//!   buttons: the *Syntax definition* page loses *Export* and *Save*, and the
//!   *Host manager* loses *Keys in group…* and *New…*.
//! * a floating panel is centred on the **window**, so it is drawn
//!   over the sidebar instead of over the terminal band it belongs to.
//! * a **stacked** select loses its **label**: the *Add a tunnel*
//!   form shows a bare `Local (-L)` dropdown with no `Kind`, and the *New
//!   session* form shows `Always offer` with no `Auth mode`.
//!
//! ## What is under test
//!
//! * every row of the four named form pages is **reachable by `Tab`** and is in
//!   the **hit map** after the page has scrolled;
//! * every button of the *Syntax definition* and the *Host manager* **feet** is
//!   in the hit map at 800×600 — none is dropped;
//! * a **stacked** select keeps its **label**;
//! * the *Quit* confirm at 800×600 starts at the terminal band's left edge and
//!   not over the sidebar.
//!
//! ## Why the **hit map** and not the picture
//!
//! Because the defect is a control that cannot be **pressed**: a button that is
//! not in the hit map is a button that is not on the screen, and a row that is
//! not in the hit map is a row a person cannot reach. The hit map is the
//! program's own answer to "what is under the pointer".

use std::sync::Arc;
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::keyring_store::SecretStore;
use emuterra_secrets::MemoryStore;
use emuterra_termcore::Key;
use emuterra_termcore::KeyCode;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, Band, ChromeConfig, Hit};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::modal::{ModalButton, ModalRow};
use emuterra_ui::rotate_dialog::RotationSource;
use emuterra_ui::session::Session;

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The **narrowest** window the program supports — the size every finding in
/// this file is about.
const SMALL: (u32, u32) = (800, 600);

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

/// A window with **one live session** and the schema's own settings.
fn an_app(dir: &tempfile::TempDir) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let source = RotationSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: PasswordSetup {
            store: Arc::new(MemoryStore::new()) as Arc<dyn SecretStore>,
            policy: PasswordPolicy::Ask,
            cache: Arc::new(SessionCache::new(Duration::from_secs(0))),
        },
    };
    TerminalApp::with_session(
        "p4 reachable",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(source)
}

/// `Tab`, as the window's own key table says it.
fn tab() -> Key {
    Key {
        code: KeyCode::Tab,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Each is the window's **own** builder — not a fixture of this file's own
/// making — so a form that grows a row grows here too.
/// The **door** that opens a named form — the window's own builder.
type PageDoor = fn(&mut TerminalApp) -> bool;

/// The four named forms, each with the door that opens it.
fn the_four_pages() -> Vec<(&'static str, PageDoor)> {
    vec![
        ("the new session form", |app| app.open_connect_dialog()),
        ("the tunnel form", |app| app.open_tunnel_form()),
        ("the parallel run", |app| app.open_parallel_dialog()),
        ("the syntax definition", |app| app.open_syntax_editor()),
    ]
}

/// The **rows** of the open form — the panel's own rows.
fn the_rows(app: &TerminalApp) -> Vec<ModalRow> {
    app.modal_rows().to_vec()
}

/// The **hit map** of the window at `size`.
fn the_hits(app: &mut TerminalApp, size: (u32, u32)) -> chrome::HitMap {
    app.refresh_hits(size);
    app.hit_map()
}

// ---------------------------------------------------------------------------
// F3 — every row of a form page is reachable
// ---------------------------------------------------------------------------

/// Every row of every named form is **reachable by `Tab`** at 800×600 —
/// and it is in the **hit map** once the panel has scrolled to it.
///
/// The forms are centred **pop-ups** now, and the rule is the same: a row
/// below the fold is reached by `Tab` and it is a target once the panel has
/// scrolled to it.
#[test]
fn every_row_of_every_named_form_is_reachable_at_800_by_600() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (name, open) in the_four_pages() {
        let mut app = an_app(&dir);
        assert!(open(&mut app), "{name}: the form did not open");
        assert!(app.modal_is_open(), "{name}: the pop-up is not showing");
        let rows = the_rows(&app);
        assert!(!rows.is_empty(), "{name}: the form has no rows");
        // The window is **laid out** at the small size first: the panel's
        // geometry — and so the scroll — is a function of the size, and a
        // panel laid out at another size would scroll by another amount.
        the_hits(&mut app, SMALL);

        // The **focusable** rows are the ones a person reaches with `Tab`.
        let focusable: Vec<usize> = (0..rows.len()).filter(|i| rows[*i].focusable()).collect();
        assert!(
            !focusable.is_empty(),
            "{name}: the form has no focusable row at all"
        );

        // Walk the panel with `Tab` — **twice around**, so the last row is
        // reached from the top as well — and remember every row the keyboard
        // stopped on.
        let mut visited: Vec<usize> = Vec::new();
        for _ in 0..(focusable.len() * 2 + 4) {
            app.press(tab());
            let focus = app.modal_focus();
            if !visited.contains(&focus) {
                visited.push(focus);
            }
        }
        for row in &focusable {
            assert!(
                visited.contains(row),
                "{name}: row {row} is not reachable with `Tab` — the keyboard stopped on \
                 {visited:?} and the form's focusable rows are {focusable:?}"
            );
        }

        // And every one of them is a **target** once the panel has scrolled to
        // it: the hit map holds the row the panel drew.
        for row in &focusable {
            // Put the keyboard on the row and let the panel scroll to it.
            let mut guard = 0;
            while app.modal_focus() != *row && guard < 200 {
                app.press(tab());
                guard += 1;
            }
            assert_eq!(
                app.modal_focus(),
                *row,
                "{name}: the keyboard did not reach row {row}"
            );
            let hits = the_hits(&mut app, SMALL);
            // The panel's **foot** is not a row of the body: it stands at the
            // bottom of the panel and its **buttons** are the targets. Every
            // other row is a target of its own.
            let is_foot = matches!(rows[*row], ModalRow::Buttons { .. }) && *row + 1 == rows.len();
            if is_foot {
                assert!(
                    hits.modal_buttons
                        .iter()
                        .any(|spot| matches!(spot.hit, Hit::ModalButton(_))),
                    "{name}: the foot's buttons are not in the hit map at {SMALL:?}"
                );
                continue;
            }
            let found = hits
                .modal_buttons
                .iter()
                .any(|spot| matches!(spot.hit, Hit::ModalRow(index) if index == *row));
            assert!(
                found,
                "{name}: row {row} is focused and is not in the hit map at {SMALL:?} — \
                 the panel did not scroll to it"
            );
        }
    }
}

/// The panel's **body** scrolls: the hit map holds **only** the rows that are
/// drawn, and the drawn rows are **shifted** by the scroll.
#[test]
fn the_hit_map_holds_only_the_visible_rows_shifted_by_the_offset() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_syntax_editor(), "the syntax form did not open");
    let rows = the_rows(&app);
    let hits = the_hits(&mut app, SMALL);
    let visible: Vec<usize> = hits
        .modal_buttons
        .iter()
        .filter_map(|spot| match spot.hit {
            Hit::ModalRow(index) => Some(index),
            _ => None,
        })
        .filter(|index| {
            // The panel's **foot** is not a row of the body: it stands at the
            // bottom of the panel, under its own rule.
            !matches!(rows[*index], ModalRow::Buttons { .. }) || *index + 1 != rows.len()
        })
        .collect();
    assert!(
        !visible.is_empty(),
        "the panel draws no focusable row at {SMALL:?}"
    );
    // The panel has **not** scrolled yet, so the rows in the map are the
    // **first** ones — the ones the panel drew.
    assert_eq!(app.modal_scroll(), 0, "the panel starts at its first row");
    let expected_first = rows
        .iter()
        .position(|row| row.focusable())
        .expect("the form has a focusable row");
    assert_eq!(
        visible[0], expected_first,
        "the map holds rows from {} and the form's first focusable row is {expected_first}",
        visible[0]
    );
    // The rows in the map are **consecutive** — the visible page is a window
    // over the rows, not a selection of them.
    for pair in visible.windows(2) {
        assert_eq!(
            pair[1],
            pair[0] + 1,
            "the map holds rows {visible:?} and they are not consecutive"
        );
    }
    // And the rows **below the fold** are **not** in the map: a target for
    // something that is not on screen is a click on a control nobody can see.
    // The rows below the fold are reached by **scrolling** — the other test
    // in this file walks them with `Tab`.
    assert!(
        rows.len() > visible.len(),
        "the syntax form has {} rows and the map holds {} — the panel does not scroll",
        rows.len(),
        visible.len()
    );
    // The panel **says** where it is: the `rows N–M of K` note stands in its
    // foot, and it is there because the body does not fit whole.
    assert!(
        chrome::modal_scroll_note(0, visible.len(), rows.len()).is_some(),
        "the panel scrolls and does not say so"
    );
}

// ---------------------------------------------------------------------------
// F3 — the foot never drops a button
// ---------------------------------------------------------------------------

/// Every button of the *Syntax definition*'s foot is in the hit map at 800×600.
#[test]
fn every_button_of_the_syntax_definitions_foot_is_in_the_hit_map_at_800_by_600() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_syntax_editor(), "the syntax form did not open");
    let rows = the_rows(&app);
    let Some(ModalRow::Buttons { buttons, .. }) = rows.last() else {
        panic!("the syntax form has no foot: {rows:?}");
    };
    let expected = buttons.len();
    assert_eq!(expected, 5, "the syntax form's foot has five buttons");

    let hits = the_hits(&mut app, SMALL);
    let found = hits
        .modal_buttons
        .iter()
        .filter(|spot| matches!(spot.hit, Hit::ModalButton(_)))
        .count();
    assert!(
        found >= expected,
        "the foot has {expected} buttons and the hit map holds {found} — some are dropped"
    );
}

/// Every button of the *Host manager*'s foot is in the hit map at 800×600.
#[test]
fn every_button_of_the_host_managers_foot_is_in_the_hit_map_at_800_by_600() {
    // The **Hosts page**'s foot: the whole-window commands at the left and
    // the page's own action at the right.
    let buttons = emuterra_ui::hosts_page::foot_buttons();
    let expected = buttons.len();
    assert_eq!(expected, 4, "the Hosts page's foot has four buttons");

    // The **geometry** is what drops them: the foot's band is measured and the
    // buttons are laid out in it.
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let inner = Band {
        x: l.terminal.x + tokens.foot_pad,
        y: l.terminal.y + tokens.foot_pad,
        w: (l.terminal.w - 2.0 * tokens.foot_pad).max(0.0),
        h: tokens.button_h,
    };
    let bands = chrome::modal_button_bands_in(&m, &cfg, &inner, &buttons, true);
    assert_eq!(
        bands.len(),
        expected,
        "the foot's band holds {} of {expected} buttons — the rest are dropped",
        bands.len()
    );
    for (index, band) in bands.iter().enumerate() {
        assert!(
            !band.is_empty(),
            "button {index} has no band — it is dropped"
        );
    }
}

/// A foot that does not fit one line **wraps** onto a second line — it never
/// drops a button.
#[test]
fn a_foot_that_does_not_fit_wraps_onto_a_second_line() {
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let buttons: Vec<ModalButton> = ["Cancel", "Fill with samples", "Import", "Export", "Save"]
        .into_iter()
        .map(|label| ModalButton::new(label, label))
        .collect();
    // A band **narrower** than the buttons need.
    let row = Band {
        x: 0.0,
        y: 0.0,
        w: 200.0,
        h: tokens.button_h,
    };
    let bands = chrome::modal_button_bands_in(&m, &cfg, &row, &buttons, true);
    assert_eq!(
        bands.len(),
        buttons.len(),
        "a narrow foot drops {} of {} buttons",
        buttons.len() - bands.len(),
        buttons.len()
    );
    let first = bands[0];
    let second =
        bands.iter().find(|b| b.y > first.y).copied().expect(
            "a foot that does not fit has no second line — the buttons are dropped instead",
        );
    assert!(
        second.y >= first.y + first.h,
        "the second line is at {} and the first ends at {}",
        second.y,
        first.y + first.h
    );
}

// ---------------------------------------------------------------------------
// F11 — a stacked select keeps its label
// ---------------------------------------------------------------------------

/// The *Add a tunnel* form's **stacked** select keeps its **label** — `Kind`.
#[test]
fn a_stacked_select_keeps_its_label() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_tunnel_form(), "the tunnel form did not open");
    let rows = the_rows(&app);
    let Some((index, label)) = rows.iter().find_map(|row| match row {
        ModalRow::Select { label, .. } => Some((0usize, label.clone())),
        _ => None,
    }) else {
        panic!("the tunnel form has no select: {rows:?}");
    };
    assert!(
        !label.is_empty(),
        "the tunnel form's select has no label at all"
    );

    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let layout = chrome::form_page_layout(l.terminal, &cfg, &m, &rows, 0);
    assert!(
        layout.columns.stacked,
        "the tunnel form does not stack at {SMALL:?} — the finding is about the stacked page"
    );

    // The **painted** page carries the label.
    let state = a_state();
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let view = chrome::FormPageView {
        title: "Add a tunnel",
        rows: &rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    };
    chrome::paint_form_page(&m, &mut c, &cfg, &view, &state, &mut no_icons);
    assert!(
        c.labels.iter().any(|l| l.text == label),
        "the stacked select's label {label:?} is not drawn: {:?}",
        c.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    let _ = index;
}

/// The *New session* form's **stacked** select keeps its **label** —
/// `Auth mode`.
#[test]
fn the_new_sessions_stacked_select_keeps_its_label() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_connect_dialog(), "the connect form did not open");
    let rows = the_rows(&app);
    let (select_row, label) = rows
        .iter()
        .enumerate()
        .find_map(|(i, row)| match row {
            ModalRow::Select { label, .. } => Some((i, label.clone())),
            _ => None,
        })
        .expect("the connect form has a select");

    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    // The select is reached by **scrolling** to it: at 800×600 the form is taller
    // than the band (the *Browse…* key-file row stands above the select), so the
    // select is below the fold at scroll 0 — the same reachability rule the F3
    // walk proves. The claim here is the **stacked label**, so the page is
    // scrolled to the select's own row and the label is asked for there.
    let layout = chrome::form_page_layout(l.terminal, &cfg, &m, &rows, select_row);
    assert!(
        layout.columns.stacked,
        "the connect form stacks at {SMALL:?}"
    );

    let state = a_state();
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let view = chrome::FormPageView {
        title: "New session",
        rows: &rows,
        focus: None,
        layout: &layout,

        select_popup: None,
    };
    chrome::paint_form_page(&m, &mut c, &cfg, &view, &state, &mut no_icons);
    assert!(
        c.labels.iter().any(|l| l.text == label),
        "the stacked select's label {label:?} is not drawn"
    );
}

// ---------------------------------------------------------------------------
// F4 — a floating panel is centred on the terminal band
// ---------------------------------------------------------------------------

/// The *Quit* confirm at 800×600 starts at the terminal band's **left** — and
/// not over the sidebar.
#[test]
fn the_quit_confirm_is_centred_on_the_terminal_band_at_800_by_600() {
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let modal = emuterra_ui::modal::Modal::new(
        "Quit emuterra?",
        vec![
            ModalRow::Text("Two sessions are open.".into()),
            ModalRow::Text("Quit anyway?".into()),
        ],
    );
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    assert!(
        geo.band.x >= l.terminal.x - 0.51,
        "the panel starts at {} and the terminal band starts at {} — the panel is over the sidebar",
        geo.band.x,
        l.terminal.x
    );
}

/// The panel is **centred** on the band — and not merely pushed to its left.
#[test]
fn a_floating_panel_is_centred_on_the_terminal_band() {
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let modal = emuterra_ui::modal::Modal::new("Quit emuterra?", vec![ModalRow::Text("x".into())]);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    let band = l.terminal;
    let expected = band.x + (band.w - geo.band.w) * 0.5;
    assert!(
        (geo.band.x - expected).abs() < 4.0,
        "the panel starts at {} and the band's centre would put it at {}",
        geo.band.x,
        expected
    );
}

/// A panel **wider than the band** is centred on the **window** — as before.
#[test]
fn a_panel_wider_than_the_band_is_centred_on_the_window() {
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout((560, 600), &cfg);
    let modal = emuterra_ui::modal::Modal::new("Quit emuterra?", vec![ModalRow::Text("x".into())]);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    assert!(
        geo.band.w > l.terminal.w,
        "the panel is {} wide and the band is {} — the case is not the one the test is about",
        geo.band.w,
        l.terminal.w
    );
    let expected = l.window.x + (l.window.w - geo.band.w) * 0.5;
    assert!(
        (geo.band.x - expected).abs() < 4.0,
        "a panel wider than the band starts at {} and the window's centre would put it at {}",
        geo.band.x,
        expected
    );
}

// ---------------------------------------------------------------------------
// The chrome's empty state
// ---------------------------------------------------------------------------

/// The chrome's **empty** state — every field, and nothing in any of them.
fn a_state() -> chrome::ChromeState<'static> {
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
        selected_row: None,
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
