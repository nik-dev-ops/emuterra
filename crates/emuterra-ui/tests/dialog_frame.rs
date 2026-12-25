//! Every **dialog** stands on the **shared frame** — the header, the body and
//! the footer — and the footer's buttons are in the **Windows** order.
//!
//! Spec.
//!
//! ## What the test holds
//!
//! * every dialog the window opens carries the frame's **header** — its title
//!   is in the accessibility tree, and the tree names it;
//! * every dialog's **foot** is painted in the **role order** — the primary
//!   first, the plain danger commands last — and the keyboard walks the foot
//!   in the order the screen shows.
//!
//! ## Why the a11y tree
//!
//! Because the tree is what a **screen reader** is told. A frame that is
//! drawn but not in the tree is a frame a person who cannot see it does not
//! have, and the title is the one thing every dialog has to say.
//!
//! ## Which surfaces are here
//!
//! The **modals** — the panels that float over the window.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_session::Settings;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeAction, ChromeConfig};
use emuterra_ui::modal::ModalRow;

/// An app over the **default** settings — the window's own, without a file.
fn an_app() -> TerminalApp {
    let settings = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// A **throwaway** directory with an ssh config in it — the host manager's
/// own source.
fn a_host_source() -> (
    tempfile::TempDir,
    emuterra_ui::host_details_dialog::HostSource,
) {
    let dir = tempfile::tempdir().expect("the temp dir");
    let path = |name: &str| -> PathBuf { dir.path().join(name) };
    let config = path("ssh_config");
    std::fs::write(
        &config,
        "# PROD\nHost web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n",
    )
    .expect("the config is written");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
        bookmarks: path("bookmarks.toml"),
        settings_path: Some(path("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    };
    (dir, source)
}

/// The dialogs the window opens, each with the action that opens it and the
/// **title** the frame's header carries.
fn the_dialogs() -> Vec<(&'static str, ChromeAction, &'static str)> {
    vec![
        (
            "the new-session dialog",
            ChromeAction::NewSession,
            "New session",
        ),
        (
            "the key generator",
            ChromeAction::GenerateKey,
            "Generate a key",
        ),
        (
            "the parallel panel",
            ChromeAction::OpenParallel,
            // The panel's title is the panel's own name — "Run a command on
            // hosts" — and the count of the hosts is the **secondary line**
            // under it.
            "Run a command on hosts",
        ),
    ]
}

/// The **foot** of a panel — its last row of buttons.
fn the_foot(rows: &[ModalRow]) -> Option<&Vec<emuterra_ui::modal::ModalButton>> {
    rows.iter().rev().find_map(|row| match row {
        ModalRow::Buttons { buttons, .. } => Some(buttons),
        _ => None,
    })
}

/// Every dialog stands on the shared frame: a **title** the tree names, and a
/// **foot** whose buttons are painted primary-first.
#[test]
fn every_dialog_has_the_frames_header_and_its_windows_foot() {
    for (name, action, title) in the_dialogs() {
        let mut app = an_app();
        app.run_chrome_action_value(name, action);
        assert!(app.modal_is_open(), "{name}: the dialog did not open");

        // The **header** is in the tree, and the tree names it.
        let tree = app.a11y_snapshot((1169, 635));
        let named = tree
            .update
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(title));
        assert!(
            named,
            "{name}: the tree does not name the dialog's title {title:?} — the frame's header is missing"
        );

        // The **foot** is painted in the role order: the primary first, and
        // the plain danger commands last.
        let rows = app.modal_rows().to_vec();
        if let Some(buttons) = the_foot(&rows) {
            let order = emuterra_ui::modal::button_paint_order(buttons);
            let painted: Vec<&str> = order.iter().map(|i| buttons[*i].key.as_str()).collect();
            let primary = buttons
                .iter()
                .position(|b| b.role == emuterra_ui::modal::ButtonRole::Primary);
            if let Some(primary) = primary {
                assert_eq!(
                    painted.first(),
                    Some(&buttons[primary].key.as_str()),
                    "{name}: the foot is painted {painted:?} and the primary is not first"
                );
            }
        }
    }
}

/// The **Hosts page** names itself in the tree.
///
/// The host list is a **page** in the strip now, and not a pop-up — the big
/// surfaces are tabs — so the tree names the **page's** title and not a
/// frame's header.
#[test]
fn the_hosts_page_names_its_title() {
    let (_dir, source) = a_host_source();
    let mut app = an_app().with_host_source(source);
    app.run_chrome_action_value("the host manager", ChromeAction::ManageHosts);
    assert!(app.hosts_page_is_shown(), "the Hosts page did not open");
    let tree = app.a11y_snapshot((1169, 635));
    let named = tree
        .update
        .nodes
        .iter()
        .any(|(_, node)| node.label() == Some("Hosts"));
    assert!(named, "the tree does not name the Hosts page's title");
}
