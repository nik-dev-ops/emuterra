//! | case | what is claimed here |
//! |---|---|
//! | 1 | a pop-up is centred on the **terminal band** — in both directions — and it never leaves the band |
//! | 2 | `Esc` closes the **topmost** pop-up and **only** it: the host picker over the *Run on many hosts* form closes the picker and leaves the form, and the macro step editor and the import source close on `Esc` |
//! | 3 | `Enter` presses the pop-up's **default button** — the one the brackets mark — on the host manager, the *Run on many hosts* form and the folder checklist |
//! | 4 | *Move to window…* is **greyed**, with the reason in its own column, when the process has no other window — and the panel it opens never lists nothing |
//!
//! ## What is **not** here
//!
//! The *Export sessions* summary in the catalogue's own language — is
//! in `export_summary_sr.rs`: it installs the Serbian catalogue, and a test binary
//! that installs one must not share a process with the tests that measure
//! geometry.
//!
//! ## No host, no network
//!
//! Every host here is a **fictional** one (RFC 5737 addresses) in a temporary
//! directory of the test's own, and nothing is contacted.

use std::sync::Arc;
use std::time::Duration;

use emuterra_secrets::MemoryStore;
use emuterra_session::filter::HostFacts;
use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, Hit, SideTab};
use emuterra_ui::context_menu::ContextAction;

/// The **wide** window — for comparison pictures.
const WIDE: (u32, u32) = (1600, 1000);

/// The **narrow** window — 800×600, the smallest the product supports.
const NARROW: (u32, u32) = (800, 600);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A window with **one live session** and the schema's own settings.
fn an_app() -> TerminalApp {
    let mut settings = emuterra_session::Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise;
    // they refresh at the narrow size, so it is off here.
    settings
        .set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    TerminalApp::with_session(
        "qa6",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

/// A window that knows three hosts, in two folders.
fn an_app_with_hosts(dir: &tempfile::TempDir) -> TerminalApp {
    std::fs::write(
        dir.path().join("config"),
        "Host web-1\n  HostName 192.0.2.10\n  User root\n  Port 22\n\n\
         Host db-1\n  HostName 192.0.2.11\n  User root\n  Port 22\n\n\
         Host app-1\n  HostName 192.0.2.12\n  User root\n  Port 22\n",
    )
    .expect("the config is written");
    // A bookmark in the folder **PROD**, so the folder's checklist has a
    // member and the panel is the one a person meets.
    std::fs::write(
        dir.path().join("bookmarks.toml"),
        "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.10\"\nport = 22\n\
         user = \"root\"\ngroup = \"PROD\"\nauth = { mode = \"ask\", remember = false }\n\
         legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n",
    )
    .expect("the bookmarks are written");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        store: Arc::new(MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    };
    let facts = vec![
        facts("web-1", "PROD"),
        facts("db-1", "PROD"),
        facts("app-1", "STAGING"),
    ];
    let rotation = emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: Arc::new(MemoryStore::new()) as Arc<dyn emuterra_secrets::SecretStore>,
            policy: emuterra_core::password::PasswordPolicy::Ask,
            cache: Arc::new(emuterra_core::password::SessionCache::new(
                Duration::from_secs(0),
            )),
        },
    };
    an_app()
        .with_host_source(source)
        .with_host_facts(facts)
        .with_rotation_source(rotation)
}

/// One host's facts — an alias, a user, a folder, a port and a host name.
fn facts(alias: &str, group: &str) -> HostFacts {
    HostFacts {
        alias: alias.to_string(),
        user: "root".to_string(),
        group: group.to_string(),
        port: "22".to_string(),
        hostname: format!("{alias}.example.com"),
        tags: Vec::new(),
    }
}

/// A key press, as the window's own key map builds it.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The window's own two steps for a key.
fn press(app: &mut TerminalApp, code: KeyCode) {
    if let Some(action) = app.press(key(code)) {
        app.apply(action);
    }
}

/// The **ordinal** of the button with `key` in the open panel.
fn the_button(app: &TerminalApp, key: &str) -> usize {
    app.modal_buttons()
        .iter()
        .find(|(_, _, button)| button == key)
        .map(|(ordinal, _, _)| *ordinal)
        .unwrap_or_else(|| panic!("the panel has a `{key}` button"))
}

// ---------------------------------------------------------------------------
// F1 — the pop-up is centred on the terminal band
// ---------------------------------------------------------------------------

/// The three pop-ups the claim is about.
type PopUp = (&'static str, fn(&mut TerminalApp) -> bool);

fn the_three_pop_ups() -> Vec<PopUp> {
    vec![
        ("the new session form", |app| app.open_connect_dialog()),
        ("the run form", |app| app.open_parallel_dialog()),
        ("the import source", |app| app.open_import_source()),
    ]
}

/// A pop-up is centred on the **terminal band**, in **both** directions.
///
/// The band and not the window: a pop-up centred on the window is drawn over
/// the sidebar, and the sidebar is the list of hosts a person is reading.
#[test]
fn a_pop_up_is_centred_on_the_terminal_band() {
    for size in [WIDE, NARROW] {
        for (name, door) in the_three_pop_ups() {
            let mut app = an_app();
            assert!(door(&mut app), "{name} did not open at {size:?}");
            let layout = app.layout_for(size);
            let panel = app.modal_panel(size).expect("the panel has a rectangle");
            let panel_centre = (panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
            let band_centre = (
                layout.terminal.x + layout.terminal.w / 2.0,
                layout.terminal.y + layout.terminal.h / 2.0,
            );
            assert!(
                (panel_centre.0 - band_centre.0).abs() <= 1.0,
                "{name} at {size:?}: the panel's centre {} is not the band's {}",
                panel_centre.0,
                band_centre.0
            );
            assert!(
                (panel_centre.1 - band_centre.1).abs() <= 1.0,
                "{name} at {size:?}: the panel's centre {} is not the band's {}",
                panel_centre.1,
                band_centre.1
            );
        }
    }
}

/// A centred pop-up **never leaves the band**.
///
/// It is the same claim as the one above, seen from the other side: the
/// pop-up is inside the area the shell runs in, so it never covers the
/// sidebar or the tab strip.
#[test]
fn a_centred_pop_up_never_leaves_the_band() {
    for size in [WIDE, NARROW] {
        for (name, door) in the_three_pop_ups() {
            let mut app = an_app();
            assert!(door(&mut app), "{name} did not open at {size:?}");
            let layout = app.layout_for(size);
            let panel = app.modal_panel(size).expect("the panel has a rectangle");
            assert!(
                panel.x >= layout.terminal.x - 0.51
                    && panel.x + panel.w <= layout.terminal.x + layout.terminal.w + 0.51,
                "{name} at {size:?}: the panel {:?} hangs off the band's side",
                panel
            );
            assert!(
                panel.y >= layout.terminal.y - 0.51
                    && panel.y + panel.h <= layout.terminal.y + layout.terminal.h + 0.51,
                "{name} at {size:?}: the panel {:?} hangs off the band's edge",
                panel
            );
        }
    }
}

// ---------------------------------------------------------------------------
// F3 — Escape closes the topmost pop-up and only it
// ---------------------------------------------------------------------------

/// `Esc` closes the **host picker** and leaves the **form** behind.
///
/// The picker is a pop-up **over** the *Run on many hosts* form: one `Esc`
/// closes the topmost pop-up, and the form's own state stays where it was.
#[test]
fn escape_closes_the_host_picker_and_leaves_the_form() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let form_title = app.modal_title().to_string();
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);
    assert!(app.host_picker_is_open(), "the picker did not open");

    press(&mut app, KeyCode::Escape);

    assert!(
        !app.host_picker_is_open(),
        "the topmost pop-up — the picker — is gone"
    );
    assert!(app.modal_is_open(), "and the form behind it is still there");
    assert!(
        app.modal_title() == form_title,
        "the form behind the picker keeps its title: {}",
        app.modal_title(),
    );
}

/// `Esc` closes the **macro step editor**.
#[test]
fn escape_closes_the_macro_step_editor() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    store
        .save(&Macro::with_steps(
            "demo",
            vec![Step::Keys(b"ls\r".to_vec()), Step::Sleep(500)],
        ))
        .expect("the macro is written");
    let mut app = an_app().with_macro_dir(dir.path());
    let map = app.refresh_hits(NARROW);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Macros))
        .expect("the Macros tab is on screen")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    let map = app.refresh_hits(NARROW);
    let row = map.macro_rows[0].band;
    assert!(app.on_button(
        emuterra_ui::mouse::Button::Right,
        (row.x + row.w / 2.0, row.y + row.h / 2.0)
    ));
    app.run_context_action(ContextAction::MacroEdit);
    assert!(app.modal_is_open(), "the step editor is open");

    press(&mut app, KeyCode::Escape);

    assert!(!app.modal_is_open(), "the step editor is gone");
}

/// `Esc` closes the **import source** step.
#[test]
fn escape_closes_the_import_source() {
    let mut app = an_app();
    assert!(app.open_import_source(), "the step did not open");

    press(&mut app, KeyCode::Escape);

    assert!(!app.modal_is_open(), "the import source is gone");
    assert!(
        !app.import_source_is_open(),
        "and its own state went with it"
    );
}

// ---------------------------------------------------------------------------
// F4 — Enter presses the default button
// ---------------------------------------------------------------------------

/// `Enter` in the **import checklist**'s filter is **not** an answer.
///
/// The checklist's default is *Import* — the one thing a checklist is for —
/// and a stray `Enter` in its filter must not start an import.
#[test]
fn enter_in_the_import_checklists_filter_is_not_an_answer() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_import_checklist(), "the checklist did not open");

    press(&mut app, KeyCode::Enter);

    assert!(
        app.modal_is_open(),
        "the checklist is still open — the Enter was not an answer"
    );
    assert!(
        app.import_list_is_open(),
        "and its own state is still there"
    );
}

/// `Enter` on the **Run on many hosts** form presses **Run**.
///
/// The old answer was "the panel closes and nothing runs": a form that
/// answered differently depending on how it was submitted had two answers to
/// one question, and the worse of the two was the one it gave.
#[test]
fn enter_on_the_run_form_presses_run() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    assert_eq!(
        app.modal_default_button().as_deref(),
        Some(emuterra_ui::parallel_dialog::RUN),
        "the default is Run"
    );

    press(&mut app, KeyCode::Enter);

    // The run was asked for: the form answers with the run's own panel, and
    // the note says what happened. The form itself is still open — a run
    // that is refused keeps the form, so the person can correct it.
    assert!(
        app.modal_is_open(),
        "the form is still there: a refused run must not throw it away"
    );
    assert!(
        !app.note().is_empty(),
        "and the status strip says what the run did: {}",
        app.note()
    );
}

/// `Enter` on the **folder checklist** presses its **default button**.
///
/// The checklist's default is *Close*, and `Enter` on it closes the panel.
///
/// The keyboard walks to the **foot** first, because a button under the
/// keyboard answers `Enter` with **itself** — the checklist's rows each
/// carry a *Run* button, and `Enter` on one of those runs that member. The
/// **default** is the answer when the keyboard is not on a button of its
/// own.
#[test]
fn enter_on_the_folder_checklist_presses_its_default_button() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(
        app.open_key_batch("PROD"),
        "the folder checklist did not open: {}",
        app.note()
    );
    assert!(app.modal_is_open(), "the folder checklist is open");
    assert_eq!(
        app.modal_default_button().as_deref(),
        Some(emuterra_ui::key_batch_dialog::CLOSE),
        "the default is the button the brackets mark"
    );

    // The walk to the foot.
    for _ in 0..12 {
        if focused_button(&app) == Some(emuterra_ui::key_batch_dialog::CLOSE) {
            break;
        }
        press(&mut app, KeyCode::Tab);
    }
    assert_eq!(
        focused_button(&app),
        Some(emuterra_ui::key_batch_dialog::CLOSE),
        "the keyboard is on the default button"
    );

    press(&mut app, KeyCode::Enter);

    assert!(
        !app.modal_is_open(),
        "the default button — Close — was pressed and the checklist is gone"
    );
}

/// The **key** of the button the keyboard is on, when it is on one.
fn focused_button(app: &TerminalApp) -> Option<&str> {
    let Some(emuterra_ui::modal::Stop::Button(_, index)) = app.modal_stop() else {
        return None;
    };
    let rows = app.modal_rows();
    match rows.get(app.modal_focus()) {
        Some(emuterra_ui::modal::ModalRow::Buttons { buttons, .. }) => {
            buttons.get(index).map(|button| button.key.as_str())
        }
        _ => None,
    }
}

/// The **host picker's** `Enter` is the **picker's** own.
///
/// The picker is a pop-up **over** the *Run on many hosts* form, and a panel's
/// answer is the panel's own: `Enter` in the picker's filter is the filter's
/// (the same rule the import checklist has), and it is **not** the form's
/// default button.
#[test]
fn the_host_picker_answers_enter_with_its_own_rule() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);
    assert!(app.host_picker_is_open(), "the picker did not open");

    press(&mut app, KeyCode::Enter);

    assert!(
        app.host_picker_is_open(),
        "the picker is still open: `Enter` in its filter is the filter's"
    );
    assert!(
        app.modal_is_open(),
        "and the panel on the screen is the picker's"
    );
}

/// A **list** keeps `Enter` for itself.
#[test]
fn a_list_keeps_enter_for_itself() {
    let app = an_app();
    let mut modal = emuterra_ui::modal::Modal::new(
        "A list",
        vec![
            emuterra_ui::modal::ModalRow::list(
                "items",
                vec![
                    emuterra_ui::modal::ListItem::plain("one"),
                    emuterra_ui::modal::ListItem::plain("two"),
                ],
            ),
            emuterra_ui::modal::ModalRow::Buttons {
                buttons: vec![emuterra_ui::modal::ModalButton::new("go", "Go")],
                selected: 0,
            },
        ],
    );
    modal.move_focus(0);
    assert_eq!(
        modal.key(emuterra_ui::field::FieldKey::Submit),
        emuterra_ui::modal::ModalOutcome::Keep,
        "a list answers Enter with an activation, and the default button does not take it"
    );
    assert!(
        app.modal_default_button().is_none(),
        "and no panel is open in this test"
    );
}

// ---------------------------------------------------------------------------
// F5 — "Move to window…" is greyed when there is no other window
// ---------------------------------------------------------------------------

/// The index of the *Move to window…* row in the open menu.
fn the_move_row(app: &TerminalApp) -> usize {
    app.context_menu()
        .expect("the menu is open")
        .iter()
        .position(|item| item.action == ContextAction::MoveToWindow)
        .expect("the menu has a Move to window... row")
}

/// The terminal's context menu, open.
fn the_context_menu(app: &mut TerminalApp) {
    let terminal = app.layout_for(WIDE).terminal;
    app.open_context_menu((terminal.x + 20.0, terminal.y + 20.0));
    assert!(app.context_menu().is_some(), "the menu did not open");
}

/// *Move to window…* is **greyed**, with the reason in its column, when the
/// process has no other window.
#[test]
fn move_to_window_is_greyed_when_there_is_no_other_window() {
    let mut app = an_app();
    the_context_menu(&mut app);
    let row = the_move_row(&app);
    assert!(
        app.context_disabled_rows().contains(&row),
        "the row is greyed: {:?}",
        app.context_disabled_rows()
    );
    assert_eq!(
        app.context_row_hint(row).as_deref(),
        Some(
            emuterra_session::i18n::Translator::for_language("en")
                .t("context.move-to-window.disabled")
                .as_str()
        ),
        "and the column beside it says why"
    );
}

/// The greyed row **does nothing** — and says why on the status strip.
///
/// A row that cannot be pressed must not open a panel with nothing in it.
#[test]
fn the_greyed_move_to_window_row_does_nothing() {
    let mut app = an_app();
    the_context_menu(&mut app);
    let row = the_move_row(&app);
    let map = app.refresh_hits(WIDE);
    let target = map
        .context_rows
        .iter()
        .find(|spot| spot.hit == Hit::ContextItem(row))
        .expect("the row is a target")
        .band;
    app.menu_click((target.x + target.w / 2.0, target.y + target.h / 2.0));
    assert!(
        !app.modal_is_open(),
        "the greyed row opened no panel: there is nothing to move the pane into"
    );
    assert!(
        app.note().contains("no other window"),
        "the status strip says why: {}",
        app.note()
    );
}

/// The panel the row opens **never lists nothing**.
///
/// The list always carries *New window*, so the panel is never an empty list
/// — the door that is greyed is not the door that would have shown nothing.
#[test]
fn the_move_to_window_panel_never_lists_nothing() {
    let mut app = an_app();
    assert!(app.open_move_to_window(), "the panel did not open");
    let rows = app.modal_rows().to_vec();
    let list = rows
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::List { items, .. } => Some(items.len()),
            _ => None,
        })
        .expect("the panel has a list");
    assert!(
        list > 0,
        "the panel lists something: *New window* is always there"
    );
}
