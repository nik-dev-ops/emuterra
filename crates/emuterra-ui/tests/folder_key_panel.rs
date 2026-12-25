//! The **Folder key** panel is a floating form with a *Browse…*
//! button and the default key location in its field.
//!
//! Three things, in one request:
//!
//! * the *Folder key* form is a **popup** and not a tab page — it is short,
//!   and a page gave it a whole tab and a whole band;
//! * it has a **Browse…** button that opens the **OS's own file picker**, the
//!   same one the *Install key* form's *Browse…* opens;
//! * and the button points at the **default key location** — `~/.ssh` on
//!   Linux and `%USERPROFILE%\.ssh` on Windows — so the field shows the key a
//!   host of this machine would use and the person can accept it without
//!   typing it.
//!
//! And the whole thing wears the **same new design** the *Install key* form
//! wears: the group look, the framed buttons, the one label column and the
//! one field width.
//!
//! ## What is under test
//!
//! * the panel is a **floating panel** and not a page in the band;
//! * the *Key file* row shows the **default key location**;
//! * *Browse…* is a **button** — a plate and a hit band — and it asks the OS
//!   for **one file** **in the keys directory**;
//! * a chosen key file lands in the field;
//! * and the panel's groups wear the **group look** (a title, a **one**
//!   pixel rule and **no** frame).
//!
//! ## Why the **hit map** and not the picture
//!
//! Because the defect is a control that cannot be **pressed** and a path that
//! cannot be **read**: the hit map is the program's own answer to "what is
//! under the pointer", and the painted chrome is its own answer to "what is
//! on the screen".

use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, Hit, Measurer};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::file_dialog::{on_worker, FilePicker, Pick, PickHandle, PickRequest, PickerError};
use emuterra_ui::modal::{ButtonRole, Modal, ModalRow};
use emuterra_ui::rotate_dialog::RotationSource;

/// The window's size.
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

/// The chrome's **empty** state — everything closed.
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

/// A picker that records what it was asked and answers what it was told.
struct Fake {
    asked: Mutex<Vec<PickRequest>>,
    answer: Mutex<Option<Result<Pick, PickerError>>>,
}

impl Fake {
    fn new(answer: Result<Pick, PickerError>) -> Arc<Self> {
        Arc::new(Fake {
            asked: Mutex::new(Vec::new()),
            answer: Mutex::new(Some(answer)),
        })
    }
}

impl FilePicker for Fake {
    fn pick_save(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Err(PickerError::NoPicker))
    }
    fn pick_open(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().unwrap().push(request);
        let answer = self.answer.lock().unwrap().take().expect("one answer");
        on_worker(move || answer)
    }
}

/// The key text a **fake** private key file holds.
const KEY_TEXT: &str =
    "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n";

/// The window's **rotation source** — the ssh config, the bookmarks and the
/// key type the folder key panel reads.
fn a_source(dir: &tempfile::TempDir) -> RotationSource {
    RotationSource {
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
    }
}

/// A window with the folder key panel's source and `picker`.
fn an_app(dir: &tempfile::TempDir, picker: Arc<Fake>) -> TerminalApp {
    std::fs::write(dir.path().join("config"), "").unwrap();
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "folder key",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(a_source(dir))
    .with_file_picker(picker)
}

/// The **panel** the folder key builder makes.
fn the_panel(dir: &tempfile::TempDir) -> Modal {
    emuterra_ui::folder_key_dialog::modal("prod", &a_source(dir), None)
}

/// The value of the panel's *Key file* row.
fn the_file_value(rows: &[ModalRow]) -> String {
    rows.iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. }
                if key == emuterra_ui::folder_key_dialog::FILE_FIELD =>
            {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .expect("the Key file row")
}

// ---------------------------------------------------------------------------
// The panel
// ---------------------------------------------------------------------------

/// The folder key is a **floating panel** and not a page in the band.
///
/// The form is **short** — three sentences, one field, a button and a foot —
/// and a page gave it a whole tab and a whole band: the panel is **sized to
/// its own rows** and stands over the terminal band, like the *Install key*
/// form.
#[test]
fn the_folder_key_is_a_floating_panel() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir, Fake::new(Err(PickerError::NoPicker)));
    assert!(
        app.open_folder_key("prod"),
        "the folder key panel did not open"
    );
    assert!(app.modal_is_open(), "the panel is showing");
    assert!(
        !app.form_page_is_shown(),
        "and it is not a page in the band: a page is a tab"
    );
    assert!(app.panel_is_open(), "the content is open");
}

/// The *Key file* row shows the **default key location**.
///
/// `~/.ssh/id_ed25519` on Linux and `%USERPROFILE%\.ssh\id_ed25519` on
/// Windows — the key a host of this machine would use if it had none of its
/// own. The panel's field says so, so the person sees the path they are
/// about to choose and can press *Use this file* without typing it.
#[test]
fn the_key_file_row_shows_the_default_key_location() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let value = the_file_value(&panel.rows);
    let default = emuterra_ui::folder_key_dialog::default_key_file(&a_source(&dir))
        .expect("the default key location is known")
        .display()
        .to_string();
    assert_eq!(value, default, "the field shows the default key location");
    assert!(
        value.ends_with("id_ed25519"),
        "the default key is the one the settings name: {value:?}"
    );
}

/// The panel has no heading above a single control .
#[test]
fn the_panel_avoids_one_control_group_headings() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    let groups = panel
        .rows
        .iter()
        .filter(|row| matches!(row, ModalRow::Group(_)))
        .count();
    assert_eq!(
        groups, 0,
        "the panel has no one-control group heading: {:?}",
        panel.rows
    );

    let mut state = an_empty_state();
    state.modal = Some(chrome::ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: &panel.title,
        rows: &panel.rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("folder"),
        focus: None,
        select_popup: None,
    });
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);

    // And **no etched frame**: the frame's own colour is the theme's `border`.
    // Only the **panel's own area** is read — the window's own dividers are
    // not the panel's.
    for rect in &painted.rects {
        let in_the_panel =
            rect.x >= geo.band.x - 0.51 && rect.x + rect.w <= geo.band.x + geo.band.w + 0.51;
        assert!(
            !(in_the_panel && same(rect.color, cfg.border) && rect.w > 2.0 && rect.h > 2.0),
            "a group's frame is still drawn: {rect:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The Browse… button
// ---------------------------------------------------------------------------

/// *Browse…* is a **button** — a plate and a hit band — and not a word.
#[test]
fn the_browse_button_is_a_button() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);

    // The button is in the **body** — a row of buttons that is not the foot.
    let Some((index, row)) = panel.rows.iter().enumerate().find(|(_, row)| {
        matches!(row, ModalRow::Buttons { buttons, .. } if buttons
            .iter()
            .any(|b| b.key == emuterra_ui::folder_key_dialog::BROWSE))
    }) else {
        panic!("the panel has no Browse button: {:?}", panel.rows);
    };
    let ModalRow::Buttons { buttons, .. } = row else {
        unreachable!()
    };
    let ordinal = buttons
        .iter()
        .position(|b| b.key == emuterra_ui::folder_key_dialog::BROWSE)
        .expect("the row has the Browse button");

    let mut state = an_empty_state();
    state.modal = Some(chrome::ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: &panel.title,

        rows: &panel.rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("folder"),
        focus: None,

        select_popup: None,
    });
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);

    // The **hit** is a target of its own, and it is the **painted** band.
    let hit = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalButton(ordinal))
        .map(|spot| spot.band)
        .unwrap_or_else(|| panic!("the Browse button is not a target"));
    assert!(!hit.is_empty(), "the button has a place");
    let plate = painted
        .rects
        .iter()
        .find(|r| {
            (r.x - hit.x).abs() < 0.51
                && (r.y - hit.y).abs() < 0.51
                && (r.w - hit.w).abs() < 0.51
                && (r.h - hit.h).abs() < 0.51
        })
        .unwrap_or_else(|| panic!("the Browse button has no plate at {hit:?}"));
    assert!(
        same(plate.color, tokens.btn2_fill),
        "the Browse button is not the `Secondary` fill: {plate:?}"
    );
    assert!(
        plate.border > 0.0 && same(plate.border_color, tokens.divider),
        "the Browse button has no `divider` rim: {plate:?}"
    );
    // And the row is a **body** row: the foot is the panel's **last** row.
    assert!(
        index + 1 < panel.rows.len(),
        "the Browse button is in the body and the foot is the last row"
    );
    // The button is a **Secondary**: the action the panel exists for is *Use
    // this file*, and the Browse is the way to it.
    let button = &buttons[ordinal];
    assert_eq!(button.role, ButtonRole::Secondary);
}

/// *Browse…* asks the **OS's own dialog** for **one file**, **in the keys
/// directory** — the same request the *Install key* form's *Browse…* opens.
#[test]
fn browse_asks_the_os_for_one_file_in_the_keys_directory() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let picker = Fake::new(Err(PickerError::NoPicker));
    let mut app = an_app(&dir, picker.clone());
    assert!(app.open_folder_key("prod"), "the panel did not open");

    // The **Browse** button is pressed.
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::folder_key_dialog::BROWSE)
        .map(|(ordinal, _, _)| ordinal)
        .expect("the Browse button");
    app.modal_button_press(ordinal);

    // The picker was asked, and the question is the program's own.
    let asked = picker.asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "the picker was asked once: {asked:?}");
    let request = &asked[0];
    assert!(
        !request.multiple,
        "the question is **one** file: {request:?}"
    );
    assert!(!request.directory, "and not a folder: {request:?}");
    assert_eq!(
        request.folder.as_deref(),
        Some(dir.path()),
        "the dialog opens in the keys directory — the ssh config's own"
    );
}

/// A chosen key file lands in the **field**.
#[test]
fn a_chosen_key_file_lands_in_the_field() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let key = dir.path().join("id_ed25519");
    std::fs::write(&key, KEY_TEXT).unwrap();
    let picker = Fake::new(Ok(Pick::Chosen(vec![key.clone()])));
    let mut app = an_app(&dir, picker);
    assert!(app.open_folder_key("prod"), "the panel did not open");
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::folder_key_dialog::BROWSE)
        .map(|(ordinal, _, _)| ordinal)
        .expect("the Browse button");
    app.modal_button_press(ordinal);

    // The answer arrives on the window's next tick.
    for _ in 0..400 {
        if app.tick_file_pick() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let value = the_file_value(app.modal_rows());
    assert_eq!(
        value,
        key.display().to_string(),
        "the chosen file is in the field"
    );
}

/// A **cancelled** picker leaves the field as it was.
#[test]
fn a_cancelled_picker_leaves_the_field_as_it_was() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let picker = Fake::new(Ok(Pick::Cancelled));
    let mut app = an_app(&dir, picker);
    assert!(app.open_folder_key("prod"), "the panel did not open");
    let before = the_file_value(app.modal_rows());
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::folder_key_dialog::BROWSE)
        .map(|(ordinal, _, _)| ordinal)
        .expect("the Browse button");
    app.modal_button_press(ordinal);
    for _ in 0..400 {
        if app.tick_file_pick() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let after = the_file_value(app.modal_rows());
    assert_eq!(before, after, "a cancel changes nothing");
}

/// The panel's **field** is the *Key file* row and it is the only field.
#[test]
fn the_panel_has_one_field_and_it_is_the_key_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let inputs: Vec<&str> = panel
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Input { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        inputs,
        vec![emuterra_ui::folder_key_dialog::FILE_FIELD],
        "the panel has one field and it is the Key file row"
    );
}

/// The **band** the panel's field is drawn in is the **field's** own band — the
/// one label column and the one field width of the form.
#[test]
fn the_field_shares_the_forms_one_label_column() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    let row = panel
        .rows
        .iter()
        .position(|row| {
            matches!(row, ModalRow::Input { key, .. } if key == emuterra_ui::folder_key_dialog::FILE_FIELD)
        })
        .expect("the Key file row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, row).expect("the row is drawn");
    // A panel with **groups** is a **form**: it has the form page's one
    // label column and the one field width.
    let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
    let columns = emuterra_ui::form_page::form_columns(
        inner_w,
        emuterra_ui::form_page::form_label_column(&panel.rows, &m, &cfg),
        &cfg,
    );
    let field = chrome::input_layout_in(
        &m,
        &cfg,
        &band,
        emuterra_ui::control_width::ControlKind::Path,
        "Key file",
        &columns,
        columns.stacked,
    )
    .field;
    assert!(!field.is_empty(), "the field has a place: {field:?}");
    assert!(
        field.x >= band.x + columns.label_col - 0.51,
        "the field stands on the form's one label column: {field:?}"
    );
}

/// The panel's **foot** is the last row and it carries the actions.
#[test]
fn the_foot_is_the_panels_last_row() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let Some(ModalRow::Buttons { buttons, .. }) = panel.rows.last() else {
        panic!("the panel's last row is not its foot: {:?}", panel.rows);
    };
    let keys: Vec<&str> = buttons.iter().map(|b| b.key.as_str()).collect();
    assert!(
        keys.contains(&emuterra_ui::folder_key_dialog::USE_FILE),
        "the foot carries the panel's action: {keys:?}"
    );
    assert!(
        keys.contains(&emuterra_ui::folder_key_dialog::GENERATE),
        "and the other answers: {keys:?}"
    );
}

/// The panel's title names the **folder** it is about.
#[test]
fn the_title_names_the_folder() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    assert!(
        panel.title.contains("prod"),
        "the title names the folder: {:?}",
        panel.title
    );
    assert!(
        !panel.rows.iter().any(|row| matches!(
            row,
            ModalRow::Heading(text) if text.contains("prod")
        )),
        "and the body does not repeat it: {:?}",
        panel.rows
    );
}

/// The **band** of the panel's own field is inside the panel's frame — the
/// content does not touch the edge.
#[test]
fn the_content_stays_inside_the_panel() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let panel = the_panel(&dir);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    let pad = chrome::modal_pad(&cfg);
    let inner = Band {
        x: geo.band.x + pad,
        y: geo.band.y,
        w: (geo.band.w - 2.0 * pad).max(0.0),
        h: geo.band.h,
    };
    for (index, row) in panel.rows.iter().enumerate() {
        let Some(band) = chrome::modal_row_band(&geo, &cfg, &m, index) else {
            continue;
        };
        assert!(
            band.x >= inner.x - 0.51 && band.x + band.w <= inner.x + inner.w + 0.51,
            "row {index} ({row:?}) reaches the panel's edge: {band:?} in {inner:?}"
        );
    }
}
