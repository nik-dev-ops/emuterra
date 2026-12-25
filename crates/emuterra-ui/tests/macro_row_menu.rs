//! The **Macros panel's row menu, confirmed Delete and step editor**.
//!
//! 1. the row's menu opens with a right click and with `Shift+F10` / the Menu
//!    key, and offers Play, Edit, Rename, Duplicate, Export and Delete;
//! 2. Delete asks — from the key, the button and the menu — and Cancel is the
//!    default: Cancel keeps the macro, the confirming button removes it;
//! 3. the step editor changes the **store** on *Save* and nothing on *Cancel*;
//! 4. Duplicate and Export write through the store's own text.
//!
//! The macros live in a temporary directory and the panes are local shells.

use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{key_from, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit, MacroAction, SideTab};
use emuterra_ui::context_menu::{ContextAction, Rows};
use emuterra_ui::macro_steps as steps;
use emuterra_ui::modal::ModalRow;

const SIZE: (u32, u32) = (1200, 800);

fn an_app(dir: &std::path::Path) -> TerminalApp {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    let app = TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    );
    app.with_macro_dir(dir)
}

fn demo() -> Macro {
    Macro::with_steps(
        "demo",
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Sleep(500),
            Step::WaitFor {
                text: "ready".into(),
                timeout_ms: None,
            },
            Step::Keys(b"exit\r".to_vec()),
        ],
    )
}

/// A store with the `demo` macro, and an app showing the Macros tab.
fn fixture() -> (tempfile::TempDir, MacroStore, TerminalApp) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    store.save(&demo()).expect("the macro is written");
    let mut app = an_app(dir.path());
    let map = app.refresh_hits(SIZE);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Macros))
        .expect("the Macros tab is on screen")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    assert_eq!(app.side_tab(), SideTab::Macros);
    app.refresh_hits(SIZE);
    (dir, store, app)
}

fn named(n: winit::keyboard::NamedKey) -> Key {
    key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Walks the keyboard into the Macros panel's first row, the way a person does.
fn keyboard_into_the_panel(app: &mut TerminalApp) {
    let _ = app.paint_frame(SIZE);
    // The side tab was clicked, which puts the ring on the strip;
    // this helper walks the whole Ctrl+F6 circle, so it starts from the terminal.
    app.focus_terminal();
    for _ in 0..3 {
        press(
            app,
            key_from(
                winit::keyboard::Key::Named(winit::keyboard::NamedKey::F6),
                winit::keyboard::ModifiersState::CONTROL,
            ),
        );
    }
    press(app, named(winit::keyboard::NamedKey::ArrowDown));
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Panel);
}

fn shift_f10() -> Key {
    Key {
        code: KeyCode::F(10),
        ctrl: false,
        shift: true,
        alt: false,
    }
}

fn row_centre(app: &mut TerminalApp) -> (f32, f32) {
    let map = app.refresh_hits(SIZE);
    let band = map.macro_rows[0].band;
    (band.x + band.w / 2.0, band.y + band.h / 2.0)
}

fn menu_actions(app: &TerminalApp) -> Vec<ContextAction> {
    app.context_menu()
        .expect("a menu is open")
        .iter()
        .map(|item| item.action)
        .collect()
}

fn macro_menu() -> Vec<ContextAction> {
    Rows::Macro.items().iter().map(|i| i.action).collect()
}

/// Presses the modal's button with that key.
fn button(app: &mut TerminalApp, key: &str) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, k)| k == key)
        .unwrap_or_else(|| panic!("no button {key}: {:?}", app.modal_buttons()))
        .0;
    app.modal_button_press(ordinal);
}

fn type_into(app: &mut TerminalApp, row: usize, text: &str) {
    app.focus_modal_row(row);
    press(app, named(winit::keyboard::NamedKey::End));
    for _ in 0..60 {
        press(app, named(winit::keyboard::NamedKey::Backspace));
    }
    for c in text.chars() {
        press(
            app,
            Key {
                code: KeyCode::Char(c),
                ctrl: false,
                shift: false,
                alt: false,
            },
        );
    }
}

const LIST_ROW: usize = 1;

fn input_row(app: &TerminalApp, key: &str) -> usize {
    app.modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key: k, .. } if k == key))
        .unwrap_or_else(|| panic!("no `{key}` field: {:?}", app.modal_rows()))
}

fn text_row(app: &TerminalApp) -> usize {
    input_row(app, steps::TEXT_KEY)
}

fn ms_row(app: &TerminalApp) -> usize {
    input_row(app, steps::MS_KEY)
}

/// Opens the *Add step…* menu and chooses one of its seven kinds.
fn choose_add(app: &mut TerminalApp, kind: &str) {
    let row = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Select { key, .. } if key == steps::ADD_STEP))
        .expect("the Add step menu");
    app.focus_modal_row(row);
    press(
        app,
        Key {
            code: KeyCode::Char(' '),
            ctrl: false,
            shift: false,
            alt: false,
        },
    );
    assert!(
        app.panel_select_popup_layout().is_some(),
        "the Add step menu opens the shared list"
    );
    let index = steps::ADD_STEP_KINDS
        .iter()
        .position(|k| *k == kind)
        .unwrap_or_else(|| panic!("`{kind}` is not in the Add step menu"));
    for _ in 0..=index {
        press(app, named(winit::keyboard::NamedKey::ArrowDown));
    }
    press(app, named(winit::keyboard::NamedKey::Enter));
}

#[test]
fn the_macro_row_menu_lists_the_six_actions() {
    assert_eq!(
        macro_menu(),
        [
            ContextAction::MacroPlay,
            ContextAction::MacroEdit,
            ContextAction::MacroRename,
            ContextAction::MacroDuplicate,
            ContextAction::MacroExport,
            ContextAction::MacroDelete,
        ]
    );
}

#[test]
fn a_right_click_on_a_macro_row_opens_the_row_menu() {
    let (_dir, _store, mut app) = fixture();
    let at = row_centre(&mut app);
    assert!(app.on_button(emuterra_ui::mouse::Button::Right, at));
    assert_eq!(menu_actions(&app), macro_menu());
    assert_eq!(app.macro_selected(), Some(0), "the row is selected");
}

#[test]
fn shift_f10_and_the_menu_key_on_the_focused_row_open_the_row_menu() {
    let (_dir, _store, mut app) = fixture();
    keyboard_into_the_panel(&mut app);
    press(&mut app, shift_f10());
    assert_eq!(menu_actions(&app), macro_menu(), "Shift+F10");
    assert!(app.menu_key(named(winit::keyboard::NamedKey::Escape)));
    assert!(app.context_menu().is_none());
    press(
        &mut app,
        Key {
            code: KeyCode::Menu,
            ctrl: false,
            shift: false,
            alt: false,
        },
    );
    assert_eq!(menu_actions(&app), macro_menu(), "the Menu key");
}

#[test]
fn delete_offers_undo_from_the_key_the_button_and_the_menu() {
    // The key.
    let (_dir, store, mut app) = fixture();
    keyboard_into_the_panel(&mut app);
    press(&mut app, named(winit::keyboard::NamedKey::Delete));
    assert!(!app.modal_is_open());
    assert!(store.load("demo").is_err(), "Delete removes the macro");
    press(
        &mut app,
        key_from(
            winit::keyboard::Key::Character("z".into()),
            winit::keyboard::ModifiersState::CONTROL,
        ),
    );
    assert!(store.load("demo").is_ok(), "Ctrl+Z restores the macro");
    assert_eq!(app.macro_names(), ["demo"]);

    // The button.
    let (_dir, store, mut app) = fixture();
    let map = app.refresh_hits(SIZE);
    let at = map.macro_rows[0].band;
    app.click_at(at.x + 2.0, at.y + 2.0);
    app.macro_action(MacroAction::Delete);
    assert!(store.load("demo").is_err(), "the button removes the macro");
    assert!(app.undo_last_delete());
    assert!(store.load("demo").is_ok(), "the button path is reversible");

    // The menu.
    let (_dir, store, mut app) = fixture();
    let at = row_centre(&mut app);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroDelete);
    assert!(store.load("demo").is_err(), "the menu removes the macro");
    assert!(app.undo_last_delete());
    assert!(store.load("demo").is_ok(), "the menu path is reversible");
}

#[test]
fn the_step_editor_edits_deletes_reorders_adds_and_saves() {
    let (_dir, store, mut app) = fixture();
    let at = row_centre(&mut app);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroEdit);
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!("macro-steps.title")
    );
    let ModalRow::List { items, .. } = &app.modal_rows()[LIST_ROW] else {
        panic!("row {LIST_ROW} is the list");
    };
    assert_eq!(items.len(), 4, "the list shows every step");

    // Edit the text of the first step.
    let row = text_row(&app);
    type_into(&mut app, row, "pwd\\r");
    // Select the second step (the arrows are the list's): its delay loads.
    app.focus_modal_row(LIST_ROW);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    let row = ms_row(&app);
    let ModalRow::Input { field, .. } = &app.modal_rows()[row] else {
        panic!("row {row} is the delay");
    };
    assert_eq!(field.value(), "500", "the delay follows the selection");
    type_into(&mut app, row, "250");
    // Move it down, delete it, move the last step up.
    button(&mut app, steps::DOWN);
    button(&mut app, steps::DELETE);
    button(&mut app, steps::UP);
    // Add a wait step and a text step.
    choose_add(&mut app, steps::ADD_WAIT);
    let row = ms_row(&app);
    type_into(&mut app, row, "2000");
    choose_add(&mut app, steps::ADD_TEXT);
    let row = text_row(&app);
    type_into(&mut app, row, "echo hi\\r");
    // The wait-for text and timeout.
    app.focus_modal_row(LIST_ROW);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    let row = text_row(&app);
    type_into(&mut app, row, "done");
    let row = ms_row(&app);
    type_into(&mut app, row, "3000");

    // Nothing is written until Save.
    assert_eq!(
        store.load("demo").unwrap(),
        demo(),
        "the store changed early"
    );
    button(&mut app, steps::SAVE);
    assert!(!app.modal_is_open(), "Save closes the editor");
    assert_eq!(
        store.load("demo").unwrap().steps,
        vec![
            Step::Keys(b"pwd\r".to_vec()),
            Step::Keys(b"exit\r".to_vec()),
            Step::Sleep(2000),
            Step::Keys(b"echo hi\r".to_vec()),
            Step::WaitFor {
                text: "done".into(),
                timeout_ms: Some(3000)
            },
        ]
    );
}

#[test]
fn cancel_discards_the_step_editor_and_a_bad_value_is_refused() {
    let (_dir, store, mut app) = fixture();
    assert!(app.open_macro_steps(0));
    button(&mut app, steps::DELETE);
    // The selected step is now the wait, which has no content field; select the
    // wait-for step to type a refused escape into its text field.
    app.focus_modal_row(LIST_ROW);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    let row = text_row(&app);
    type_into(&mut app, row, "\\q");
    button(&mut app, steps::DOWN);
    assert!(
        app.panel_is_open(),
        "a refused escape must not close the editor"
    );
    button(&mut app, steps::CANCEL);
    assert!(!app.panel_is_open());
    assert_eq!(
        store.load("demo").unwrap(),
        demo(),
        "Cancel changed the store"
    );
}

#[test]
fn rename_duplicate_and_export_use_the_store() {
    let (dir, store, mut app) = fixture();
    let at = row_centre(&mut app);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroDuplicate);
    assert_eq!(
        store.list().unwrap(),
        vec!["demo".to_string(), "demo-copy".to_string()]
    );
    assert_eq!(store.load("demo-copy").unwrap().steps, demo().steps);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroDuplicate);
    assert!(
        store.load("demo-copy-2").is_ok(),
        "a taken name is not reused"
    );

    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroExport);
    button(&mut app, "export-macro");
    let exported = dir.path().join("exported").join("demo.toml");
    assert_eq!(
        std::fs::read_to_string(&exported).expect("the export is written"),
        emuterra_session::macros::macro_text(&demo())
    );

    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroRename);
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!("macro-dialog.edit-title")
    );
}

/// The **step editor** is a centred **pop-up**, not a tab.
///
/// The editor is a form — the steps, two fields and a row of buttons — and it
/// asks **no** question, so it wears the pop-up's own look: the one label
/// column, the one field width and the foot on its rule.
#[test]
fn the_step_editor_is_a_popup_and_not_a_tab() {
    let (_dir, _store, mut app) = fixture();
    assert!(app.open_macro_steps(0));
    assert!(
        app.modal_is_open(),
        "the step editor is a pop-up and it is showing"
    );
    assert!(
        !app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
    assert!(
        app.panel_is_open(),
        "the panel's content is still open — the container changed, not the content"
    );
}

/// Clicks the list item `index` of the step editor and the centre of its hit target.
///
/// The editor is a **pop-up**, so its targets are the panel's own —
/// [`Hit::ModalListItem`] in the **modal buttons**.
fn click_step(app: &mut TerminalApp, index: usize) {
    let map = app.refresh_hits(SIZE);
    let item = map
        .modal_buttons
        .iter()
        .find(|s| {
            s.hit
                == Hit::ModalListItem {
                    row: LIST_ROW,
                    index,
                }
        })
        .unwrap_or_else(|| panic!("step {index} has no hit target"));
    let (x, y) = (
        item.band.x + item.band.w / 2.0,
        item.band.y + item.band.h / 2.0,
    );
    app.click_at(x, y);
}

fn field_of(app: &TerminalApp, row: usize) -> String {
    let ModalRow::Input { field, .. } = &app.modal_rows()[row] else {
        panic!("row {row} is an input");
    };
    field.value().to_string()
}

fn label_of(app: &TerminalApp, index: usize) -> String {
    let ModalRow::List { items, .. } = &app.modal_rows()[LIST_ROW] else {
        panic!("row {LIST_ROW} is the list");
    };
    items[index].label.clone()
}

#[test]
fn a_click_on_a_step_loads_its_fields_and_labels_are_current() {
    let (_dir, _store, mut app) = fixture();
    let at = row_centre(&mut app);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroEdit);
    // Edit the first step's text, then click the second step: no key between.
    let row = text_row(&app);
    type_into(&mut app, row, "pwd\\r");
    click_step(&mut app, 1);
    let row = ms_row(&app);
    assert_eq!(field_of(&app, row), "500", "the delay follows the click");
    assert!(
        label_of(&app, 0).contains("pwd"),
        "the edited step's label is current: {}",
        label_of(&app, 0)
    );
    click_step(&mut app, 0);
    let row = text_row(&app);
    assert_eq!(field_of(&app, row), "pwd\\r", "and back to the first");
    // An added step is listed and selected at once.
    choose_add(&mut app, steps::ADD_WAIT);
    let ModalRow::List {
        items, selected, ..
    } = &app.modal_rows()[LIST_ROW]
    else {
        panic!("the list");
    };
    assert_eq!((items.len(), *selected), (5, 1));
    assert!(items[1].label.contains("1000"), "{}", items[1].label);
}

#[test]
fn the_step_editors_kind_column_clears_the_lists_right_edge() {
    let (_dir, _store, mut app) = fixture();
    let at = row_centre(&mut app);
    app.on_button(emuterra_ui::mouse::Button::Right, at);
    app.run_context_action(ContextAction::MacroEdit);
    let chrome = app.paint_frame(SIZE);
    let map = app.refresh_hits(SIZE);
    let band = map
        .modal_buttons
        .iter()
        .find(|s| {
            s.hit
                == Hit::ModalListItem {
                    row: LIST_ROW,
                    index: 1,
                }
        })
        .expect("step 1 is a target")
        .band;
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Wait")
        .expect("the kind of the second step is drawn");
    let right = label.x + m.width("Wait");
    assert!(
        right <= band.x + band.w - 4.0,
        "the kind column touches the list's edge: text ends at {right}, list at {}",
        band.x + band.w
    );
}

#[test]
fn the_macro_row_menu_greys_play_while_a_recording_runs() {
    let (_dir, _store, mut app) = fixture();
    let play = Rows::Macro
        .items()
        .iter()
        .position(|i| i.action == ContextAction::MacroPlay)
        .expect("Play is in the menu");
    let at = row_centre(&mut app);
    assert!(app.on_button(emuterra_ui::mouse::Button::Right, at));
    assert!(
        !app.context_disabled_rows().contains(&play),
        "Play is greyed with nothing running"
    );
    assert!(app.menu_key(named(winit::keyboard::NamedKey::Escape)));
    assert!(app.start_recording("fresh"));
    let at = row_centre(&mut app);
    assert!(app.on_button(emuterra_ui::mouse::Button::Right, at));
    assert!(
        app.context_disabled_rows().contains(&play),
        "Play is enabled while recording"
    );
}

/// The step editor is an Editor in two sections — the steps (list and the actions on
/// the selected step) and the selected step's content — and the *add* buttons follow.
#[test]
fn the_step_editor_has_a_steps_section_and_a_selected_step_section() {
    use emuterra_session::macros::Step;
    use emuterra_ui::macro_steps::StepEditor;
    use emuterra_ui::modal::PanelKind;
    let modal = StepEditor::new("web-1", vec![Step::Sleep(500)]).modal();
    assert_eq!(modal.kind(), PanelKind::Editor);
    let groups: Vec<&str> = modal
        .rows
        .iter()
        .filter_map(|r| match r {
            ModalRow::Group(title) => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(groups, ["Steps", "Selected step"]);
    let keys_of = |at: usize| match &modal.rows[at] {
        ModalRow::Buttons { buttons, .. } => buttons.iter().map(|b| b.key.clone()).collect(),
        other => panic!("row {at} is {other:?}"),
    };
    // Directly under the list: the Add step menu of the seven kinds with a
    // neutral Choose… entry first, then one action row with Move
    // up/down, Record key, and Delete step set 24 px apart.
    let ModalRow::Select {
        key,
        options,
        selected,
        ..
    } = &modal.rows[LIST_ROW + 1]
    else {
        panic!(
            "the Add step menu is a select: {:?}",
            modal.rows[LIST_ROW + 1]
        );
    };
    assert_eq!(key, steps::ADD_STEP);
    assert_eq!(*selected, 0, "the menu starts on the neutral entry");
    assert_eq!(options[0].value, steps::ADD_STEP_CHOOSE);
    assert_eq!(
        options[1..]
            .iter()
            .map(|o| o.value.as_str())
            .collect::<Vec<_>>(),
        steps::ADD_STEP_KINDS,
        "the Add step menu holds the seven kinds after Choose…"
    );
    let under_list: Vec<String> = keys_of(LIST_ROW + 2);
    assert_eq!(
        under_list,
        [steps::UP, steps::DOWN, steps::RECORD_KEY, steps::DELETE]
    );
    let ModalRow::Buttons { buttons, .. } = &modal.rows[LIST_ROW + 2] else {
        unreachable!()
    };
    assert!(
        buttons
            .last()
            .is_some_and(|b| b.separated && b.role == emuterra_ui::modal::ButtonRole::Danger),
        "Delete step is set off by a 24 px gap and wears the danger role"
    );
    // The list is at least eight rows tall even for a short macro.
    let ModalRow::List { visible, .. } = &modal.rows[LIST_ROW] else {
        unreachable!()
    };
    assert!(
        *visible >= 8,
        "the list shows at least 8 rows, not {visible}"
    );

    // A wait step shows only its delay; a text step only its content.
    let input_keys = |step: Step| -> Vec<String> {
        let panel = StepEditor::new("web-1", vec![step]).modal();
        panel
            .rows
            .iter()
            .filter_map(|row| match row {
                ModalRow::Input { key, .. } => Some(key.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(input_keys(Step::Sleep(500)), [steps::MS_KEY]);
    assert_eq!(input_keys(Step::Keys(b"ls\\r".to_vec())), [steps::TEXT_KEY]);
    assert_eq!(
        input_keys(Step::WaitFor {
            text: "ready".into(),
            timeout_ms: None,
        }),
        [steps::TEXT_KEY, steps::MS_KEY]
    );
}

/// The list's kind column says words, never the file format's
/// identifiers.
#[test]
fn the_step_kind_column_says_words_not_step_identifiers() {
    use emuterra_session::macros::Step;
    let modal = steps::StepEditor::new(
        "web-1",
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Sleep(500),
            Step::WaitFor {
                text: "ready".into(),
                timeout_ms: None,
            },
            Step::Call("other".into()),
            Step::Folder {
                name: "group".into(),
                steps: Vec::new(),
            },
        ],
    )
    .modal();
    let ModalRow::List { items, .. } = &modal.rows[LIST_ROW] else {
        panic!("the step list");
    };
    let kinds: Vec<&str> = items.iter().map(|item| item.detail.as_str()).collect();
    assert_eq!(kinds, ["Text", "Wait", "Wait for", "Call macro", "Folder"]);
    for raw in ["keys", "sleep", "wait_for", "call", "folder"] {
        assert!(
            !kinds.contains(&raw),
            "the kind column shows the raw identifier `{raw}`: {kinds:?}"
        );
    }
}
