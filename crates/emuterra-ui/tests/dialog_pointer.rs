//! The pointer behaviours of a dialog window: the wheel, a list's scrollbar
//! thumb drag, text selection in a field (drag, double and triple click),
//! an open select list, hover and the pointer shapes a dialog shows.
//! Everything is fictional; nothing connects.

use emuterra_session::Settings;
use emuterra_ui::dialog_link::{DialogInput, DialogRequest};
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{ListItem, Modal, ModalButton, ModalRow, SelectOption};
use emuterra_ui::splitter::PointerIcon;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};

fn env() -> DialogEnv {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    DialogEnv {
        settings,
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::SharedFaces::from(emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        )),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

fn base_app() -> emuterra_ui::TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "dialog-pointer",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings);
    app.set_dialog_windows(true);
    app
}

fn open_dialog(modal: Modal) -> (emuterra_ui::TerminalApp, DialogWindow) {
    let mut app = base_app();
    app.open_modal(modal, emuterra_ui::icons::IconId("info"));
    let view = match app.take_dialog_requests().pop().expect("an open request") {
        DialogRequest::Open(view) | DialogRequest::Update(view) => view,
        DialogRequest::Close => panic!("the panel is open"),
    };
    let dialog = DialogWindow::new(view, None, Some(env()));
    let (w, h) = dialog.size();
    app.apply_dialog_input(DialogInput::Resize {
        width: w,
        height: h,
        scale: 1.0,
    });
    let _ = app.take_dialog_requests();
    (app, dialog)
}

fn send_inputs(app: &mut emuterra_ui::TerminalApp, dialog: &mut DialogWindow) {
    for input in dialog.take_inputs() {
        app.apply_dialog_input(input);
    }
    for request in app.take_dialog_requests() {
        if let DialogRequest::Open(view) | DialogRequest::Update(view) = request {
            dialog.update(view);
        }
    }
}

fn moved(x: f32, y: f32) -> WindowEvent {
    WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(x as f64, y as f64),
    }
}

fn button(state: ElementState) -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state,
        button: MouseButton::Left,
    }
}

fn click(app: &mut emuterra_ui::TerminalApp, dialog: &mut DialogWindow, x: f32, y: f32) {
    dialog.on_event(moved(x, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(app, dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(app, dialog);
}

fn find_hit(dialog: &DialogWindow, wanted: emuterra_ui::chrome::Hit) -> (f32, f32) {
    let (w, h) = dialog.size();
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            if dialog.hit_at(x as f32, y as f32) == wanted {
                return (x as f32, y as f32);
            }
        }
    }
    panic!("no point of the {w}x{h} client hits {wanted:?}");
}

fn a_list_modal() -> Modal {
    let items: Vec<ListItem> = (0..30)
        .map(|i| ListItem::new(format!("item-{i}"), format!("detail {i}")))
        .collect();
    Modal::new(
        "A list",
        vec![
            ModalRow::List {
                key: "list".into(),
                items,
                selected: 0,
                scroll: 0,
                visible: 4,
                empty: String::new(),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("close", "Close")],
                selected: 0,
            },
        ],
    )
}

fn a_tall_modal() -> Modal {
    let mut rows: Vec<ModalRow> = (0..30)
        .map(|i| ModalRow::Text(format!("row {i}")))
        .collect();
    rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new("close", "Close")],
        selected: 0,
    });
    Modal::new("Tall", rows)
}

fn a_field_modal() -> Modal {
    Modal::new(
        "Rename",
        vec![
            ModalRow::Input {
                key: "name".into(),
                label: "Name".into(),
                field: Field::with_text("one two three"),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("save", "Save"),
                ],
                selected: 1,
            },
        ],
    )
}

fn a_select_modal() -> Modal {
    Modal::new(
        "Pick",
        vec![
            ModalRow::select(
                "pick",
                "Pick",
                vec![
                    SelectOption::new("a", "Alpha"),
                    SelectOption::new("b", "Beta"),
                ],
                "a",
            )
            .expect("a select row"),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("close", "Close")],
                selected: 0,
            },
        ],
    )
}

fn a_link_modal() -> Modal {
    Modal::new(
        "Links",
        vec![
            ModalRow::Input {
                key: "name".into(),
                label: "Name".into(),
                field: Field::with_text("text"),
            },
            ModalRow::Link {
                key: "go".into(),
                label: "Open the guide".into(),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("close", "Close")],
                selected: 0,
            },
        ],
    )
}

#[test]
fn the_wheel_scrolls_the_panels_rows_in_a_dialog_window() {
    let (mut app, mut dialog) = open_dialog(a_tall_modal());
    // A short client: enough rows that the panel has somewhere to scroll.
    dialog.on_event(WindowEvent::Resized(PhysicalSize::new(520, 360)));
    send_inputs(&mut app, &mut dialog);
    assert_eq!(app.modal_scroll(), 0);

    dialog.on_event(WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, -3.0),
        phase: TouchPhase::Moved,
    });
    send_inputs(&mut app, &mut dialog);
    assert_eq!(app.modal_scroll(), 3, "the wheel moves the panel down");
    assert_eq!(
        dialog.view().scroll,
        3.0,
        "the snapshot carries the scroll to the window"
    );
}

#[test]
fn a_focused_list_takes_the_wheel_over_the_panels_scroll() {
    let (mut app, mut dialog) = open_dialog(a_list_modal());
    assert_eq!(app.modal_scroll(), 0);
    dialog.on_event(WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, -1.0),
        phase: TouchPhase::Moved,
    });
    send_inputs(&mut app, &mut dialog);
    let selected = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::List { selected, .. } => Some(*selected),
            _ => None,
        })
        .expect("a list row");
    assert_eq!(selected, 1, "the list's own selection moved");
    assert_eq!(app.modal_scroll(), 0, "the panel itself did not scroll");
}

#[test]
fn the_list_scrollbar_thumb_drags_in_a_dialog_window() {
    let (mut app, mut dialog) = open_dialog(a_list_modal());
    let (w, h) = dialog.size();
    let mut thumb_point = None;
    'outer: for x in ((w.saturating_sub(100))..w).rev() {
        for y in (0..h).step_by(2) {
            if dialog.hit_at(x as f32, y as f32)
                == (emuterra_ui::chrome::Hit::ModalListScroll { row: 0 })
            {
                thumb_point = Some((x as f32, y as f32));
                break 'outer;
            }
        }
    }
    let (x, y) = thumb_point.expect("the list's thumb is a target");

    dialog.on_event(moved(x, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x, y + 60.0));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);

    let scroll = dialog
        .view()
        .modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::List { scroll, .. } => Some(*scroll),
            _ => None,
        })
        .expect("a list row");
    assert!(scroll > 0, "dragging the thumb scrolls the list");
}

#[test]
fn a_drag_in_a_dialog_field_selects_text_and_double_and_triple_clicks_select_a_word_and_the_value()
{
    let (mut app, mut dialog) = open_dialog(a_field_modal());
    let origin = app.modal_input_origin(0).expect("the value column");
    let (w, h) = dialog.size();
    let mut row_y = None;
    for y in (0..h).step_by(2) {
        if dialog.hit_at(origin + 1.0, y as f32) == emuterra_ui::chrome::Hit::ModalRow(0) {
            row_y = Some(y as f32);
            break;
        }
    }
    let y = row_y.expect("the field row");
    let _ = w;

    let value = "one two three";
    let x_a = origin + app.modal_text_width("one two t");
    let x_b = origin + app.modal_text_width("one two three");
    let caret_a = app.modal_caret_at(0, x_a).expect("a caret");
    let caret_b = app.modal_caret_at(0, x_b).expect("a caret");
    let expected: String = value[bounds(caret_a, caret_b).0..bounds(caret_a, caret_b).1].into();
    assert!(!expected.is_empty(), "the two points delimit text");

    dialog.on_event(moved(x_a, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x_b, y));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);
    assert_eq!(
        selected_in_first_input(&app).as_deref(),
        Some(expected.as_str()),
        "a drag selects the text between the press and the release"
    );

    let x_word = origin + app.modal_text_width("one t") + app.modal_text_width("w") * 0.5;
    click(&mut app, &mut dialog, x_word, y);
    click(&mut app, &mut dialog, x_word, y);
    assert_eq!(
        selected_in_first_input(&app).as_deref(),
        Some("two"),
        "a double click selects the word under the pointer"
    );
    click(&mut app, &mut dialog, x_word, y);
    assert_eq!(
        selected_in_first_input(&app).as_deref(),
        Some(value),
        "a triple click selects the whole value"
    );
}

fn bounds(a: usize, b: usize) -> (usize, usize) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

fn selected_in_first_input(app: &emuterra_ui::TerminalApp) -> Option<String> {
    app.modal_rows().iter().find_map(|row| match row {
        ModalRow::Input { field, .. } => field.selected_text(),
        _ => None,
    })
}

#[test]
fn a_select_opens_and_its_options_are_chosen_in_a_dialog_window() {
    let (mut app, mut dialog) = open_dialog(a_select_modal());
    let (x, y) = find_hit(&dialog, emuterra_ui::chrome::Hit::ModalSelect { row: 0 });
    click(&mut app, &mut dialog, x, y);
    let layout = app
        .panel_select_popup_layout()
        .expect("the select's list is open in the dialog's own frame");
    assert!(layout.rows.len() >= 2);

    let target = layout.rows[1].1;
    let px = target.x + target.w * 0.5;
    let py = target.y + target.h * 0.5;
    click(&mut app, &mut dialog, px, py);
    let selected = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Select { selected, .. } => Some(*selected),
            _ => None,
        })
        .expect("a select row");
    assert_eq!(selected, 1, "the clicked option is chosen");
    assert!(
        app.panel_select_popup_layout().is_none(),
        "the list closes after the choice"
    );
}

#[test]
fn hovering_a_dialog_button_repaints_it() {
    let modal = Modal::new(
        "Choose",
        vec![
            ModalRow::Text("What now?".into()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("ok", "OK"),
                ],
                selected: 1,
            },
        ],
    );
    let (_app, mut dialog) = open_dialog(modal);
    let rest = dialog.render().expect("the panel paints");
    let (x, y) = find_hit(&dialog, emuterra_ui::chrome::Hit::ModalButton(1));
    dialog.on_event(moved(x, y));
    assert_eq!(
        dialog.hovered(),
        Some(emuterra_ui::chrome::Hit::ModalButton(1)),
        "the pointer is over the button"
    );
    let hovered = dialog.render().expect("the panel paints");
    assert_ne!(
        rest.rgba, hovered.rgba,
        "a hovered button is painted differently from one at rest"
    );
}

#[test]
fn the_pointer_shape_is_the_ibeam_over_a_field_and_the_hand_over_a_link() {
    let (_app, mut dialog) = open_dialog(a_link_modal());
    let (x, y) = find_hit(&dialog, emuterra_ui::chrome::Hit::ModalRow(0));
    dialog.on_event(moved(x, y));
    assert_eq!(dialog.pointer_shape(), PointerIcon::Text);

    let (x, y) = find_hit(&dialog, emuterra_ui::chrome::Hit::ModalRow(1));
    dialog.on_event(moved(x, y));
    assert_eq!(dialog.pointer_shape(), PointerIcon::Hand);
}
