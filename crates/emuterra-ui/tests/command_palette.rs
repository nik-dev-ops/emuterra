//! The **command palette** (`Ctrl+Shift+Y`, `ui.command_palette_key`).
//!
//! The chord opens it, the list is every built menu/toolbar action (the tables,
//! de-duplicated), typing filters, `Enter` runs the entry and `Esc` closes.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action as WindowAction, Bindings};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::command_palette;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::mouse::MouseConfig;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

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

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A window over a recording transport, with the given settings.
fn a_window(settings: &Settings) -> (emuterra_ui::TerminalApp, Arc<Mutex<Vec<u8>>>) {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = emuterra_ui::TerminalApp::with_session(
        "command-palette",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_mouse(
        MouseConfig::from_settings(settings),
        Box::new(emuterra_ui::clipboard::MemoryClipboard::new()),
        None,
    )
    .with_settings(settings);
    (app, written)
}

fn chord() -> Key {
    Key {
        code: KeyCode::Char('y'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

fn plain(code: KeyCode) -> Key {
    Key {
        code,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

fn labels(app: &emuterra_ui::TerminalApp) -> Vec<String> {
    app.modal_rows()
        .iter()
        .filter_map(|row| match row {
            ModalRow::List { key, items, .. } if key == command_palette::LIST_KEY => {
                Some(items.iter().map(|i| i.label.clone()).collect())
            }
            _ => None,
        })
        .next()
        .expect("the palette draws its list")
}

fn items(app: &emuterra_ui::TerminalApp) -> Vec<emuterra_ui::modal::ListItem> {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::List { key, items, .. } if key == command_palette::LIST_KEY => {
                Some(items.clone())
            }
            _ => None,
        })
        .expect("the palette draws its list")
}

fn open() -> emuterra_ui::TerminalApp {
    let settings = Settings::default();
    let (mut app, _) = a_window(&settings);
    let action = app.press(chord()).expect("the chord means something");
    assert_eq!(action, WindowAction::CommandPalette);
    app.apply(action);
    assert!(app.command_palette_is_open());
    app
}

#[test]
fn the_chord_opens_it() {
    let bindings = Bindings::from_settings(&Settings::default()).expect("bindings");
    assert!(bindings.command_palette.matches(&chord()));
    let _ = open();
}

#[test]
fn the_list_has_every_built_action() {
    let app = open();
    let settings = Settings::default();
    let bindings = Bindings::from_settings(&settings).expect("bindings");
    let expected = command_palette::action_entries(&bindings);
    assert!(expected.len() > 20, "{} entries", expected.len());
    assert!(labels(&app).len() >= expected.len());
    // De-duplicated by action, and nothing unbuilt.
    for (i, e) in expected.iter().enumerate() {
        assert!(!matches!(
            e.target,
            command_palette::Target::Action(emuterra_ui::chrome::ChromeAction::NotBuilt(_))
        ));
        assert!(expected[..i].iter().all(|o| o.target != e.target));
    }
    // Every built menu row is there.
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        for row in menu.entries {
            let built = !matches!(
                row.action,
                emuterra_ui::chrome::ChromeAction::NotBuilt(_)
                    | emuterra_ui::chrome::ChromeAction::OpenMenu
                    | emuterra_ui::chrome::ChromeAction::ShowCommandPalette
            );
            if built {
                assert!(
                    expected
                        .iter()
                        .any(|e| { e.target == command_palette::Target::Action(row.action) }),
                    "{} is missing",
                    row.label_key
                );
            }
        }
    }
}

#[test]
fn typing_filters() {
    let mut app = open();
    let all = labels(&app).len();
    for c in "keybind".chars() {
        assert!(app.modal_press(plain(KeyCode::Char(c))));
    }
    let shown = labels(&app);
    assert!(!shown.is_empty() && shown.len() < all, "{shown:?}");
    assert!(shown.iter().any(|l| l.to_lowercase().contains("keybind")));
}

#[test]
fn enter_runs_the_action() {
    let mut app = open();
    for c in "preferences".chars() {
        app.modal_press(plain(KeyCode::Char(c)));
    }
    assert_eq!(labels(&app).len(), 1, "{:?}", labels(&app));
    assert!(!app.settings_page_is_shown());
    assert!(app.modal_press(plain(KeyCode::Enter)));
    assert!(!app.command_palette_is_open());
    assert!(app.settings_page_is_shown(), "Enter ran Settings");
}

#[test]
fn escape_closes_it() {
    let mut app = open();
    assert!(app.modal_press(plain(KeyCode::Escape)));
    assert!(!app.command_palette_is_open());
    assert!(!app.modal_is_open());
}

#[test]
fn a_filter_that_matches_nothing_shows_the_empty_state() {
    let mut app = open();
    for c in "zzzqqq".chars() {
        app.modal_press(plain(KeyCode::Char(c)));
    }
    assert!(labels(&app).is_empty());
    let expected =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::CommandPalette)
            .sentence;
    let shown = app.modal_rows().iter().find_map(|row| match row {
        ModalRow::List { key, empty, .. } if key == command_palette::LIST_KEY => {
            Some(empty.clone())
        }
        _ => None,
    });
    assert_eq!(shown, Some(expected));
}

#[test]
fn settings_results_show_the_section_and_current_value_and_enter_focuses_the_row() {
    let mut app = open();
    for c in "terminal.font_size".chars() {
        app.modal_press(plain(KeyCode::Char(c)));
    }
    let results = items(&app);
    assert_eq!(results.len(), 1, "{results:?}");
    assert!(results[0].detail.contains("Setting"), "{:?}", results[0]);
    assert!(results[0].detail.contains("Terminal"), "{:?}", results[0]);
    assert!(results[0].detail.contains("9.75"), "{:?}", results[0]);
    assert!(app.modal_press(plain(KeyCode::Enter)));
    assert!(app.settings_page_is_shown());
    assert_eq!(app.settings_page().selected_row, Some("terminal.font_size"));
    assert_eq!(
        app.settings_page().focus,
        emuterra_ui::settings_page::PageFocus::Rows
    );
}

#[test]
fn host_and_tab_results_are_typed() {
    let settings = Settings::default();
    let (app, _) = a_window(&settings);
    let mut app = app.with_host_facts(vec![emuterra_session::filter::HostFacts {
        alias: "demo-web-1".into(),
        user: "operator".into(),
        group: "DEMO".into(),
        port: "22".into(),
        hostname: "192.0.2.20".into(),
        tags: vec!["demo".into()],
    }]);
    assert!(app.open_local_tab());
    let action = app.press(chord()).expect("palette chord");
    app.apply(action);
    assert!(app.command_palette_is_open());
    let results = items(&app);
    assert!(results
        .iter()
        .any(|row| row.label == "demo-web-1" && row.detail.contains("Host")));
    assert!(results
        .iter()
        .any(|row| row.detail.contains("Open tab") && row.label.contains("Local")));
}

#[test]
fn an_action_is_found_by_each_of_its_names() {
    let mut app = open();
    for c in "multiexec".chars() {
        assert!(app.modal_press(plain(KeyCode::Char(c))));
    }
    assert_eq!(labels(&app)[0], "Multi-execution mode");
}

#[test]
fn the_palette_lists_find_reopen_and_broadcast() {
    use emuterra_ui::chrome::ChromeAction;
    let bindings = Bindings::from_settings(&Settings::default()).expect("bindings");
    let entries = command_palette::action_entries(&bindings);
    for action in [
        ChromeAction::FindInScrollback,
        ChromeAction::ReopenClosedTab,
        ChromeAction::ToggleBroadcast,
    ] {
        let entry = entries
            .iter()
            .find(|e| e.target == command_palette::Target::Action(action))
            .unwrap_or_else(|| panic!("{action:?} is missing"));
        assert!(entry.chord.is_some(), "{action:?} has a key");
    }
}

#[test]
fn a_menu_row_opens_the_palette() {
    use emuterra_ui::chrome::ChromeAction;
    assert!(emuterra_ui::menu_bar::MENUS
        .iter()
        .flat_map(|menu| menu.entries)
        .any(|row| row.action == ChromeAction::ShowCommandPalette));
}
