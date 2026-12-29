//! The **form page** — the container, and the rule that ended its use.
//!
//! ## What is under test
//!
//! Two things, and the second is the newer:
//!
//! * the **container** — the band page: the page is **content** drawn in the
//!   band, the terminal behind it keeps running, `Esc` gives the keyboard
//!   **back** and does **not** close the page, the page's own **`✕`** closes
//!   it, and the page is a **tab** in the strip;
//! * and the **rule**: **every confirm and every short form is a centred
//!   pop-up**, and only the **big** surfaces (Settings, Files, Help,
//!   Diagnostics, Commands, About, Home) are tabs.
//!
//! ## Why the container is still here
//!
//! Because the container is the window's **own** vocabulary — the page in the
//! band, over a terminal that keeps running — and it is still the window's
//! door ([`TerminalApp::open_form_page`]). What changed is **which surfaces
//! use it**: none of them. The twelve surfaces that used to open a page open
//! a **pop-up** now, and this file proves both halves — the container's own
//! rules, and the pop-ups.

use emuterra_ui::file_dialog::{on_worker, FilePicker, Pick, PickHandle, PickRequest};
use std::sync::Arc;
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_ui::app::{Action, Bindings, Focus, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::rotate_dialog::RotationSource;

/// The window's size.
const SIZE: (u32, u32) = (1200, 800);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The **escape**, as the window's own key table says it.
fn escape() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Escape,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The **down** arrow, as the window's own key table says it.
fn down() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The **left** arrow, as the window's own key table says it.
fn left() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Left,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The **right** arrow, as the window's own key table says it.
fn right() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Right,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A window with **one live session**, the schema's own settings, and the
/// folder key's own source.
fn an_app(dir: &tempfile::TempDir) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let source = RotationSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: PasswordSetup {
            store: Arc::new(MemoryStore::new()) as Arc<dyn SecretStore>,
            policy: PasswordPolicy::Ask,
            cache: Arc::new(SessionCache::new(Duration::from_secs(0))),
        },
    };
    TerminalApp::with_session(
        "form page",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(source)
}

/// The **folder key panel**, open.
///
/// It is a **floating panel** and not a page: the form is short and a page
/// gave it a whole tab and a whole band.
fn the_folder_key_page(dir: &tempfile::TempDir) -> TerminalApp {
    let mut app = an_app(dir);
    assert!(
        app.open_folder_key("A/C"),
        "the folder key panel did not open"
    );
    app
}

/// The **New session form**, open **in the band** — the form page's own
/// example.
///
/// The **New session** form is a centred **pop-up** now, so the page's own
/// rules are walked through the window's **own** page door —
/// [`TerminalApp::open_form_page`] — with the same form.
fn the_connect_page(dir: &tempfile::TempDir) -> TerminalApp {
    let mut app = an_app(dir);
    let modal =
        emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default());
    app.open_form_page(modal, emuterra_ui::icons::IconId("session"));
    app
}

/// The **three rules** the page container follows.
///
/// * the **content** is reachable as a page — the panel's rows are the page's
///   rows, and the model is the panel's own;
/// * the **panel is gone** — the purpose is no longer opened as a modal;
/// * the **page is not a sheet** — the terminal behind it is not covered and
///   keeps running.
fn assert_it_is_a_page(app: &mut TerminalApp, name: &str) {
    assert!(app.form_page_is_shown(), "{name}: the page is showing");
    assert!(
        !app.modal_is_open(),
        "{name}: and it is not a sheet over the terminal"
    );
    assert!(
        app.panel_is_open(),
        "{name}: the content is still open — the container changed, not the content"
    );
    // The **terminal behind** keeps running: `Esc` gives the keyboard back,
    // and a letter then reaches the shell.
    app.press(escape());
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "{name}: the keyboard is the terminal's"
    );
    assert!(
        matches!(app.press(typed('l')), Some(Action::Write(_))),
        "{name}: the letter reached the shell behind the page"
    );
    assert!(
        app.form_page_is_shown(),
        "{name}: and the page is STILL showing — `Esc` does not close it"
    );
}

/// The **four rules** a pop-up follows.
///
/// * the pop-up is **on the screen** — a centred panel over the terminal;
/// * it is **not a tab** in the strip — the strip does not grow;
/// * the **content** is the panel's own — a change of container, never of
///   behaviour;
/// * and it **has the keyboard** — a pop-up is a keyboard trap, and `Esc` is
///   the way out of it.
fn assert_it_is_a_popup(app: &mut TerminalApp, name: &str) {
    assert!(app.modal_is_open(), "{name}: the pop-up is showing");
    assert!(
        !app.form_page_is_shown(),
        "{name}: and it is not a tab in the strip"
    );
    assert!(
        app.panel_is_open(),
        "{name}: the content is still open — the container changed, not the content"
    );
    assert_eq!(
        app.focus(),
        Focus::Modal,
        "{name}: the keyboard is the pop-up's"
    );
}

/// The **page container** is still the window's own door — and a form opened
/// through it is a **page**: content in the band, over a terminal that keeps
/// running, with `Esc` giving the keyboard back.
#[test]
fn the_page_door_opens_a_page_and_not_a_sheet() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);
    assert_it_is_a_page(&mut app, "the connect form in the band");
}

/// The **updater** is a centred **pop-up**.
///
/// The updater's panel is rebuilt by its **worker** — the check runs on a
/// thread and the panel is rebuilt when the channel says something arrived —
/// and the rebuild replaces the pop-up's content in place, the way it
/// replaced the sheet's.
#[test]
fn the_updater_is_a_popup() {
    let mut app = an_app(&tempfile::tempdir().expect("a temporary directory"));
    assert!(app.show_update_check(), "the updater's pop-up did not open");
    assert_it_is_a_popup(&mut app, "the updater");
}

/// A window that knows where the **hosts** are — the preset forms' own
/// files.
fn an_app_with_hosts(dir: &tempfile::TempDir) -> TerminalApp {
    let mut app = an_app(dir);
    // The **config** the window was told about: one host, so the panels that
    // list the hosts have something to list.
    std::fs::write(
        dir.path().join("config"),
        "Host web-1\n  HostName 192.0.2.10\n  User root\n  Port 22\n\n         Host db-1\n  HostName 192.0.2.11\n  User root\n  Port 22\n",
    )
    .expect("the config is written");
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
    app = app.with_host_source(source);
    // The **bookmark** the host's own panels need: the rotation asks for a
    // host that has one, because a new key has nowhere to be recorded
    // otherwise.
    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        dir.path().join("bookmarks.toml"),
        dir.path().join("settings.toml"),
    );
    store
        .upsert(emuterra_session::bookmarks::Bookmark {
            name: "web-1".to_string(),
            hostname: "192.0.2.10".to_string(),
            user: "root".to_string(),
            port: 22,
            ..Default::default()
        })
        .expect("the bookmark is saved");
    app
}

/// The **preset forms** are centred **pop-ups**.
///
/// **Two** forms claim it: the one that saves a host's session settings as a
/// preset, and the one that creates a host. Both are forms — a set of rows
/// and a row of buttons — and a form is a **pop-up**.
#[test]
fn the_preset_forms_are_popups() {
    let dir = tempfile::tempdir().expect("a temporary directory");

    // The **save-as-preset** form.
    let mut app = an_app_with_hosts(&dir);
    assert!(
        app.open_save_preset("web-1"),
        "the save-as-preset pop-up did not open"
    );
    assert_it_is_a_popup(&mut app, "the save-as-preset form");

    // The **new-host** form.
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_new_host(), "the new-host pop-up did not open");
    assert_it_is_a_popup(&mut app, "the new-host form");
}

/// The **folder checklist** is a centred **pop-up**.
///
/// It is the **third** form that claims the rotation's purpose: the folder
/// key, the folder checklist and the rotation's own steps. The checklist
/// asks **no** question — every row has its own *Run*, and nothing runs until
/// a person presses it — so it is a form, and a form is a **pop-up**.
#[test]
fn the_folder_checklist_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_key_batch("A/C"),
        "the folder checklist pop-up did not open"
    );
    assert_it_is_a_popup(&mut app, "the folder checklist");
}

/// The pop-up's **buttons row** takes its own keys.
///
/// The panel's own rule: `Left` and `Right` move the **selected** button, and
/// the space moves it on. A pop-up that swallowed them would leave a person
/// unable to choose between *Export* and *Cancel* — and the button that
/// `Enter` presses would be the wrong one.
#[test]
fn the_popups_buttons_row_takes_its_own_keys() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_export_dialog(), "the export pop-up did not open");

    // The focus walks to the **buttons** row — the last one.
    for _ in 0..app.modal_rows().len() + 2 {
        if matches!(
            app.modal_rows().get(app.modal_focus()),
            Some(emuterra_ui::modal::ModalRow::Buttons { .. })
        ) {
            break;
        }
        app.press(down());
    }
    let selected = |app: &TerminalApp| match app.modal_rows().get(app.modal_focus()) {
        Some(emuterra_ui::modal::ModalRow::Buttons { selected, .. }) => *selected,
        _ => usize::MAX,
    };
    let before = selected(&app);
    assert_ne!(before, usize::MAX, "the focus is on the buttons row");

    app.press(right());
    assert_eq!(
        selected(&app),
        before + 1,
        "the right arrow moved the selected button"
    );
    app.press(left());
    assert_eq!(selected(&app), before, "the left arrow moved it back");
}

/// The **export form** is a centred **pop-up**.
///
/// The export form is the **summary before the file is written**: it says how
/// many hosts the export carries, what the format does with the tree and the
/// format's warnings — and it asks **no** question. It is a form, and a form
/// is a **pop-up**.
#[test]
fn the_export_form_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_export_dialog(), "the export pop-up did not open");
    assert_it_is_a_popup(&mut app, "the export form");
}

/// The **import checklist** is an **inline row** of the host manager's panel.
///
/// A checklist is a list of questions **inside** a list of hosts: the
/// manager's own rows are on the panel, the checklist's own rows are below
/// them, and the checklist is **not** a panel of its own.
#[test]
fn the_import_checklist_is_a_popup_over_the_hosts_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    // The **Hosts page** is open first: the checklist is the list of
    // questions **about** the hosts the page lists, and the page stays behind
    // the pop-up while the pop-up is up.
    assert!(app.open_host_manager(), "the Hosts page did not open");
    assert!(
        app.open_import_checklist(),
        "the checklist did not open over the Hosts page"
    );

    // The checklist is a **pop-up** over the **Hosts page**.
    assert!(app.modal_is_open(), "the pop-up is showing");
    assert!(
        !app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
    assert!(
        app.manager_is_open(),
        "and the Hosts page's own state is there"
    );
    assert!(app.import_list_is_open(), "and the checklist's state too");

    let text = app.modal_lines().join("\n");
    assert!(
        !text.contains("Import from SSH config"),
        "the checklist's title is not repeated in its body: {text}"
    );
    assert!(
        text.contains("db-1"),
        "and the checklist lists the host that is not imported: {text}"
    );
}

/// The checklist's rows are **cells in the manager's four
/// columns** under a heading and a column header of their own, so the painter's
/// one column-width computation lines the two tables up (a padded string only
/// lines up in a monospace font).
///
/// The **folder** is a heading row and not a column, the way the manager's
/// list has it — so the two tables share their columns *and* their shape.
#[test]
fn the_checklist_rows_are_cells_in_the_managers_columns() {
    use emuterra_ui::modal::{ModalRow, CELL_SEPARATOR};
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_import_checklist());
    let rows = app.modal_rows();
    assert!(
        rows.iter().any(|row| matches!(row, ModalRow::Heading(_))),
        "the folders are heading rows, the way the manager's list has them"
    );
    let after = rows;
    let header = after
        .iter()
        .find_map(|r| match r {
            ModalRow::ColumnHeader(h) => Some(h.clone()),
            _ => None,
        })
        .expect("the checklist has a column header");
    assert_eq!(
        header.split(CELL_SEPARATOR).count(),
        3,
        "the header has the checklist's three columns (the empty Imported one is gone): {header:?}"
    );
    let choices: Vec<&String> = after
        .iter()
        .filter_map(|r| match r {
            ModalRow::Choice { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert!(!choices.is_empty(), "the checklist lists a host");
    for label in choices {
        assert_eq!(
            label.split(CELL_SEPARATOR).count(),
            3,
            "a checklist row is three cells, the header's, not a padded string: {label:?}"
        );
    }
}

/// The checklist's **check boxes** are the person's choice, and the *Import*
/// button reads them.
///
/// This is the defect the inline row found: a `Space` on a host's check box
/// ticked the **panel's** row, and the **model** never heard of it — so the
/// *Import* button found nothing checked and the checklist's boxes did
/// nothing.
#[test]
fn the_checklists_check_boxes_reach_the_import() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(
        app.open_import_checklist(),
        "the checklist did not open inside the manager's panel"
    );

    // The row of the host that is **not** imported.
    let row = app
        .modal_rows()
        .iter()
        .position(|row| {
            matches!(
                row,
                emuterra_ui::modal::ModalRow::Choice { key, .. }
                    if key == &format!(
                        "{}{}",
                        emuterra_ui::import_dialog::PREFIX,
                        "db-1"
                    )
            )
        })
        .expect("the checklist has the host's row");
    app.focus_modal_row(row);

    // The **space** that ticks it.
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(' '),
        shift: false,
        ctrl: false,
        alt: false,
    });

    let checked = app
        .import_list()
        .expect("the checklist is open")
        .checked_aliases();
    assert!(
        checked.contains(&"db-1".to_string()),
        "the check box reached the model: {checked:?}"
    );
}

/// Another tab takes the keyboard **back** from the page.
///
/// The page is a **tab**: when another tab is shown, the page is not on the
/// screen, and a page that kept the keyboard would swallow the person's
/// typing into a form they cannot see — the same lie the Settings page's
/// rule refuses to tell, and the rule every page keeps.
#[test]
fn another_tab_takes_the_keyboard_back_from_the_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    let modal = emuterra_ui::export_dialog::ExportDialog::default().modal();
    app.open_form_page(modal, emuterra_ui::icons::IconId("save"));
    assert_eq!(app.focus(), Focus::Form, "the page has the keyboard");

    // The **session tab** — the window's own door to another tab.
    let session = usize::from(app.home_tab());
    assert!(app.select_tab(session), "the session tab is showing");
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard is the terminal's — the page is not on the screen"
    );
}

/// A **new session** takes the keyboard back from the page.
///
/// The **other** door: the doors that write the active tab directly — a new
/// session, a pane that arrives from another window, a restored layout — and
/// not through the strip's click. The rule is **one**, so the door that adds a
/// tab gives the keyboard back exactly like the door that shows one.
#[test]
fn a_new_session_takes_the_keyboard_back_from_the_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    let modal = emuterra_ui::export_dialog::ExportDialog::default().modal();
    app.open_form_page(modal, emuterra_ui::icons::IconId("save"));
    assert_eq!(app.focus(), Focus::Form, "the page has the keyboard");

    assert!(app.open_local_tab(), "the local tab did not open");
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard is the terminal's — the session is showing"
    );
}

/// The **move to window** list is a centred **pop-up**.
///
/// The list is the program's **other windows** and *New window* first. The
/// plan called it an **inline row** of "the page it belongs to" — and the
/// window has no such page: the list is about the **windows of the process**,
/// and none of the window's pages is about the panes. So it is a **pop-up** of
/// its own.
#[test]
fn the_move_to_window_list_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_move_to_window(),
        "the move-to-window pop-up did not open"
    );
    assert_it_is_a_popup(&mut app, "the move to window list");
}

/// The **key generator** is a centred **pop-up**.
///
/// The key generator claims **no** purpose of its own — every other purpose
/// is claimed by another panel — so it carries `Info`, the one `Modal::new`
/// gives every panel.
#[test]
fn the_key_generator_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_keygen_dialog(),
        "the key generator pop-up did not open"
    );
    assert_it_is_a_popup(&mut app, "the key generator");
}

/// The **parallel run** is a centred **pop-up**.
///
/// The run is a form and then a **table of results**: the hosts, the command,
/// the view switch and the *Run* button — and the three views that follow the
/// run. It asks **no** question, so it is a form and a form is a **pop-up**.
#[test]
fn the_parallel_run_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_parallel_dialog(),
        "the parallel pop-up did not open"
    );
    assert_it_is_a_popup(&mut app, "the parallel run");
}

/// The **rotation** is a **floating panel**.
///
/// The rotation is a form with progress: the form says what will happen — an
/// install or a rotation, decided by whether the host has a private key — and
/// the run's five steps follow on the same panel. It asks **no** question, so
/// it is a form — and a form that is **short** is a **panel**: a page gave the
/// three groups a whole tab and a whole band, and the panel is **sized to its
/// own rows** and stands where the person asked for it.
#[test]
fn the_rotation_is_a_floating_panel() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(
        app.open_rotation("web-1"),
        "the rotation panel did not open"
    );
    // The **panel** is showing — and it is **not** a page in the band.
    assert!(app.modal_is_open(), "the rotation is a panel");
    assert!(
        !app.form_page_is_shown(),
        "the rotation is not a page in the band"
    );
    assert!(
        app.panel_is_open(),
        "the content is open — the container changed, not the content"
    );
}

/// The **connect form** is a centred **pop-up**.
///
/// The long form of the quick-connect row: the host, the port, the user, the
/// authentication mode, the switches and the buttons. It is a form and not a
/// question — the form **stays open** when a value is refused, and the reason
/// goes to the status strip — so it is a **pop-up**.
#[test]
fn the_connect_form_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_connect_dialog(), "the connect pop-up did not open");
    assert_it_is_a_popup(&mut app, "the connect form");
}

/// The **tunnels' form** is a centred **pop-up**.
///
/// The form is a set of rows — the name, the kind, the bind, the port, the
/// target — and a row of buttons. It asks **no** question, so it is a form
/// and a form is a **pop-up**.
#[test]
fn the_tunnels_form_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_tunnel_form(), "the tunnels' pop-up did not open");
    assert_it_is_a_popup(&mut app, "the tunnels' form");
}

/// The **host manager** is a centred **pop-up**.
///
/// The manager is **one list** that says everything about every host the
/// program knows: the config's hosts, the bookmarks, the *imported* column and
/// the buttons. It asks **no** question — every row is a fact — so it is a form
/// and a form is a **pop-up**. The **Hosts page** is a **page** in the strip,
/// and not a pop-up: the host list is a **big surface**, and the big surfaces
/// are tabs.
#[test]
fn the_host_manager_is_a_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_host_manager(), "the Hosts page did not open");
    assert!(
        app.hosts_page_is_shown(),
        "the host manager: the page is showing"
    );
    assert!(
        !app.modal_is_open(),
        "the host manager: and it is not a pop-up over the terminal"
    );
    let rows: Vec<String> = app
        .hosts_page_model()
        .expect("the page is open")
        .rows()
        .iter()
        .map(|row| row.alias.clone())
        .collect();
    assert!(
        rows.iter().any(|row| row == "web-1"),
        "and the page carries the manager's own rows: {rows:?}"
    );
}

/// The **syntax editor** is a centred **pop-up**.
///
/// The editor is a form over the user's own syntax definitions: a set of
/// rows, a **slot** to write into and a row of buttons. It asks **no**
/// question, so it is a form and a form is a **pop-up**.
#[test]
fn the_syntax_editor_is_a_popup() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_syntax_editor(), "the editor pop-up did not open");
    assert_it_is_a_popup(&mut app, "the syntax editor");
}

/// The page's **terminal** is the pane the person was looking at.
///
/// The page is a tab that owns **no** session, and the shell behind it keeps
/// running — so "which shell" needs an answer while the page's own tab is
/// the one showing. The pane is an **identity**: a tab closed while the page
/// is open renumbers the indices, and the identity does not move.
#[test]
fn the_pages_terminal_is_the_pane_the_person_was_looking_at() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = the_connect_page(&dir);
    assert_eq!(
        app.page_behind_pane(),
        Some(0),
        "the pane behind the page is the one the person was on"
    );
}
/// The folder key is a **floating panel** and not a page.
///
/// The form is **short** — three sentences, one field and a foot — and a page
/// gave it a whole tab and a whole band: the panel is **sized to its own
/// rows** and stands over the terminal band, like the *Install key* form.
#[test]
fn the_folder_key_is_a_floating_panel() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = the_folder_key_page(&dir);

    assert!(
        app.modal_is_open(),
        "the folder key is a floating panel and it is showing"
    );
    assert!(
        !app.form_page_is_shown(),
        "and it is not a page in the band: a page is a tab"
    );
    assert!(
        app.panel_is_open(),
        "the panel's content is still open — the container changed, not the content"
    );
}

/// The pop-up's **content** is the panel's own — the same rows, the same text.
///
/// A change of container is a change of **container**, never of **behaviour**:
/// the rows are the ones the panel always built, and the pop-up draws them.
#[test]
fn the_popups_rows_are_the_panels_own_rows() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = the_folder_key_page(&dir);

    let rows = app.modal_rows();
    assert!(
        rows.iter().any(|row| matches!(
            row,
            emuterra_ui::modal::ModalRow::Expander { key, .. }
                if key == "folder-key-details"
        )),
        "the pop-up carries its folder-key explanation in an expander: {rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row, emuterra_ui::modal::ModalRow::Group(_))),
        "the folder-key popup has no one-control group heading: {rows:?}"
    );
    assert!(
        rows.iter()
            .any(|row| matches!(row, emuterra_ui::modal::ModalRow::Input { .. })),
        "the pop-up carries the panel's own field: {rows:?}"
    );
}

/// A **letter** reaches the shell behind the page.
///
/// The page is content, not a keyboard trap: a person reading a form can still
/// type a command.
#[test]
fn a_letter_reaches_the_shell_behind_the_page() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);

    // The page's own **focused row** is a field here, so the letter is the
    // field's — and the shell does **not** see it.
    assert!(
        !matches!(app.press(typed('l')), Some(Action::Write(_))),
        "the field took the letter"
    );

    // And with the keyboard **back at the terminal** (the page's `Esc`), the
    // letter is the shell's.
    app.press(escape());
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard is the terminal's"
    );
    assert!(
        matches!(app.press(typed('l')), Some(Action::Write(_))),
        "the letter reached the shell behind the page"
    );
}

/// The page takes **only** the keys its focused row wants — and the rest
/// reach the shell behind it.
///
/// The page's focus is on the **field** here, so a letter is the field's. And
/// with the focus on a row that is **not** a field, the letter is nobody's:
/// it reaches the shell, while the page still has the keyboard.
#[test]
fn the_page_takes_only_the_keys_its_focused_row_wants() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);

    // The focus walks **down** the page's rows — the page's own `Down`, which
    // moves the focus and not the scroll — until it stands on a row that is
    // **not** a field: the foot's row of buttons.
    //
    // The page's rows are walked to their end, so the focus is on the foot
    // however many rows the form has.
    for _ in 0..12 {
        app.press(down());
    }
    assert_eq!(app.focus(), Focus::Form, "the page still has the keyboard");

    assert!(
        matches!(app.press(typed('l')), Some(Action::Write(_))),
        "the letter reached the shell behind the page"
    );
}

/// `Esc` gives the keyboard **back** and does **not** close the page.
#[test]
fn esc_gives_the_keyboard_back_and_the_page_stays_open() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);

    app.press(escape());
    assert_eq!(
        app.focus(),
        Focus::Terminal,
        "the keyboard is the terminal's"
    );
    assert!(
        app.form_page_is_shown(),
        "and the page is STILL showing — `Esc` does not close it"
    );
}

/// The page's own **`✕`** closes it — and the terminal's tab is untouched.
#[test]
fn the_pages_close_control_closes_it_and_nothing_else() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);
    let panes = app.pane_count();
    let tabs = app.tab_count();

    app.refresh_hits(SIZE);
    let spot = app
        .hit_map()
        .page_close
        .expect("the page's close control is a target of its own");
    assert_eq!(spot.hit, Hit::PageClose, "it is the close");

    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        app.click_at(at.0, at.1),
        Hit::PageClose,
        "the click landed on the cross"
    );
    assert!(!app.form_page_is_shown(), "the page is closed");
    assert_eq!(app.pane_count(), panes, "the terminal's pane is untouched");
    assert_eq!(
        app.tab_count(),
        tabs - 1,
        "and only the page's own tab is gone"
    );
}

/// The page is a **tab** in the strip, and it owns **no session**.
#[test]
fn the_page_is_a_tab_in_the_strip() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    let sessions = app.tab_count();
    let modal =
        emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default());
    app.open_form_page(modal, emuterra_ui::icons::IconId("session"));

    // The page's tab is **after** the session tabs: opening it moves no
    // session tab.
    assert_eq!(
        app.tab_count(),
        sessions + 1,
        "the page's own tab is in the strip"
    );
    assert!(
        app.form_page_is_shown(),
        "and the page's own tab is the one showing"
    );
    assert!(
        app.form_page_tab_index().is_some(),
        "and the page knows where its tab is"
    );
    assert!(
        app.tab_titles()
            .iter()
            .any(|tab| tab.kind == chrome::SessionKind::Form),
        "and the strip draws it as a page's tab"
    );

    // The page's tab carries a **cross** of its own, and the cross closes the
    // page — the same door as the page's `✕`.
    app.refresh_hits(SIZE);
    let page_tab = app.form_page_tab_index().expect("the page's tab");
    let cross = app
        .hit_map()
        .tab_closes
        .iter()
        .find(|spot| spot.hit == Hit::TabClose(page_tab))
        .cloned()
        .expect("the page's tab carries a cross of its own");
    let at = (
        cross.band.x + cross.band.w / 2.0,
        cross.band.y + cross.band.h / 2.0,
    );
    assert_eq!(
        app.click_at(at.0, at.1),
        Hit::TabClose(page_tab),
        "the click landed on the tab's cross"
    );
    assert!(!app.form_page_is_shown(), "closing the tab closed the page");
}

/// The page's **rows** are targets of their own, and they are **drawn** where
/// they are **clicked** (the "drawn in one place, pressed in another" defect).
#[test]
fn the_pages_rows_are_targets_and_they_are_where_they_are_drawn() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = the_connect_page(&dir);

    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let row = map
        .form_hits
        .iter()
        .find(|spot| matches!(spot.hit, Hit::FormRow(_)))
        .expect("the page's rows are targets of their own");
    assert!(!row.band.is_empty(), "the row has a place");

    let at = (row.band.x + row.band.w / 2.0, row.band.y + row.band.h / 2.0);
    assert_eq!(
        app.click_at(at.0, at.1),
        row.hit,
        "the click landed on the row the map named"
    );
}

/// A file picker the person closes without choosing.
struct Cancels;

impl FilePicker for Cancels {
    fn pick_save(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Ok(Pick::Cancelled))
    }
    fn pick_open(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Ok(Pick::Cancelled))
    }
}

/// The page's **buttons** are the panel's own buttons, and they answer the
/// same way.
#[test]
fn the_pages_buttons_are_the_panels_own_buttons() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // The first button is *Browse…*: a test never opens the system's dialog.
    let mut app = the_connect_page(&dir).with_file_picker(std::sync::Arc::new(Cancels));

    app.refresh_hits(SIZE);
    let map = app.hit_map();
    let button = map
        .form_hits
        .iter()
        .find(|spot| matches!(spot.hit, Hit::FormButton(_)))
        .expect("the page's buttons are targets of their own");
    let at = (
        button.band.x + button.band.w / 2.0,
        button.band.y + button.band.h / 2.0,
    );
    let hit = app.click_at(at.0, at.1);
    assert!(
        matches!(hit, Hit::FormButton(_)),
        "the click landed on the button: {hit:?}"
    );
}

/// The page's own **words** are the catalogue's — and the page's title is the
/// panel's own title (the catalogue's word for the folder key) **with the
/// folder it is about**.
///
/// The title names the folder: the body's first heading used to say *Folder
/// prod* under a title that said *Folder key*, and the two read as one
/// cut-off title. The title is the one place that says what the page is
/// **about**.
#[test]
fn the_page_says_what_it_is_in_the_catalogues_words() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let app = the_folder_key_page(&dir);

    let title = app.modal_title();
    let word = emuterra_session::tr!("folder-key-dialog.title");
    assert!(
        title.starts_with(&word),
        "the page's title is the catalogue's word for it: {title:?} does not start with {word:?}"
    );
    assert!(
        title.contains("A/C"),
        "the page's title names the folder it is about: {title:?}"
    );
}

/// A window that does **not** know where the ssh config is cannot open the
/// page — and says so instead of opening an empty one.
#[test]
fn a_page_that_cannot_be_opened_is_not_opened() {
    let mut bare = TerminalApp::with_session(
        "bare",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&emuterra_session::Settings::default())
            .expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&emuterra_session::Settings::default()),
    );
    assert!(
        !bare.open_folder_key("A/C"),
        "the page did not open, because the window does not know the folder"
    );
    assert!(!bare.form_page_is_shown(), "and no page is showing");
    assert!(!bare.modal_is_open(), "and no sheet is showing either");
}

/// The **door** that opens a form — the window's own builder.
type Door = fn(&mut TerminalApp) -> bool;

/// **The rule: every confirm and every short form is a centred **pop-up**,
/// and the strip does not grow a tab for it.
///
/// **A confirm never opens as a tab**. Every surface that used to open a
/// page opens a pop-up now, and the pop-up is a pop-up — the panel is on the
/// screen, the page is not, and the strip's tab count is the one it was
/// before.
#[test]
fn every_short_form_opens_as_a_popup_and_the_strip_does_not_grow() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let doors: Vec<(&'static str, Door)> = vec![
        ("the New session form", |app| app.open_connect_dialog()),
        ("the export form", |app| app.open_export_dialog()),
        ("the Run on many hosts form", |app| {
            app.open_parallel_dialog()
        }),
        ("the Add a tunnel form", |app| app.open_tunnel_form()),
        ("the import checklist", |app| app.open_import_checklist()),
        ("the syntax definition", |app| app.open_syntax_editor()),
        ("the move to window list", |app| app.open_move_to_window()),
        ("the key generator", |app| app.open_keygen_dialog()),
        ("the folder checklist", |app| app.open_key_batch("A/C")),
    ];
    for (name, open) in doors {
        let mut app = an_app_with_hosts(&dir);
        let tabs = app.tab_count();
        assert!(open(&mut app), "{name}: the form did not open");
        assert!(
            app.modal_is_open(),
            "{name}: the pop-up is not on the screen"
        );
        assert!(
            !app.form_page_is_shown(),
            "{name}: the form opened as a tab — a confirm never opens as a tab"
        );
        assert_eq!(
            app.tab_count(),
            tabs,
            "{name}: the strip grew a tab for the form"
        );
    }
}
