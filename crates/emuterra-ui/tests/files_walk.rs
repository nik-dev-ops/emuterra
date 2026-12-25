//! The **keyboard-only walk** of the Files tab.
//!
//! ## What this is for
//!
//! The walk, in words: *open the Files
//! tab, select three files, `F5`, pause one, resume it, compare the folders,
//! sync with a dry run*. This test is that walk, step by step, through the
//! window's **own** key path — [`TerminalApp::press`] — and not through the
//! methods the keys call. A walk that called `files_copy` would prove the
//! function and not the binding; the binding is what a person presses.
//!
//! ## The two halves the walk found
//!
//! They are read now, and the walk is the test that keeps them read.
//!
//! ## The fixture
//!
//! A `tempfile` directory of this test's own — three files and nothing else.
//! The local shell the app is built over is a real one; the walk never types
//! into it.

use std::path::Path;

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeAction;
use emuterra_ui::sync_dialog::PLAN;
use tempfile::TempDir;

/// A key, with no modifier.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A `Ctrl`+letter key.
fn ctrl(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        shift: false,
        ctrl: true,
        alt: false,
    }
}

/// An application with the real settings and the real font.
fn an_app() -> TerminalApp {
    let mut s = emuterra_session::Settings::default();
    // These tests are about the queue: the confirmation form has its own tests.
    s.set("sftp.confirm_transfer", "false")
        .expect("a schema key");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_settings(&s)
    .with_tree(Vec::new(), "hosts".to_string())
}

/// Three files in a folder of the test's own.
fn three_files() -> (TempDir, Vec<&'static str>) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let names = ["alpha.txt", "beta.txt", "gamma.txt"];
    for name in names {
        std::fs::write(dir.path().join(name), format!("{name}\n")).expect("the file");
    }
    (dir, names.to_vec())
}

/// What the queue says, row by row, as `(name, state)`.
fn queue_states(app: &TerminalApp) -> Vec<(String, String)> {
    app.files_tab()
        .expect("the Files tab")
        .queue
        .rows()
        .iter()
        .map(|row| (row.name.clone(), row.state.label()))
        .collect()
}

/// The plan's rows, as the panel shows them.
fn plan_rows(app: &TerminalApp) -> Vec<String> {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::List { key, items, .. } if key == PLAN => {
                Some(items.iter().map(|item| item.label.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// Every file under `dir`, with its bytes — the dry run's before-and-after.
fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = walk(dir)
        .into_iter()
        .map(|path| {
            let relative = path
                .strip_prefix(dir)
                .expect("under the root")
                .to_string_lossy()
                .into_owned();
            (relative, std::fs::read(&path).expect("the file"))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Every regular file under `dir`.
fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

/// The whole walk: open the tab, select three files, `F5`, pause one, resume
/// it, compare two folders, and run the comparison as the dry run.
#[test]
fn the_files_tab_walked_from_the_keyboard_alone() {
    let (local, names) = three_files();
    let destination = tempfile::tempdir().expect("the destination");
    let dest_files = ["alpha.txt", "gamma.txt"];
    for name in dest_files {
        std::fs::write(destination.path().join(name), format!("{name}\n")).expect("the file");
    }
    let destination_before = tree(destination.path());

    let mut app = an_app();

    // (1) **Open the Files tab** — the menu's own door, the one a person
    // reaches through *Sessions → Files…*.
    assert!(
        app.run_chrome_action_value("Files…", ChromeAction::OpenFilesTab),
        "the Files… row opened the tab"
    );
    assert!(app.files_is_open(), "the Files tab is on screen");

    // The local pane is put in the folder of the test's own: the walk needs
    // three files, and the folder the person was in is the one the pane shows.
    {
        let entries =
            emuterra_ui::transfer_queue::local_listing(local.path()).expect("the local listing");
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = local.path().to_path_buf();
        tab.local.set_entries(entries);
        tab.local_state = emuterra_ui::file_pane::ListingState::Ready;
    }
    assert!(
        app.files_page_is_shown(),
        "the page is the one showing — it is a tab and not a sheet"
    );

    // (2) **Select three files** — `Ctrl+A`, the binding the schema gives
    // `sftp.select_all_key`, through `press`.
    app.press(ctrl('a'));
    {
        let tab = app.files_tab().expect("the tab");
        assert_eq!(
            tab.local.selection_len(),
            3,
            "every one of the three rows is selected: {:?}",
            names
        );
    }

    // (3) **`F5`** — the selection is queued into the other pane.
    app.press(key(KeyCode::F(5)));
    assert_eq!(
        queue_states(&app).len(),
        3,
        "three transfers are queued: {:?}",
        queue_states(&app)
    );

    // (4) **Pause one** — the keyboard walks the page's regions (*Tab* four
    // times: local pane → remote pane → toolbar → queue → the queue's own
    // buttons). *Pause* is the **first** of the queue's buttons, and `Enter`
    // presses it.
    //
    // The queue's **chosen** row is the one the buttons act on, and the walk
    // chooses the first one: *Tab* to the queue's region and *Down* is one
    // row, but the first row is the chosen one from the start.
    for _ in 0..4 {
        app.press(key(KeyCode::Tab));
    }
    app.press(key(KeyCode::Enter));
    {
        let states = queue_states(&app);
        assert_eq!(
            states[0].1, "paused",
            "the chosen row is paused: {states:?}"
        );
        assert_eq!(states[1].1, "waiting", "and only that row: {states:?}");
        assert_eq!(states[2].1, "waiting", "and only that row: {states:?}");
    }

    // (5) **Resume it** — *Resume* is the **second** of the queue's buttons,
    // so one *Right* from *Pause* and `Enter` presses it.
    app.press(key(KeyCode::Right));
    app.press(key(KeyCode::Enter));
    {
        let states = queue_states(&app);
        assert_eq!(
            states[0].1, "waiting",
            "the chosen row is waiting again: {states:?}"
        );
    }

    // (6) **Compare the folders** — `F9` is `sftp.sync_key`, and the panel it
    // opens has the local folder as the source.
    app.press(key(KeyCode::F(9)));
    assert!(app.sync_panel_is_open(), "the sync panel is up");

    // The destination is typed into the panel's own field. The panel opens
    // with its keyboard on the **first focusable** row — the source — so one
    // *Tab* reaches the destination.
    app.press(key(KeyCode::Tab));
    for c in destination.path().to_string_lossy().chars() {
        app.press(key(KeyCode::Char(c)));
    }
    // *Tab* three times: plan list → *Delete extras* → buttons. The buttons
    // are walked in the **Windows** order, so the first button of the foot is
    // *Run* — and the panel's own answer is *Compare*, which only shows the
    // plan. One *Left* walks from *Run* to *Compare*, and *Enter* then
    // compares and writes nothing.
    for _ in 0..3 {
        app.press(key(KeyCode::Tab));
    }
    app.press(key(KeyCode::Left));
    app.press(key(KeyCode::Enter));

    // (7) **The dry run** — the comparison is shown and **nothing is
    // written**: the panel's own purpose is the plan, and the run is a second
    // button a person has to press.
    let rows = plan_rows(&app);
    assert!(
        rows.iter().any(|row| row.starts_with("+ beta.txt")),
        "the plan holds the one file the destination does not have: {rows:?}"
    );
    assert_eq!(
        tree(destination.path()),
        destination_before,
        "the comparison wrote nothing: the destination is byte for byte what it was"
    );
}

/// The **first click** on the first row of a pane with no cursor is the row
/// *Copy* takes.
///
/// The sweep clicked the first local row and then *Copy*, and the strip said
/// *"nothing is selected — pick a row first"*: the panel highlighted the row
/// and the pane had never selected anything, so `files_sync_pane_selection`
/// saw "the same position" and returned without touching the selection. A row
/// the panel shows as chosen and the copy does not take is the lie the
/// function exists to prevent.
#[test]
fn a_copy_with_no_cursor_takes_the_row_the_panel_highlighted() {
    let (local, names) = three_files();
    let mut app = an_app();
    app.open_files_tab();
    {
        let entries =
            emuterra_ui::transfer_queue::local_listing(local.path()).expect("the local listing");
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = local.path().to_path_buf();
        tab.local.set_entries(entries);
    }
    assert!(
        app.files_tab().expect("the tab").local.cursor().is_none(),
        "a fresh listing has no cursor"
    );

    app.files_copy();
    let queued: Vec<String> = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .map(|row| row.name.clone())
        .collect();
    assert_eq!(
        queued,
        vec![names[0].to_string()],
        "the first row the panel highlights is the one the copy takes"
    );
}
