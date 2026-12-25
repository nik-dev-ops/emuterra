//! Table dialogs in a dialog window: column separators drag with live repaint
//! and the resize cursor, a double click fits the column, and the old in-panel
//! edge grips do not act in window mode.
//!
//! Every host, account and key here is fictional; nothing connects.

use emuterra_session::Settings;
use emuterra_ui::dialog_link::{DialogInput, DialogRequest, DialogView};
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::modal::{Modal, ModalRow, PanelKind};
use emuterra_ui::splitter::PointerIcon;
use winit::dpi::PhysicalPosition;
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};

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
        "table-drag",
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

fn app() -> emuterra_ui::TerminalApp {
    let mut app = base_app();
    assert!(app.remote_keys_for_capture("list"));
    app.refresh_hits((1200, 800));
    app
}

/// The owner and the dialog window of the fictional server keys panel, with
/// the dialog's client size told to the owner as the router does.
fn app_and_dialog() -> (emuterra_ui::TerminalApp, DialogWindow) {
    let mut app = app();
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

fn press_at(app: &mut emuterra_ui::TerminalApp, dialog: &mut DialogWindow, x: f32, y: f32) {
    dialog.on_event(moved(x, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(app, dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(app, dialog);
}

fn simple_table_view() -> DialogView {
    let sep = emuterra_ui::modal::CELL_SEPARATOR.to_string();
    let modal = Modal::new(
        "A table",
        vec![
            ModalRow::ColumnHeader(["Name", "Address", "Note"].join(&sep)),
            ModalRow::Choice {
                key: "r0".into(),
                label: ["web-01", "deploy@192.0.2.10:22", "laptop"].join(&sep),
                selected: false,
            },
            ModalRow::Choice {
                key: "r1".into(),
                label: ["db-01", "deploy@192.0.2.11:22", ""].join(&sep),
                selected: false,
            },
        ],
    );
    DialogView {
        kind: PanelKind::Manager,
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    }
}

#[test]
fn a_column_separator_drags_with_live_repaint_and_a_resize_cursor() {
    let (mut app, mut dialog) = app_and_dialog();
    let seps = dialog.table_separators();
    assert!(
        seps.len() >= 2,
        "the keys table has column separators: {seps:?}"
    );
    let header = dialog.table_header_band().expect("the header band");
    let y = header.y + header.h * 0.5;
    let (x, _, old_w) = seps[0];

    dialog.on_event(moved(x, y));
    assert_eq!(
        dialog.pointer_shape(),
        PointerIcon::ColResize,
        "the resize cursor stands over a column separator"
    );
    assert!(matches!(
        dialog.hit_at(x, y),
        emuterra_ui::chrome::Hit::ModalColumnSeparator { column: 0, .. }
    ));

    let before = dialog.render().expect("the panel paints");
    let redraws = dialog.redraw_requests();

    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x + 60.0, y));
    send_inputs(&mut app, &mut dialog);

    assert!(
        dialog.redraw_requests() > redraws,
        "the drag asks for a live repaint"
    );
    let after = dialog.render().expect("the panel paints");
    assert_ne!(
        before.rgba, after.rgba,
        "the panel shows the column at its new width"
    );
    let moved_seps = dialog.table_separators();
    assert!(
        (moved_seps[0].0 - (x + 60.0)).abs() <= 1.0,
        "the separator follows the pointer: {} against {}",
        moved_seps[0].0,
        x + 60.0
    );
    assert!(
        (moved_seps[0].2 - (old_w + 60.0)).abs() <= 1.0,
        "the column keeps the width the person gave it: {} against {}",
        moved_seps[0].2,
        old_w + 60.0
    );

    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);
    assert!(
        dialog.view().modal.column_widths[0] > 0,
        "the dragged width is in the snapshot"
    );
    assert!(
        !dialog.view().modal.table_width.is_some(),
        "dragging a column never drags the dialog's own width"
    );
}

#[test]
fn the_same_drag_works_for_any_table_dialog() {
    let mut app = base_app();
    let view = simple_table_view();
    app.open_modal(view.modal, emuterra_ui::icons::IconId("info"));
    let open = match app.take_dialog_requests().pop().expect("an open request") {
        DialogRequest::Open(view) | DialogRequest::Update(view) => view,
        DialogRequest::Close => panic!("the panel is open"),
    };
    let mut dialog = DialogWindow::new(open, None, Some(env()));
    let (w, h) = dialog.size();
    app.apply_dialog_input(DialogInput::Resize {
        width: w,
        height: h,
        scale: 1.0,
    });
    let _ = app.take_dialog_requests();
    let seps = dialog.table_separators();
    assert_eq!(seps.len(), 2, "three columns, two separators: {seps:?}");
    let header = dialog.table_header_band().expect("the header band");
    let y = header.y + header.h * 0.5;
    let (x, _, old_w) = seps[1];

    dialog.on_event(moved(x, y));
    assert_eq!(dialog.pointer_shape(), PointerIcon::ColResize);
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x + 50.0, y));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);
    let after = dialog.table_separators();
    assert!(
        (after[1].0 - (x + 50.0)).abs() <= 1.0,
        "any table dialog drags at its separators: {} against {}",
        after[1].0,
        x + 50.0
    );
    assert!((after[1].2 - (old_w + 50.0)).abs() <= 1.0);
}

#[test]
fn double_clicking_a_separator_fits_the_column_to_its_content() {
    let (mut app, mut dialog) = app_and_dialog();
    let header = dialog.table_header_band().expect("the header band");
    let y = header.y + header.h * 0.5;
    let natural = dialog.natural_column_widths();
    let (x, _, _) = dialog.table_separators()[0];

    // Drag the first column far wider than its content.
    dialog.on_event(moved(x, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x + 240.0, y));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);
    assert!(dialog.view().modal.column_widths[0] > natural[0] as u32 + 100);

    // A double click on the separator fits it to its widest cell.
    let (x2, _, _) = dialog.table_separators()[0];
    press_at(&mut app, &mut dialog, x2, y);
    press_at(&mut app, &mut dialog, x2, y);
    let expected = natural[0].ceil().max(1.0) as u32;
    assert_eq!(
        dialog.view().modal.column_widths[0],
        expected,
        "a double click fits the column to its content"
    );
}

#[test]
fn the_old_panel_edge_grip_does_not_resize_a_table_in_a_dialog_window() {
    let (mut app, mut dialog) = app_and_dialog();
    let (w, h) = dialog.size();
    let header = dialog.table_header_band().expect("the header band");
    let y = header.y + header.h * 0.5;
    let before = dialog.view().modal.column_widths.clone();

    // A press on the client's left edge and a drag right must be nothing: the
    // OS window frame owns the dialog's edges.
    dialog.on_event(moved(1.0, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(80.0, y));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);

    assert_eq!(before, dialog.view().modal.column_widths);
    assert!(
        dialog.view().modal.table_width.is_none(),
        "no in-panel width drag starts in window mode"
    );
    let _ = (w, h);
}
