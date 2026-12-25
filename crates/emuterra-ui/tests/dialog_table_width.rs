//! A table dialog's natural width and its columns when the room is short: the
//! window opens at the table's natural width, the Type column is never scaled
//! down, and the table widens with the window. Every host, account and key is
//! fictional; nothing connects.

use emuterra_session::Settings;
use emuterra_ui::design::fixed::VALUE_GAP;
use emuterra_ui::dialog_link::{DialogInput, DialogRequest};
use emuterra_ui::dialog_window::{dialog_geometry, DialogEnv, DialogWindow, Rect};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};

fn env() -> DialogEnv {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled UI face");
    DialogEnv {
        settings: Settings::default(),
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

fn app_and_dialog() -> (emuterra_ui::TerminalApp, DialogWindow) {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "table-width",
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
    assert!(app.remote_keys_for_capture("types"));
    app.refresh_hits((1200, 800));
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

fn resize(app: &mut emuterra_ui::TerminalApp, dialog: &mut DialogWindow, width: u32, height: u32) {
    dialog.on_event(WindowEvent::Resized(PhysicalSize::new(width, height)));
    send_inputs(app, dialog);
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

/// The width of the last column, from its start after the last separator.
fn last_column_width(dialog: &DialogWindow) -> f32 {
    let band = dialog.table_header_band().expect("the header band");
    let seps = dialog.table_separators();
    let (last_sep_x, _, last_w) = *seps.last().expect("a separator");
    // The last separator ends the second-last column: its cell starts after
    // the gap that follows it.
    let _ = last_w;
    (band.x + band.w) - (last_sep_x + VALUE_GAP * 0.5)
}

#[test]
fn a_narrow_window_keeps_the_type_column_whole_and_shrinks_the_other_columns() {
    let (mut app, mut dialog) = app_and_dialog();
    let natural = dialog.natural_column_widths();
    assert_eq!(natural.len(), 4);
    resize(&mut app, &mut dialog, 640, 480);
    let seps = dialog.table_separators();
    assert_eq!(seps.len(), 3);
    assert!(
        seps[0].2 + 0.5 >= natural[0],
        "the type column is {} px against its {} px natural width",
        seps[0].2,
        natural[0]
    );
    assert!(
        seps[1].2 + 1.0 < natural[1],
        "the fingerprint column gave way: {} against {}",
        seps[1].2,
        natural[1]
    );
    assert!(
        seps[2].2 + 0.5 >= natural[2],
        "the status column stays whole: {} against {}",
        seps[2].2,
        natural[2]
    );
    let comment = last_column_width(&dialog);
    assert!(
        comment + 1.0 < natural[3],
        "the comment column gave way: {comment} against {}",
        natural[3]
    );
}

#[test]
fn a_remembered_narrow_size_never_cuts_the_type_column_unless_it_was_dragged() {
    let (mut app, mut dialog) = app_and_dialog();
    let natural = dialog.natural_column_widths();
    let (w, h) = dialog.size();
    let min = dialog.view().kind.min_size();
    let min_px = ((min.0 * 1.0).ceil() as u32, (min.1 * 1.0).ceil() as u32);
    // A remembered size narrower than the natural width, as `place` passes to
    // `dialog_geometry`, clamped to the kind's minimum.
    let remembered = Rect {
        x: 100,
        y: 100,
        w: (w * 7 / 10).max(min_px.0),
        h,
    };
    let (size, _) = dialog_geometry(
        (w, h),
        min_px,
        Rect {
            x: 0,
            y: 0,
            w: 1600,
            h: 900,
        },
        Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        },
        Some(remembered),
    );
    resize(&mut app, &mut dialog, size.0, size.1);
    let seps = dialog.table_separators();
    assert!(
        seps[0].2 + 0.5 >= natural[0],
        "a remembered narrow size still keeps the type column whole: {} against {}",
        seps[0].2,
        natural[0]
    );

    // The person may still drag the type column narrower; that is their choice.
    let header = dialog.table_header_band().expect("the header band");
    let y = header.y + header.h * 0.5;
    let x = seps[0].0;
    dialog.on_event(moved(x, y));
    dialog.on_event(button(ElementState::Pressed));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(moved(x - 30.0, y));
    send_inputs(&mut app, &mut dialog);
    dialog.on_event(button(ElementState::Released));
    send_inputs(&mut app, &mut dialog);
    let after = dialog.table_separators();
    assert!(
        after[0].2 < natural[0] - 1.0,
        "a column the person dragged stays at the width they gave it: {}",
        after[0].2
    );
    assert!(
        (after[0].2 - (seps[0].2 - 30.0)).abs() <= 1.0,
        "the separator followed the pointer"
    );
}

#[test]
fn the_table_widens_with_the_window() {
    let (mut app, mut dialog) = app_and_dialog();
    let natural = dialog.natural_column_widths();
    let cfg = dialog.config().clone();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let expected = tokens.check_side
        + tokens.check_gap
        + VALUE_GAP * (natural.len() - 1) as f32
        + natural.iter().sum::<f32>()
        + 2.0 * emuterra_ui::chrome::modal_pad(&cfg);
    resize(&mut app, &mut dialog, 700, 520);
    let narrow_last = last_column_width(&dialog);
    let narrow_seps = dialog.table_separators();

    let wide_w = (expected + 260.0).ceil() as u32;
    resize(&mut app, &mut dialog, wide_w, 520);
    let wide_last = last_column_width(&dialog);
    let wide_seps = dialog.table_separators();

    assert!(
        wide_last > narrow_last + 200.0,
        "the table widens with the window: last column {narrow_last} -> {wide_last}"
    );
    // The leading columns recover to their natural widths as the room returns.
    assert!(
        wide_seps[0].2 + 0.5 >= natural[0] && wide_seps[1].2 + 0.5 >= natural[1],
        "the leading columns kept their natural widths: {wide_seps:?} vs {narrow_seps:?}"
    );
}

/// B5 (second design pass): a table window can be narrowed to its manager
/// minimum (640 px) instead of refusing below its natural width, while the
/// type and status columns keep their natural width and the fingerprint and
/// comment give way.
#[test]
fn a_table_window_shrinks_to_the_manager_minimum_and_keeps_facts_whole() {
    let (mut app, mut dialog) = app_and_dialog();
    let natural = dialog.natural_column_widths();
    assert_eq!(natural.len(), 4);
    let (natural_w, _) = dialog.size();
    let (min_w, _) = dialog.min_content_size();
    assert!(natural_w > 800, "the natural table width is {natural_w}");
    assert_eq!(
        min_w, 640,
        "the table window's minimum width is the manager's"
    );
    resize(&mut app, &mut dialog, 640, 600);
    let seps = dialog.table_separators();
    assert_eq!(seps.len(), 3);
    assert!(
        seps[0].2 + 0.5 >= natural[0],
        "the type column is whole: {} against {}",
        seps[0].2,
        natural[0]
    );
    assert!(
        seps[2].2 + 0.5 >= natural[2],
        "the status column is whole: {} against {}",
        seps[2].2,
        natural[2]
    );
    assert!(
        seps[1].2 + 1.0 < natural[1],
        "the fingerprint gave way: {} against {}",
        seps[1].2,
        natural[1]
    );
}
