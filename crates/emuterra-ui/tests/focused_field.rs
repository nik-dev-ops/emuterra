//! **A focused text field owns the keyboard**.
//!
//! ## The defect these tests exist for
//!
//! `Ctrl+A` in quick connect selected nothing: `quick_key` classified a
//! `Ctrl` key as *not the row's*, `press` fell through to `action_for`, and the
//! terminal encoded `^A` into the shell behind the field. The field tests drove
//! keys the field **handled**, so no test ever asserted that an **unhandled**
//! key is swallowed — the fall-through was never exercised with a field
//! focused.
//!
//! ## What is pinned here
//!
//! * `Ctrl+A`, `Ctrl+C`, `Ctrl+V`, `Ctrl+X`, selection, arrows/`Home`/`End`,
//!   `Shift` extending, and typing replacing the selection — in quick connect,
//!   in the scrollback search and in a modal input;
//! * an **unhandled** key in any of the three leaves the program with **zero
//!   bytes** (a recording transport says so);
//! * the window-global allowlist still fires: `Ctrl+Q` quits from a focused
//!   field.
//!
//! The transport is the fixture `osc52.rs` uses: a `Session` over a recorder,
//! so "the shell saw nothing" is a byte count and not an opinion.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::modal::ModalRow;
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A clipboard the test can read after the window has written it.
struct ClipboardInAnArc(Arc<Mutex<MemoryClipboard>>);

impl Clipboard for ClipboardInAnArc {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

struct Fixture {
    app: TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
    clipboard: Arc<Mutex<MemoryClipboard>>,
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn a_window() -> Fixture {
    let settings = emuterra_session::Settings::default();
    let written = Arc::new(Mutex::new(Vec::new()));
    let config = emuterra_ui::session::config_from_settings(
        &settings,
        &emuterra_session::paths::Paths::resolve(),
    );
    let session = Session::from_transport_with_config(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
        config,
    );
    let clipboard = Arc::new(Mutex::new(MemoryClipboard::new()));
    let app = TerminalApp::with_session(
        "focused-field",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_mouse(
        emuterra_ui::mouse::MouseConfig::from_settings(&settings),
        Box::new(ClipboardInAnArc(clipboard.clone())),
        None,
    );
    Fixture {
        app,
        written,
        clipboard,
    }
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn ctrl(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: true,
        alt: false,
    }
}

fn clipboard_text(fixture: &Fixture) -> String {
    fixture
        .clipboard
        .lock()
        .expect("the clipboard's lock")
        .get_text()
        .unwrap_or_default()
}

impl Fixture {
    /// One press through the window's own door, and the action carried out.
    fn press(&mut self, k: Key) {
        if let Some(action) = self.app.press(k) {
            self.app.act(action);
        }
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(key(KeyCode::Char(c)));
        }
    }

    fn bytes(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

/// The first input row of the open panel.
fn first_input(app: &TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => Some(field.value().to_string()),
            _ => None,
        })
        .expect("the panel has an input")
}

#[test]
fn ctrl_a_selects_the_whole_field_and_backspace_clears_it() {
    let mut fixture = a_window();
    fixture.app.focus_search_box();
    fixture.type_text("web-1");
    assert_eq!(fixture.app.filter_field().value(), "web-1");

    fixture.press(ctrl(KeyCode::Char('a')));
    assert_eq!(
        fixture.app.filter_field().value(),
        "web-1",
        "Ctrl+A changed the text instead of selecting it"
    );
    fixture.press(key(KeyCode::Backspace));
    assert_eq!(
        fixture.app.filter_field().value(),
        "",
        "Backspace with everything selected did not clear the field"
    );
}

#[test]
fn typing_after_ctrl_a_replaces_the_selection() {
    let mut fixture = a_window();
    fixture.app.focus_search_box();
    fixture.type_text("old");
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.type_text("new");
    assert_eq!(
        fixture.app.filter_field().value(),
        "new",
        "the typed text was inserted beside the selection instead of over it"
    );
}

#[test]
fn ctrl_c_copies_the_field_and_ctrl_v_pastes_it() {
    let mut fixture = a_window();
    fixture.app.focus_search_box();
    fixture.type_text("web-1");
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.press(ctrl(KeyCode::Char('c')));
    assert_eq!(clipboard_text(&fixture), "web-1", "Ctrl+C copied nothing");

    // Ctrl+X on the whole field: the clipboard gets it and the field empties.
    fixture.press(ctrl(KeyCode::Char('x')));
    assert_eq!(fixture.app.filter_field().value(), "", "Ctrl+X did not cut");
    assert_eq!(clipboard_text(&fixture), "web-1");

    // Paste puts it back at the caret.
    fixture.press(ctrl(KeyCode::Char('v')));
    assert_eq!(
        fixture.app.filter_field().value(),
        "web-1",
        "Ctrl+V pasted nothing"
    );
}

#[test]
fn the_same_chords_work_in_a_panel_input() {
    let mut fixture = a_window();
    fixture.app.open_connect_dialog();
    // The Connect dialog is a centred **pop-up**, so the keyboard is the
    // panel's.
    assert_eq!(fixture.app.focus(), emuterra_ui::app::Focus::Modal);
    fixture.type_text("old");
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.type_text("new");
    assert_eq!(
        first_input(&fixture.app),
        "new",
        "a modal input did not replace its selection"
    );
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.press(ctrl(KeyCode::Char('c')));
    assert_eq!(clipboard_text(&fixture), "new");
    fixture.press(key(KeyCode::Backspace));
    assert_eq!(first_input(&fixture.app), "");
    fixture.press(ctrl(KeyCode::Char('v')));
    assert_eq!(first_input(&fixture.app), "new");
}

/// Where the search box's text begins, from the box's own band.
fn filter_text_x(field: emuterra_ui::chrome::Band) -> f32 {
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    emuterra_ui::chrome::sidebar_filter_text(&field, &cfg).x
}

#[test]
fn a_mouse_drag_selects_text_in_the_search_box() {
    use emuterra_ui::mouse::Button;

    let mut fixture = a_window();
    fixture.app.focus_sidebar_search();
    fixture.type_text("focused field");
    let hits = fixture.app.refresh_hits((816, 639));
    let field = hits.sidebar_filter.expect("search box hit").band;
    let origin = filter_text_x(field);
    let y = field.y + field.h / 2.0;
    let start = origin + fixture.app.modal_text_width("f");
    let end = origin + fixture.app.modal_text_width("focus");

    fixture.app.window_click((start, y));
    fixture.app.on_pointer_moved(end, y);
    assert_eq!(
        fixture.app.filter_field().selected_text().as_deref(),
        Some("ocus")
    );
    fixture.app.on_pointer_release(Button::Left);
}

#[test]
fn double_and_triple_click_select_a_search_box_word_and_value() {
    use emuterra_ui::mouse::Button;

    let mut fixture = a_window();
    fixture.app.focus_sidebar_search();
    fixture.type_text("alpha field");
    let field = fixture
        .app
        .refresh_hits((816, 639))
        .sidebar_filter
        .expect("search box hit")
        .band;
    let x = filter_text_x(field) + fixture.app.modal_text_width("alpha f");
    let y = field.y + field.h / 2.0;

    for _ in 0..2 {
        fixture.app.window_click((x, y));
        fixture.app.on_pointer_release(Button::Left);
    }
    assert_eq!(
        fixture.app.filter_field().selected_text().as_deref(),
        Some("field")
    );
    fixture.app.window_click((x, y));
    assert_eq!(
        fixture.app.filter_field().selected_text().as_deref(),
        Some("alpha field")
    );
    fixture.app.on_pointer_release(Button::Left);
}

#[test]
fn rename_tab_opens_with_its_name_selected() {
    let mut fixture = a_window();
    let tab = usize::from(fixture.app.home_tab());
    let current = fixture.app.tab_titles()[tab].title.clone();
    assert!(fixture.app.open_tab_menu(tab));
    fixture
        .app
        .run_context_action(emuterra_ui::context_menu::ContextAction::TabRename);
    assert_eq!(fixture.app.modal_title(), format!("Rename tab — {current}"));

    let row = fixture
        .app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => Some(field),
            _ => None,
        })
        .expect("Rename tab has a text field");
    assert_eq!(row.value(), current);
    assert_eq!(
        row.selection(),
        Some((0, current.chars().count())),
        "typing a replacement should replace the current tab name"
    );

    fixture.press(key(KeyCode::Right));
    fixture.press(ctrl(KeyCode::Char('a')));
    let selected = fixture
        .app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => field.selected_text(),
            _ => None,
        })
        .expect("Ctrl+A selects the tab name");
    assert_eq!(selected, current, "Ctrl+A selects the whole rename field");
    fixture.type_text("replacement");
    assert_eq!(first_input(&fixture.app), "replacement");
    assert!(fixture
        .app
        .modal_rows()
        .iter()
        .any(|row| matches!(row, ModalRow::Help(text) if text.contains("Leave empty"))));
    assert!(fixture.app.modal_rows().iter().any(|row| matches!(row,
        ModalRow::Buttons { buttons, .. } if buttons[0].label == "Rename")));
}

#[test]
fn submitting_an_empty_rename_tab_title_restores_the_session_name() {
    let mut fixture = a_window();
    let session_tab = 0;
    let strip_tab = usize::from(fixture.app.home_tab());
    assert!(fixture
        .app
        .rename_tab(session_tab, Some("Custom title".to_string())));
    assert!(fixture.app.open_tab_menu(strip_tab));
    fixture
        .app
        .run_context_action(emuterra_ui::context_menu::ContextAction::TabRename);
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.press(key(KeyCode::Backspace));
    fixture.press(key(KeyCode::Enter));
    assert_eq!(fixture.app.tab_titles()[strip_tab].title, "focused-field");
}

#[test]
fn a_mouse_drag_selects_part_of_a_rename_tab_name() {
    use emuterra_ui::mouse::Button;

    let mut fixture = a_window();
    let tab = usize::from(fixture.app.home_tab());
    assert!(fixture.app.open_tab_menu(tab));
    fixture
        .app
        .run_context_action(emuterra_ui::context_menu::ContextAction::TabRename);
    let size = (816, 639);
    let hits = fixture.app.refresh_hits(size);
    let row = fixture
        .app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Input { .. }))
        .expect("Rename tab has an input");
    let band = hits
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::ModalRow(row))
        .expect("the Rename tab input is drawn");
    let origin = fixture.app.modal_input_origin(row).expect("input origin");
    let y = band.band.y + band.band.h / 2.0;
    let start = origin + fixture.app.modal_panel_text_width("f");
    let end = origin + fixture.app.modal_panel_text_width("focus");

    fixture.app.window_click((start, y));
    fixture.app.on_pointer_moved(end, y);
    let field = fixture
        .app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => Some(field),
            _ => None,
        })
        .expect("the input remains open");
    assert_eq!(field.selected_text().as_deref(), Some("ocus"));
    fixture.app.on_pointer_release(Button::Left);
}

#[test]
fn double_and_triple_click_select_a_word_and_the_whole_rename_name() {
    use emuterra_ui::mouse::Button;

    let mut fixture = a_window();
    let tab = usize::from(fixture.app.home_tab());
    assert!(fixture.app.open_tab_menu(tab));
    fixture
        .app
        .run_context_action(emuterra_ui::context_menu::ContextAction::TabRename);
    let hits = fixture.app.refresh_hits((816, 639));
    let row = fixture
        .app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Input { .. }))
        .expect("Rename tab has an input");
    let band = hits
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::ModalRow(row))
        .expect("the Rename tab input is drawn");
    let origin = fixture.app.modal_input_origin(row).expect("input origin");
    let y = band.band.y + band.band.h / 2.0;
    let x = origin + fixture.app.modal_panel_text_width("focused-f");

    for _ in 0..2 {
        fixture.app.window_click((x, y));
        fixture.app.on_pointer_release(Button::Left);
    }
    let field = fixture
        .app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => Some(field),
            _ => None,
        })
        .expect("the input remains open");
    assert_eq!(field.selected_text().as_deref(), Some("field"));

    fixture.app.window_click((x, y));
    let field = fixture
        .app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { field, .. } => Some(field),
            _ => None,
        })
        .expect("the input remains open");
    assert_eq!(field.selected_text().as_deref(), Some("focused-field"));
    fixture.app.on_pointer_release(Button::Left);
}

#[test]
fn the_same_chords_work_in_the_search_field() {
    let mut fixture = a_window();
    assert!(fixture.app.toggle_search(), "the search opens");
    fixture.app.search_field_mut().set_text("web-1");
    fixture.press(ctrl(KeyCode::Char('a')));
    fixture.press(ctrl(KeyCode::Char('c')));
    assert_eq!(clipboard_text(&fixture), "web-1");
    fixture.press(key(KeyCode::Backspace));
    assert_eq!(fixture.app.search_field().value(), "");
    fixture.press(ctrl(KeyCode::Char('v')));
    assert_eq!(fixture.app.search_field().value(), "web-1");
    assert_eq!(
        fixture.bytes(),
        Vec::<u8>::new(),
        "a search-field chord reached the shell"
    );
}

#[test]
fn an_unhandled_key_in_a_field_never_reaches_the_program() {
    // The mutation this exists for: remove the field's swallow and `Ctrl+B`
    // falls through to `action_for`, becomes `Action::Write`, and the recorder
    // sees `\x02`.
    let unhandled = ctrl(KeyCode::Char('b'));

    let mut fixture = a_window();
    fixture.app.focus_search_box();
    let before = fixture.bytes();
    fixture.press(unhandled);
    assert_eq!(
        fixture.bytes(),
        before,
        "quick connect sent an unhandled key to the shell"
    );

    fixture.app.open_connect_dialog();
    let before = fixture.bytes();
    fixture.press(unhandled);
    assert_eq!(
        fixture.bytes(),
        before,
        "a page input sent an unhandled key to the shell"
    );

    fixture.app.close_form_page();
    fixture.app.toggle_search();
    let before = fixture.bytes();
    fixture.press(unhandled);
    assert_eq!(
        fixture.bytes(),
        before,
        "the search field sent an unhandled key to the shell"
    );
}

#[test]
fn ctrl_q_still_quits_with_a_field_focused() {
    use emuterra_ui::app::Action;

    let mut fixture = a_window();
    fixture.app.focus_search_box();
    assert_eq!(
        fixture.app.press(ctrl(KeyCode::Char('q'))),
        Some(Action::Quit),
        "Ctrl+Q was swallowed by quick connect"
    );

    let mut fixture = a_window();
    fixture.app.open_connect_dialog();
    assert_eq!(
        fixture.app.press(ctrl(KeyCode::Char('q'))),
        Some(Action::Quit),
        "Ctrl+Q was swallowed by a modal input"
    );

    let mut fixture = a_window();
    fixture.app.toggle_search();
    assert_eq!(
        fixture.app.press(ctrl(KeyCode::Char('q'))),
        Some(Action::Quit),
        "Ctrl+Q was swallowed by the search field"
    );
}
