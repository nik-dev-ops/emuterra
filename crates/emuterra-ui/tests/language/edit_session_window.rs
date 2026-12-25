//! The **Edit session window** (dialog-windows plan, chrome follow-up B3): the
//! window is as tall as the tallest section, so switching sections never resizes
//! it and no section is clipped or scrolled, in English and in Serbian.

use std::sync::Arc;

use emuterra_secrets::MemoryStore;
use emuterra_session::i18n::Translator;
use emuterra_ui::chrome::{self, Band, ChromeConfig, Measurer, PanelFrame};
use emuterra_ui::dialog_link::DialogRequest;
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::host_details_dialog::{HostSource, TestClock};
use emuterra_ui::modal::{ModalRow, PanelKind};

fn font_bytes() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font")
}

/// The bundled UI faces (Inter), so the measurements are the product's own and not
/// the test font's.
fn ui_font(name: &str) -> fontdue::Font {
    let bytes = std::fs::read(format!(
        "{}/../../assets/fonts/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("the bundled UI font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn faces() -> emuterra_termgpu::Faces {
    let mut faces = emuterra_termgpu::Faces::single(
        emuterra_termgpu::atlas::load_font(&font_bytes()).expect("the font loads"),
    );
    faces.ui = ui_font("Inter-Regular.ttf");
    faces.ui_strong = ui_font("Inter-SemiBold.ttf");
    faces
}

fn env() -> DialogEnv {
    DialogEnv {
        settings: emuterra_session::Settings::default(),
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::SharedFaces::from(faces()),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

/// An application with the Edit session sheet of `web-1` open as a dialog window.
fn an_app_with_the_sheet(dir: &std::path::Path) -> emuterra_ui::TerminalApp {
    std::fs::write(
        dir.join("config"),
        "Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n",
    )
    .expect("the ssh config");
    std::fs::write(
        dir.join("bookmarks.toml"),
        "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.11\"\nport = 2222\n\
         user = \"deploy\"\nauth = { mode = \"ask\", remember = true }\n\
         legacy_algorithms = true\nidentity_file = \"~/.ssh/id_ed25519\"\n\
         note = \"\"\ntags = []\ntunnels = []\n",
    )
    .expect("the bookmarks");
    let settings = emuterra_session::Settings::default();
    let app = emuterra_ui::TerminalApp::with_session(
        "edit-session-window",
        emuterra_ui::session::Session::placeholder(80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes()).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    let mut app = app.with_host_source(HostSource {
        ssh_config: dir.join("config"),
        bookmarks: dir.join("bookmarks.toml"),
        settings_path: Some(dir.join("settings.toml")),
        store: {
            let store = MemoryStore::new();
            emuterra_secrets::SecretStore::set(
                &store,
                &emuterra_secrets::SecretKey::ssh("192.0.2.11", 2222, "deploy"),
                &emuterra_secrets::Secret::new("hunter2"),
            )
            .expect("a saved password");
            Arc::new(store)
        },
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(TestClock::new()),
    });
    app.set_dialog_windows(true);
    assert!(app.open_host_details("web-1"), "the sheet opens");
    app
}

/// Rows that have lines but no band in a window of `client`: clipped or scrolled out.
fn clipped(rows: &[ModalRow], title: &str, client: Band) -> Vec<usize> {
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = ui_font("Inter-Regular.ttf");
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(PanelFrame::Window { client }, PanelKind::Editor, || {
        chrome::modal_geometry(&l, &cfg, &m, title, rows, 0, None)
    });
    (0..rows.len().saturating_sub(1))
        .filter(|i| geo.row_lines[*i] > 0 && chrome::modal_row_band(&geo, &cfg, &m, *i).is_none())
        .collect()
}

fn every_section_fits_the_window(language: &str) {
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_with_the_sheet(dir.path());
    let requests = app.take_dialog_requests();
    let Some(DialogRequest::Open(view)) = requests.into_iter().next() else {
        panic!("the sheet asks for a window");
    };
    let window = DialogWindow::new(view.clone(), None, Some(env()));
    let (w, h) = window.size();
    let (min_w, min_h) = PanelKind::Editor.min_size();
    assert!(w as f32 >= min_w && h as f32 >= min_h, "{w}x{h}");
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: w as f32,
        h: h as f32,
    };
    let nav = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Nav { .. }))
        .expect("the navigation list");
    let sections = match &app.modal_rows()[nav] {
        ModalRow::Nav { items, .. } => items.len(),
        _ => unreachable!(),
    };
    println!("EDITSESSION {language} window {w}x{h}");
    for section in 0..sections {
        assert!(app.sheet_nav_click(nav, section), "section {section}");
        let rows = app.modal_rows().to_vec();
        let gone = clipped(&rows, &view.title, client);
        assert!(
            gone.is_empty(),
            "[{language}] section {section} clips rows {gone:?} in the {w}x{h} window"
        );
    }
}

#[test]
fn every_edit_session_section_fits_the_one_window_in_english() {
    let _language = super::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    every_section_fits_the_window("en");
}

#[test]
fn every_edit_session_section_fits_the_one_window_in_serbian() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    every_section_fits_the_window("sr");
}

type InlineRow = (Vec<(Band, bool)>, Band);

/// The ordinals, rows and bands of the buttons of every inline action row of the
/// form (not the foot, not a trailing button), with the value column's x and right edge.
fn inline_rows(language: &str) -> (Vec<InlineRow>, f32, f32) {
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_with_the_sheet(dir.path());
    let Some(DialogRequest::Open(view)) = app.take_dialog_requests().into_iter().next() else {
        panic!("the sheet asks for a window");
    };
    inline_rows_of(language, view)
}

fn inline_rows_of(
    language: &str,
    view: emuterra_ui::dialog_link::DialogView,
) -> (Vec<InlineRow>, f32, f32) {
    let window = DialogWindow::new(view.clone(), None, Some(env()));
    let (w, h) = window.size();
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: w as f32,
        h: h as f32,
    };
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = ui_font("Inter-Regular.ttf");
    let m = Measurer::new(&font, cfg.font_px);
    let facts = chrome::DialogFacts {
        modal: &view.modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind: PanelKind::Editor,
        title: &view.title,
    };
    let mut hits = chrome::HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let select = hits
        .modal_buttons
        .iter()
        .find(|s| matches!(s.hit, chrome::Hit::ModalSelect { .. }))
        .expect("the sign-in select stands in the value column")
        .band;
    let last = view.modal.rows.len() - 1;
    let mut ordinal = 0;
    let mut rows = Vec::new();
    for (i, row) in view.modal.rows.iter().enumerate() {
        let ModalRow::Buttons { buttons, .. } = row else {
            continue;
        };
        let first = ordinal;
        ordinal += buttons.len();
        if i == last || chrome::is_trailing_row(row) {
            continue;
        }
        let row_band = hits
            .modal_buttons
            .iter()
            .find(|s| s.hit == chrome::Hit::ModalRow(i))
            .unwrap_or_else(|| panic!("[{language}] row {i} has a band"))
            .band;
        let bands = (first..ordinal)
            .map(|o| {
                let band = hits
                    .modal_buttons
                    .iter()
                    .find(|s| s.hit == chrome::Hit::ModalButton(o))
                    .unwrap_or_else(|| panic!("[{language}] button {o} has a target"))
                    .band;
                let separated = match row {
                    ModalRow::Buttons { buttons, .. } => buttons[o - first].separated,
                    _ => false,
                };
                (band, separated)
            })
            .collect();
        rows.push((bands, row_band));
    }
    (rows, select.x, select.x + select.w)
}

fn inline_action_rows_wrap_to_the_value_column(language: &str, must_wrap: bool) {
    let (rows, value_x, value_right) = inline_rows(language);
    check_inline_rows(language, must_wrap, rows, value_x, value_right);
}

fn check_inline_rows(
    language: &str,
    must_wrap: bool,
    rows: Vec<InlineRow>,
    value_x: f32,
    value_right: f32,
) {
    assert!(
        !rows.is_empty(),
        "[{language}] the form has inline action rows"
    );
    let mut wrapped = false;
    for (bands, row) in &rows {
        let mut lines: Vec<Vec<&(Band, bool)>> = Vec::new();
        for band in bands {
            match lines.last_mut() {
                Some(line) if (line[0].0.y - band.0.y).abs() < 0.5 => line.push(band),
                _ => lines.push(vec![band]),
            }
        }
        wrapped |= lines.len() > 1;
        for (n, line) in lines.iter().enumerate() {
            assert!(
                (line[0].0.x - value_x).abs() < 0.5,
                "[{language}] line {n} of {row:?} starts at {} and not at the value column {value_x}",
                line[0].0.x
            );
            for pair in line.windows(2) {
                let want = if pair[1].1 { 24.0 } else { 8.0 };
                assert!(
                    (pair[1].0.x - (pair[0].0.x + pair[0].0.w) - want).abs() < 0.5,
                    "[{language}] the gap between two buttons is not {want} px: {pair:?}"
                );
            }
            let right = line.last().map_or(0.0, |b| b.0.x + b.0.w);
            assert!(
                right <= value_right + 0.5,
                "[{language}] a line ends at {right}, past the value column's edge {value_right}"
            );
            if n > 0 {
                let above = lines[n - 1][0].0;
                assert!(
                    (line[0].0.y - (above.y + above.h) - 8.0).abs() < 0.5,
                    "[{language}] two lines of buttons are not 8 px apart"
                );
            }
        }
        let bottom = bands.iter().map(|b| b.0.y + b.0.h).fold(0.0, f32::max);
        assert!(
            bands[0].0.y >= row.y - 0.5 && bottom <= row.y + row.h + 0.5,
            "[{language}] the buttons {bands:?} leave their row {row:?}"
        );
    }
    assert!(
        wrapped || !must_wrap,
        "[{language}] no inline action row wrapped, so nothing was proved"
    );
}

#[test]
fn inline_action_rows_wrap_to_the_value_column_in_english() {
    let _language = super::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    inline_action_rows_wrap_to_the_value_column("en", false);
}

#[test]
fn the_serbian_password_actions_wrap_cleanly_to_the_value_column() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    // The shortened Serbian key-file labels leave nothing to wrap in the real form (that
    // is the point of the shortening); the wrap rule itself is proved on a row of long
    // labels below.
    inline_action_rows_wrap_to_the_value_column("sr-Latn", false);
}

#[test]
fn a_row_of_long_compact_buttons_wraps_to_the_value_column() {
    use emuterra_ui::modal::{Modal, ModalButton, ModalPurpose};
    let modal = Modal::new(
        "Wrap",
        vec![
            ModalRow::Group("One".into()),
            ModalRow::select(
                "mode",
                "Mode",
                vec![emuterra_ui::modal::SelectOption::new("a", "Alpha")],
                "a",
            )
            .expect("a select"),
            ModalRow::Buttons {
                buttons: [
                    "Install the public key on the server now",
                    "Read every key the server accepts",
                    "Rotate the private key of this host",
                    "Copy the fingerprint to the clipboard",
                ]
                .iter()
                .enumerate()
                .map(|(i, l)| ModalButton::new(&format!("b{i}"), *l).compact())
                .collect(),
                selected: 0,
            },
            ModalRow::Input {
                key: "x".into(),
                label: "X".into(),
                field: emuterra_ui::field::Field::default(),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("ok", "Save").primary()],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Host);
    let view = emuterra_ui::dialog_link::DialogView {
        kind: PanelKind::Editor,
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: true,
    };
    let (rows, value_x, value_right) = inline_rows_of("synthetic", view);
    check_inline_rows("synthetic", true, rows, value_x, value_right);
}

/// The sign-in rows of the Basic section as the window lays them out: the hit map, the
/// painted plates and the buttons of every row, by index.
struct Basic {
    rows: Vec<ModalRow>,
    hits: chrome::HitMap,
    out: emuterra_termgpu::pipeline::Chrome,
    value_x: f32,
    value_right: f32,
}

fn basic(_language: &str) -> Basic {
    section(0)
}

fn section(index: usize) -> Basic {
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_with_the_sheet(dir.path());
    let Some(DialogRequest::Open(view)) = app.take_dialog_requests().into_iter().next() else {
        panic!("the sheet asks for a window");
    };
    let window = DialogWindow::new(view.clone(), None, Some(env()));
    let (w, h) = window.size();
    let mut view = view;
    if index > 0 {
        let nav = app
            .modal_rows()
            .iter()
            .position(|row| matches!(row, ModalRow::Nav { .. }))
            .expect("the navigation list");
        assert!(app.sheet_nav_click(nav, index));
        view.modal.rows = app.modal_rows().to_vec();
    }
    let client = Band {
        x: 0.0,
        y: 0.0,
        w: w as f32,
        h: h as f32,
    };
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = ui_font("Inter-Regular.ttf");
    let m = Measurer::new(&font, cfg.font_px);
    let facts = chrome::DialogFacts {
        modal: &view.modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind: PanelKind::Editor,
        title: &view.title,
    };
    let mut hits = chrome::HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let mut out = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
    chrome::paint_dialog(
        &m,
        &mut out,
        &cfg,
        client,
        &facts,
        &chrome::DialogInteraction::default(),
        &mut emuterra_ui::icons::no_icons(),
    );
    let select = hits
        .modal_buttons
        .iter()
        .find(|s| matches!(s.hit, chrome::Hit::ModalSelect { .. }))
        .map_or(
            Band {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            |s| s.band,
        );
    Basic {
        rows: view.modal.rows.clone(),
        hits,
        out,
        value_x: select.x,
        value_right: select.x + select.w,
    }
}

impl Basic {
    fn row_band(&self, i: usize) -> Band {
        self.hits
            .modal_buttons
            .iter()
            .find(|s| s.hit == chrome::Hit::ModalRow(i))
            .expect("the row has a band")
            .band
    }

    fn plate(&self, i: usize) -> Band {
        let band = self.row_band(i);
        self.out
            .rects
            .iter()
            .filter(|r| r.border > 0.0 && r.y >= band.y - 1.0 && r.y + r.h <= band.y + band.h + 1.0)
            .map(|r| Band {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .max_by(|a, b| a.w.total_cmp(&b.w))
            .expect("the row has a plate")
    }

    fn buttons_of(&self, row: usize) -> Vec<Band> {
        let mut ordinal = 0;
        for (i, r) in self.rows.iter().enumerate() {
            if let ModalRow::Buttons { buttons, .. } = r {
                if i == row {
                    return (ordinal..ordinal + buttons.len())
                        .map(|o| {
                            self.hits
                                .modal_buttons
                                .iter()
                                .find(|s| s.hit == chrome::Hit::ModalButton(o))
                                .expect("a button target")
                                .band
                        })
                        .collect();
                }
                ordinal += buttons.len();
            }
        }
        panic!("row {row} has no buttons");
    }

    fn row_with_button(&self, key: &str) -> usize {
        self.rows
            .iter()
            .position(|r| matches!(r, ModalRow::Buttons { buttons, .. } if buttons.iter().any(|b| b.key == key)))
            .unwrap_or_else(|| panic!("no row holds `{key}`"))
    }
}

fn on_one_line(bands: &[Band]) -> bool {
    bands.windows(2).all(|p| (p[0].y - p[1].y).abs() < 0.5)
}

fn the_password_actions_and_the_key_file_row(language: &str) {
    let b = basic(language);
    // Show / Copy / Forget: one row, side by side, from the value column.
    let actions = b.row_with_button("show");
    let ModalRow::Buttons { buttons, .. } = &b.rows[actions] else {
        unreachable!()
    };
    let keys: Vec<&str> = buttons.iter().map(|x| x.key.as_str()).collect();
    assert_eq!(
        keys,
        ["show", "copy", "forget"],
        "[{language}] no Change button"
    );
    let bands = b.buttons_of(actions);
    assert!(
        on_one_line(&bands),
        "[{language}] the password actions wrap: {bands:?}"
    );
    assert!(
        (bands[0].x - b.value_x).abs() < 0.5,
        "[{language}] {bands:?}"
    );
    assert!(
        bands.iter().all(|x| x.h >= 32.0 - 0.01),
        "[{language}] a compact button is never below the control height"
    );
    assert!(bands.last().map_or(0.0, |x| x.x + x.w) <= b.value_right + 0.5);
    // Every label is painted whole: a compact plate must not ellipsize its own word.
    for button in buttons {
        assert!(
            b.out.labels.iter().any(|l| l.text == button.label),
            "[{language}] `{}` is painted whole, not ellipsized",
            button.label
        );
    }
    // The key file: the field is the whole value column, its actions are one row
    // right under it.
    let key = b
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == "identity_file"))
        .expect("the key file field");
    let plate = b.plate(key);
    assert!(
        (plate.x - b.value_x).abs() < 0.5 && (plate.x + plate.w - b.value_right).abs() < 0.5,
        "[{language}] the key file takes the whole value column: {plate:?} vs {}..{}",
        b.value_x,
        b.value_right
    );
    let ModalRow::Buttons { buttons, .. } = &b.rows[key + 1] else {
        panic!(
            "[{language}] the key's actions follow the field: {:?}",
            b.rows[key + 1]
        );
    };
    assert_eq!(buttons[0].key, "browse");
    let bands = b.buttons_of(key + 1);
    assert!(
        (bands[0].x - b.value_x).abs() < 0.5,
        "[{language}] {bands:?}"
    );
    assert!(bands.iter().all(|x| x.x + x.w <= b.value_right + 0.5));
    assert!(
        on_one_line(&bands),
        "[{language}] Browse, Install key and Server keys fit one row: {bands:?}"
    );
}

#[test]
fn the_password_actions_and_the_key_file_row_in_english() {
    let _language = super::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    the_password_actions_and_the_key_file_row("en");
}

#[test]
fn the_password_actions_and_the_key_file_row_in_serbian() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    the_password_actions_and_the_key_file_row("sr-Latn");
}

fn the_note_field_spans_the_content(language: &str) {
    let b = section(4);
    let note = b
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == "note"))
        .expect("the note field");
    let ModalRow::Input { label, field, .. } = &b.rows[note] else {
        unreachable!()
    };
    assert!(
        label.is_empty(),
        "[{language}] the note has no label column"
    );
    let row = b.row_band(note);
    let plate = b.plate(note);
    assert!(
        (plate.x - row.x).abs() < 0.5 && (plate.x + plate.w - (row.x + row.w)).abs() < 0.5,
        "[{language}] the note field spans the content width: {plate:?} in {row:?}"
    );
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let line = chrome::modal_line_h(&cfg);
    assert!(field.rows() >= 8, "[{language}] {} lines", field.rows());
    assert!(
        plate.h >= 8.0 * line,
        "[{language}] the note field is {} px tall, less than eight lines of {line}",
        plate.h
    );
    // The help under it starts at the field's left edge, not at the value column.
    let help_text = emuterra_session::tr!("session-sheet.note-help");
    let first_word = help_text.split(' ').next().unwrap_or_default().to_string();
    let help = b
        .out
        .labels
        .iter()
        .find(|l| l.text.starts_with(&first_word) && l.y > plate.y)
        .unwrap_or_else(|| panic!("[{language}] the note's help is painted"));
    assert!(
        (help.x - plate.x).abs() < 0.5,
        "[{language}] the note's help starts at {} and the field at {}",
        help.x,
        plate.x
    );
    // The section header stands above it.
    assert!(
        b.rows[..note]
            .iter()
            .any(|r| matches!(r, ModalRow::Group(_))),
        "[{language}] the section header is a Group row above the field"
    );
}

#[test]
fn the_note_field_spans_the_content_in_english() {
    let _language = super::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    the_note_field_spans_the_content("en");
}

#[test]
fn the_note_field_spans_the_content_in_serbian() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    the_note_field_spans_the_content("sr-Latn");
}

/// The Edit session window has a Note field of several rows, so it is
/// resizable in **every** section; it opens at the size that holds its tallest
/// section and that size is also its minimum, before and after the section
/// changes (an update carries only the shown rows).
#[test]
fn the_edit_session_window_is_resizable_in_every_section_and_its_default_is_its_minimum() {
    let _language = super::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_with_the_sheet(dir.path());
    assert_eq!(
        app.modal_is_resizable(),
        Some(true),
        "the sheet is resizable"
    );
    let Some(DialogRequest::Open(view)) = app.take_dialog_requests().into_iter().next() else {
        panic!("the sheet asks for a window");
    };
    assert!(
        view.modal.is_resizable(),
        "the opening snapshot is resizable"
    );
    let mut window = DialogWindow::new(view, None, Some(env()));
    let default = window.size();
    assert_eq!(
        window.min_content_size(),
        default,
        "the minimum is the default size"
    );
    let nav = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Nav { .. }))
        .expect("the navigation list");
    for section in 0..5 {
        assert!(app.sheet_nav_click(nav, section), "section {section}");
        for request in app.take_dialog_requests() {
            if let DialogRequest::Update(view) = request {
                window.update(view);
            }
        }
        assert_eq!(
            app.modal_is_resizable(),
            Some(true),
            "section {section} is resizable"
        );
        assert_eq!(window.size(), default, "section {section} keeps the size");
        assert_eq!(
            window.min_content_size(),
            default,
            "section {section} keeps the minimum"
        );
    }
}
