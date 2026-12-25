//! A button's enabled state follows a toggle made in a **dialog window**.
//!
//! Every host, account and key here is fictional; nothing connects.

use emuterra_session::settings::Settings;
use emuterra_ui::chrome::Hit;
use emuterra_ui::dialog_link::{DialogInput, DialogRequest, PointerKind};
use emuterra_ui::modal::ModalRow;
use emuterra_ui::remote_keys_dialog::{REMOVE, ROW_PREFIX};

fn app() -> emuterra_ui::TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "stale-buttons",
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
    assert!(app.remote_keys_for_capture("list"));
    app.refresh_hits((1200, 800));
    app
}

/// Whether the button `id` is enabled in the snapshot the dialog window gets.
fn view_button_enabled(requests: &[DialogRequest], id: &str) -> Option<bool> {
    let view = match requests.last()? {
        DialogRequest::Open(v) | DialogRequest::Update(v) => v,
        DialogRequest::Close => return None,
    };
    view.modal.rows.iter().find_map(|row| match row {
        ModalRow::Buttons { buttons, .. } => {
            buttons.iter().find(|b| b.key == id).map(|b| b.enabled)
        }
        _ => None,
    })
}

fn first_key_row(app: &emuterra_ui::TerminalApp) -> usize {
    app.modal_rows()
        .iter()
        .position(|r| matches!(r, ModalRow::Choice { key, .. } if key.starts_with(ROW_PREFIX)))
        .expect("a key row")
}

fn toggle(app: &mut emuterra_ui::TerminalApp, row: usize) {
    for kind in [PointerKind::Press, PointerKind::Release] {
        app.apply_dialog_input(DialogInput::Pointer {
            hit: Hit::ModalRow(row),
            x: 40.0,
            y: 40.0,
            kind,
        });
    }
}

#[test]
fn remove_selected_follows_the_checked_keys_in_a_dialog_window() {
    let mut app = app();
    let first = app.take_dialog_requests();
    assert_eq!(view_button_enabled(&first, REMOVE), Some(false));
    let row = first_key_row(&app);

    toggle(&mut app, row);
    let after = app.take_dialog_requests();
    assert_eq!(
        view_button_enabled(&after, REMOVE),
        Some(true),
        "a checked key enables Remove selected in the snapshot"
    );

    toggle(&mut app, row);
    let again = app.take_dialog_requests();
    assert_eq!(
        view_button_enabled(&again, REMOVE),
        Some(false),
        "unchecking greys it again"
    );
}
