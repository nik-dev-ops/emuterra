//! *Paste key* on the server keys forms: the clipboard's public key goes
//! into the form with one click, and anything else on the clipboard is
//! refused without being shown. Every key here is fictional.

use emuterra_session::settings::Settings;
use emuterra_ui::chrome::Hit;
use emuterra_ui::clipboard::MemoryClipboard;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::remote_keys_dialog::{ADD_CLIPBOARD, ADD_OK, ADD_PASTE, PREVIEW};

const SIZE: (u32, u32) = (1200, 800);
const ED: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl laptop@example";

fn app(which: &str, clipboard: &str) -> emuterra_ui::TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::new(
        "remote-keys-paste",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
    .with_clipboard(Box::new(MemoryClipboard::holding(clipboard)));
    assert!(app.remote_keys_for_capture(which));
    app.refresh_hits(SIZE);
    app
}

/// Clicks the button `wanted` where it is drawn.
fn click(app: &mut emuterra_ui::TerminalApp, wanted: &str) {
    let ordinal = app
        .modal_rows()
        .iter()
        .filter_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => Some(buttons),
            _ => None,
        })
        .flatten()
        .position(|b| b.key == wanted)
        .expect("the button is in the panel");
    let band = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(ordinal))
        .map(|s| s.band)
        .expect("the button has a target");
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    app.refresh_hits(SIZE);
}

/// The paste field: its row and its text.
fn field(app: &emuterra_ui::TerminalApp) -> Option<(usize, String)> {
    app.modal_rows()
        .iter()
        .enumerate()
        .find_map(|(i, r)| match r {
            ModalRow::Input { key, field, .. } if key == ADD_PASTE => {
                Some((i, field.value().to_string()))
            }
            _ => None,
        })
}

fn enabled(app: &emuterra_ui::TerminalApp, wanted: &str) -> bool {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            ModalRow::Buttons { buttons, .. } => buttons.iter().find(|b| b.key == wanted),
            _ => None,
        })
        .expect("the button is in the panel")
        .enabled
}

fn status(app: &emuterra_ui::TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .filter_map(|r| match r {
            ModalRow::Status { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn paste_key_takes_the_clipboards_public_key() {
    for (which, action) in [("add", ADD_OK), ("folder-setup", PREVIEW)] {
        let mut app = app(which, &format!("{ED}\n"));
        assert_eq!(
            field(&app),
            None,
            "{which}: a key of this machine is chosen"
        );
        click(&mut app, ADD_CLIPBOARD);
        let (row, text) = field(&app).expect("the field is shown");
        assert_eq!(text, ED, "{which}");
        assert!(enabled(&app, action), "{which}: the key can be used");
        assert_eq!(app.modal_focus(), row, "{which}: the caret is there");
    }
}

#[test]
fn what_is_not_a_public_key_is_refused_and_never_shown() {
    for which in ["add", "folder-setup"] {
        for (clipboard, says) in [
            ("a-made-up-password", "does not hold a public key"),
            ("", "does not hold a public key"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA", "private key"),
        ] {
            let mut app = app(which, clipboard);
            click(&mut app, ADD_CLIPBOARD);
            assert_eq!(
                field(&app).map(|f| f.1).as_deref(),
                Some(""),
                "{which}: the field is there and empty"
            );
            assert!(status(&app).contains(says), "{which}: {}", status(&app));
        }
    }
}
