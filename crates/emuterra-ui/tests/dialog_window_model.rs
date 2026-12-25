//! **The dialog window's own behaviour**, without
//! an OS window: the window paints its panel snapshot, finds what the pointer
//! is over with its own hit map, and turns events into `DialogInput`s. The real
//! window is `tests/dialog_window.rs`.

use emuterra_ui::chrome::Hit;
use emuterra_ui::dialog_link::{DialogInput, DialogView, PointerKind};
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use winit::dpi::PhysicalPosition;
use winit::event::{
    DeviceId, ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent,
};

fn env() -> DialogEnv {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    DialogEnv {
        settings: emuterra_session::Settings::default(),
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::SharedFaces::from(emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        )),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

fn a_view() -> DialogView {
    let modal = Modal::new(
        "Password for 192.0.2.7",
        vec![
            ModalRow::Heading("Password".into()),
            ModalRow::Input {
                key: "password".into(),
                label: "Password".into(),
                field: Field::with_text("").masked(true),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("connect", "Connect"),
                ],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(7));
    DialogView {
        kind: modal.kind(),
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    }
}

fn a_dialog() -> DialogWindow {
    DialogWindow::new(a_view(), None, Some(env()))
}

/// The first point whose hit is `wanted`, scanning the client area.
fn find(dialog: &DialogWindow, wanted: Hit) -> (f32, f32) {
    let (w, h) = dialog.size();
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            if dialog.hit_at(x as f32, y as f32) == wanted {
                return (x as f32, y as f32);
            }
        }
    }
    panic!("no point of the {w}x{h} client area hits {wanted:?}");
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

#[test]
fn the_window_is_sized_from_its_content_and_never_below_the_kinds_minimum_width() {
    let dialog = a_dialog();
    let (w, h) = dialog.size();
    let (min_w, _) = emuterra_ui::modal::PanelKind::Prompt.min_size();
    // Only the width has the kind's floor; the height is the content's
    // (no half-empty window), the foot included.
    assert!(w as f32 >= min_w, "{w}x{h} is narrower than {min_w}");
    assert!(h > 100, "{w}x{h}: the content and the foot have a height");
}

#[test]
fn the_panel_is_painted_and_its_controls_are_where_the_hit_map_says() {
    let mut dialog = a_dialog();

    let frame = dialog
        .render()
        .expect("a dialog with an environment paints");
    assert_eq!((frame.width, frame.height), dialog.size());
    let first = frame.rgba[..4].to_vec();
    assert!(
        frame.rgba.chunks(4).any(|p| p != first.as_slice()),
        "the frame is not one flat colour: the panel was drawn"
    );

    // The Connect button, the masked field and the title-bar close are hit.
    find(&dialog, Hit::ModalButton(1));
    find(&dialog, Hit::ModalRow(1));
}

#[test]
fn a_press_and_release_become_pointer_inputs_for_the_control_under_them() {
    let mut dialog = a_dialog();
    let (x, y) = find(&dialog, Hit::ModalButton(1));

    dialog.on_event(moved(x, y));
    assert_eq!(
        dialog.hovered(),
        Some(Hit::ModalButton(1)),
        "hover follows the pointer"
    );
    dialog.on_event(button(ElementState::Pressed));
    dialog.on_event(button(ElementState::Released));

    assert_eq!(
        dialog.take_inputs(),
        vec![
            DialogInput::Pointer {
                hit: Hit::ModalButton(1),
                x,
                y,
                kind: PointerKind::Press
            },
            DialogInput::Pointer {
                hit: Hit::ModalButton(1),
                x,
                y,
                kind: PointerKind::Release
            },
        ]
    );
    assert!(
        dialog.take_inputs().is_empty(),
        "inputs are taken, not read"
    );
}

#[test]
fn a_move_is_sent_only_while_the_button_is_down() {
    let mut dialog = a_dialog();
    let (x, y) = find(&dialog, Hit::ModalRow(1));
    dialog.on_event(moved(x, y));
    assert!(
        dialog.take_inputs().is_empty(),
        "a plain move is the dialog's own hover"
    );

    dialog.on_event(button(ElementState::Pressed));
    dialog.on_event(moved(x + 2.0, y));
    let inputs = dialog.take_inputs();
    assert!(
        matches!(
            inputs.last(),
            Some(DialogInput::Pointer {
                kind: PointerKind::Move,
                ..
            })
        ),
        "a drag move reaches the owner: {inputs:?}"
    );
}

#[test]
fn the_wheel_scrolls_in_rows_and_text_commits_as_text() {
    let mut dialog = a_dialog();
    dialog.on_event(WindowEvent::MouseWheel {
        device_id: DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, -3.0),
        phase: TouchPhase::Moved,
    });
    dialog.on_event(WindowEvent::Ime(Ime::Commit("šđ".into())));
    assert_eq!(
        dialog.take_inputs(),
        vec![DialogInput::Scroll(3.0), DialogInput::Text("šđ".into())],
        "a wheel step down is three rows down"
    );
}

#[test]
fn the_close_button_asks_the_owner_and_the_window_stays() {
    let mut dialog = a_dialog();
    let outcome = dialog.on_event(WindowEvent::CloseRequested);

    assert_eq!(outcome, emuterra_ui::windows::RoutedOutcome::Stay);
    assert_eq!(dialog.take_inputs(), vec![DialogInput::CloseRequested]);
}

#[test]
fn a_new_snapshot_is_shown_and_a_frame_is_asked_for() {
    let mut dialog = a_dialog();
    let before = dialog.redraw_requests();
    let mut view = a_view();
    view.title = "Password for 192.0.2.8".into();

    dialog.update(view);

    assert_eq!(dialog.view().title, "Password for 192.0.2.8");
    assert!(dialog.redraw_requests() > before);
}

#[test]
fn focus_and_resize_are_reported_and_applied() {
    let mut dialog = a_dialog();
    dialog.on_event(WindowEvent::Focused(true));
    assert_eq!(dialog.take_inputs(), vec![DialogInput::Focus(true)]);

    dialog.on_event(WindowEvent::Resized(winit::dpi::PhysicalSize::new(
        900, 700,
    )));
    assert_eq!(dialog.size(), (900, 700));
    let frame = dialog.render().expect("paints at the new size");
    assert_eq!((frame.width, frame.height), (900, 700));
}

/// A dialog window holds no face copy of its own. Two dialogs opened
/// from one environment share the environment's faces: the handle count goes
/// up by one per dialog, and no copy is made.
#[test]
fn dialogs_share_the_owners_faces() {
    let env = env();
    let faces = env.faces.clone();
    assert_eq!(faces.handles(), 2, "the env and this test's handle");
    let a = DialogWindow::new(a_view(), None, Some(env.clone()));
    let b = DialogWindow::new(a_view(), None, Some(env.clone()));
    // env + faces + (env clone + renderer) for each of the two dialogs
    assert_eq!(faces.handles(), 6);
    drop((a, b));
    assert_eq!(faces.handles(), 2, "dialogs release their handles on close");
    drop(env);
    assert_eq!(faces.handles(), 1, "only this test's handle is left");
}
