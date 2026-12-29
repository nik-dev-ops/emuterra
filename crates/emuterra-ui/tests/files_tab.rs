//! The **Files tab** in the window.
//!
//! ## What is under test
//!
//! The **door** and the **panel**:
//!
//! * the *Sessions* menu holds a **Files…** row, and it is **built**;
//! * choosing it opens the Files tab — the two panes and the queue;
//! * `F5` in the panel queues the selection, and the queue's rows are the
//!   ones the panel shows;
//! * the Files tab is **not** a session pane: it owns no session, so the
//!   tab arithmetic of the strip is not changed by it.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::sftp::{
    DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, RemoteListing, SftpFault,
};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeAction;
use emuterra_ui::file_dialog::{FilePicker, Pick, PickHandle, PickRequest, PickerError};
use emuterra_ui::menu_bar;
use emuterra_ui::tabs::TabKind;

/// An application with the real settings and the real font.
/// A folder of the test's own for the local pane to start in: a window has no
/// home folder unless the program hands it one.
fn local_start() -> String {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| tempfile::tempdir().expect("a temporary folder"))
        .path()
        .to_string_lossy()
        .into_owned()
}

fn an_app() -> TerminalApp {
    let mut s = emuterra_session::Settings::default();
    s.set("sftp.local_start_dir", &local_start())
        .expect("a schema key");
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

/// Waits for the **local-files worker**'s answer to reach the window: the
/// listing and the rename that run on the worker (CODE-A-9) arrive on a tick,
/// not before the call returns. The wait is a hang guard, not the claim.
fn wait_for(app: &mut TerminalApp, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready(app) {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "{what}: the answer never arrived (note: {:?})",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The *Sessions* menu holds a **built** **Files…** row.
#[test]
fn the_sessions_menu_holds_the_files_row() {
    let sessions = menu_bar::menu("Sessions").expect("the Sessions menu");
    let row = sessions
        .entries
        .iter()
        .find(|entry| entry.label_key == "menu-sessions.files")
        .expect("Sessions holds Files…");
    assert_eq!(row.action, ChromeAction::OpenFilesTab);
    assert_eq!(
        row.disabled_reason(),
        None,
        "the row is built: it opens the Files tab"
    );
}

/// Choosing the row opens the **Files tab**.
#[test]
fn choosing_files_opens_the_files_tab() {
    let mut app = an_app();
    assert!(!app.files_is_open(), "the tab is not open yet");

    let opened = app.run_chrome_action_value("Files…", ChromeAction::OpenFilesTab);
    assert!(opened, "the action opened the tab");
    assert!(app.files_is_open(), "and the tab is there");

    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.queue.rows().len(),
        0,
        "the queue is empty: nothing was copied yet"
    );
    assert!(
        !tab.local_path.as_os_str().is_empty(),
        "the local pane is in a folder: {}",
        tab.local_path.display()
    );
}

/// The window's size in the tests that read the page's geometry.
const SIZE: (u32, u32) = (1200, 800);

/// Gives the application its click map, exactly as `draw()` would.
///
/// Through the application's **own** entry point rather than by reaching into
/// its fields: a test that pokes at internals passes while the window's own
/// path is broken.
fn draw_one_frame(app: &mut TerminalApp) {
    app.refresh_hits(SIZE);
}

/// **The Files tab is in the strip**, and opening it moves **no** session
/// tab.
#[test]
fn the_files_tab_is_in_the_strip() {
    let mut app = an_app();
    let before = app.tab_count();
    let sessions_before = app.tab_count();

    app.open_files_tab();

    assert!(app.files_is_open(), "the page's tab is in the strip");
    assert_eq!(
        app.tab_count(),
        sessions_before + 1,
        "and the strip grew by exactly one"
    );
    assert!(app.tab_count() > before, "the strip counts the page");
    assert!(app.files_page_is_shown(), "and the page is the one showing");
}

/// The Transfers dock is **hidden while it has nothing to show** and opens
/// with the first transfer (Files redesign, part 5).
#[test]
fn the_transfers_dock_is_hidden_when_empty_and_opens_on_the_first_transfer() {
    let mut app = an_app();
    app.open_files_tab();
    draw_one_frame(&mut app);

    let empty = app
        .files_page_layout()
        .expect("the page's layout")
        .transfers;
    assert!(empty.h == 0.0, "the empty queue has no dock: {empty:?}");

    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.local.move_cursor(0);
    }
    app.files_copy();
    let full = app
        .files_page_layout()
        .expect("the page's layout")
        .transfers;
    assert!(full.h > 0.0, "the first transfer opens the dock: {full:?}");
}

/// **The two panes are side by side**, each with the **Name · Size ·
/// Modified** columns the pane's own model already has.
#[test]
fn the_two_panes_are_side_by_side() {
    let mut app = an_app();
    app.open_files_tab();
    draw_one_frame(&mut app);

    let layout = app.files_page_layout().expect("the page's layout");
    assert!(
        layout.local.w > 0.0 && layout.remote.w > 0.0,
        "both panes have a width: {layout:?}"
    );
    assert!(
        layout.local.x < layout.remote.x,
        "the local pane is on the left and the remote one on the right"
    );
    assert!(
        layout.tools.y + layout.tools.h <= layout.local.y
            && layout.tools.y + layout.tools.h <= layout.remote.y
            && layout.tools.w >= layout.local.w + layout.remote.w,
        "and the toolbar is a strip above both, spanning the page"
    );
    // The **columns**: four of them, and the headings are the catalogue's.
    assert_eq!(
        layout.local_headers.len(),
        4,
        "Name · Size · Modified · Type"
    );
    assert_eq!(layout.local_headers[0], "Name");
    assert_eq!(layout.local_headers[1], "Size");
    assert_eq!(layout.local_headers[2], "Modified");
    assert_eq!(layout.local_headers[3], "Type");
    assert_eq!(layout.remote_headers, layout.local_headers);
}

/// **The page is not a sheet**: the terminal behind it is
/// not covered by a floating panel, and the page is drawn **in the band**.
#[test]
fn the_page_is_not_a_sheet() {
    let mut app = an_app();
    app.open_files_tab();
    draw_one_frame(&mut app);

    assert!(
        !app.modal_is_open(),
        "the page is a tab and not a floating panel"
    );
    assert!(app.files_page_is_shown(), "and the page is the one showing");
    // The page's area **is** the terminal band: the page covers the grid
    // instead of floating over it.
    let layout = app.files_page_layout().expect("the page's layout");
    assert!(!layout.page.is_empty(), "the page has an area of its own");
}

/// **The keys the page does not want reach no terminal** : typing in the
/// Files page's inline editor must not go into the ssh shell behind it. The page's tab owns
/// no session, the terminal behind it keeps running, and **nothing typed on the page
/// is written to it**.
#[test]
fn the_keys_the_page_does_not_want_reach_no_shell_behind_it() {
    let mut app = an_app();
    app.open_files_tab();
    let pane = app
        .active_index()
        .expect("the terminal behind the page is the pane the person was looking at");

    // The press only **says** what the key means; the window's own event
    // loop is what carries it out, so the test applies the action.
    let action = app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('z'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    if let Some(action) = action {
        app.apply(action);
    }

    // Give the shell time to echo anything it was sent: it must echo nothing.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(600);
    while std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        !app.pane_contains(pane, "z"),
        "the letter reached the shell behind the page"
    );
}

/// **A click on a row gives that pane the keyboard** — a person who clicked the
/// remote pane's row and then pressed `Down` expects the **remote** pane's
/// cursor to move.
#[test]
fn a_click_on_a_row_gives_that_pane_the_keyboard() {
    let mut app = an_app();
    app.open_files_tab();
    {
        // The **remote** pane gets rows of its own: the test cannot rely on
        // the server having anything in the folder, and the remote pane is
        // the one whose region the click has to move.
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote.set_entries(vec![
            emuterra_ui::file_pane::Entry::file("one.txt"),
            emuterra_ui::file_pane::Entry::file("two.txt"),
        ]);
    }
    draw_one_frame(&mut app);

    // The **remote** pane's first row is clicked — the point comes from the
    // frame's own hit map, so the test clicks where the row is **drawn**.
    let map = app.hit_map();
    let spot = map
        .files_hits
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                emuterra_ui::chrome::Hit::FilesRow(
                    emuterra_ui::transfer_queue::PaneSide::Remote,
                    0
                )
            )
        })
        .expect("the remote pane's first row is a target");
    app.click_at(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );

    // The click gave the **remote** pane the cursor.
    assert_eq!(
        app.files_tab().expect("the tab").remote.cursor_index(),
        Some(0),
        "the remote pane's cursor is on the row that was clicked"
    );

    // And `Down` moves the **remote** pane's cursor — and not the local one's.
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(
        app.files_tab().expect("the tab").remote.cursor_index(),
        Some(1),
        "the remote pane's cursor moved"
    );
    assert_eq!(
        app.files_tab().expect("the tab").local.cursor_index(),
        None,
        "and the local pane's did not"
    );
}

/// A key, with no modifier held.
fn key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// **`Shift+Tab` walks the regions backwards** — and it is its **own code**.
///
/// The window's own key translation turns `Tab` with `Shift` held into
/// [`emuterra_termcore::KeyCode::BackTab`] (the encoder writes `CSI Z` for
/// it), so a `Tab` with `shift` set **never arrives**: the walk backwards is
/// the **`BackTab`** arm, and without it `Shift+Tab` went to the shell as
/// `CSI Z` — readline's "undo".
#[test]
fn shift_tab_walks_the_regions_backwards() {
    let mut app = an_app();
    app.open_files_tab();

    // Two steps forward: the local pane → the remote pane → the toolbar.
    app.press(key(emuterra_termcore::KeyCode::Tab));
    app.press(key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        app.files_tab().expect("the tab").region,
        emuterra_ui::transfer_queue::FilesRegion::Toolbar,
        "two Tabs reach the toolbar"
    );

    // And one step back.
    app.press(key(emuterra_termcore::KeyCode::BackTab));
    assert_eq!(
        app.files_tab().expect("the tab").region,
        emuterra_ui::transfer_queue::FilesRegion::Remote,
        "Shift+Tab walks the regions backwards"
    );
}

/// **The page does not swallow the keys it does not use**.
///
/// A page that takes a key and does nothing with it is a **dead** key: it
/// neither moved nor reached the shell, and rule 2 does not allow that. The
/// page's regions use their **own** keys — the panes and the queue take the
/// cursor's, the two button regions take the arrows and `Enter` — and every
/// other key is the **shell's**.
#[test]
fn the_page_does_not_swallow_the_keys_it_does_not_use() {
    let mut app = an_app();
    app.open_files_tab();

    // The **local pane** has the keyboard, and `Enter` is not its key: it is
    // the shell's newline.
    let action = app.press(key(emuterra_termcore::KeyCode::Enter));
    assert!(
        matches!(action, Some(emuterra_ui::app::Action::Write(ref bytes)) if bytes == b"\r"),
        "Enter in the local pane is the shell's: {action:?}"
    );

    // And `Left` is the shell's too — the page's regions use it only in the
    // two **button** regions.
    let action = app.press(key(emuterra_termcore::KeyCode::Left));
    assert!(
        matches!(action, Some(emuterra_ui::app::Action::Write(ref bytes)) if bytes == b"\x1b[D"),
        "Left in the local pane is the shell's: {action:?}"
    );

    // And in the **toolbar** the arrows are the **page's** — the focused
    // button moves, and the shell does not see them.
    app.press(key(emuterra_termcore::KeyCode::Tab));
    app.press(key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        app.files_tab().expect("the tab").region,
        emuterra_ui::transfer_queue::FilesRegion::Toolbar,
        "the toolbar has the keyboard"
    );
    app.press(key(emuterra_termcore::KeyCode::Right));
    assert_eq!(
        app.files_tab().expect("the tab").button,
        1,
        "the focused button moved"
    );
    // And `Up` in the toolbar is the **shell's**: the button regions use
    // `Left` and `Right`, and a key the region does not use is nobody's but
    // the shell's.
    let action = app.press(key(emuterra_termcore::KeyCode::Up));
    assert!(
        matches!(action, Some(emuterra_ui::app::Action::Write(ref bytes)) if bytes == b"\x1b[A"),
        "and `Up` in the toolbar is the shell's: {action:?}"
    );
}

/// A picker that launches nothing and records what it was asked.
struct RecordingPicker {
    asked: std::sync::Mutex<Vec<emuterra_ui::file_dialog::PickRequest>>,
}

impl emuterra_ui::file_dialog::FilePicker for RecordingPicker {
    fn pick_save(
        &self,
        request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        emuterra_ui::file_dialog::on_worker(|| Err(emuterra_ui::file_dialog::PickerError::NoPicker))
    }

    fn pick_open(
        &self,
        request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        self.pick_save(request)
    }
}

/// The page's **Download** asks about the **page's own** selection.
///
/// The SFTP **side tab**'s browser has a download of its own, and it acts on
/// the browser's own selection. The Files **page** is a different surface:
/// the person clicked a row in **this** page, and the button belongs to
/// **this** page — so the selection it acts on is the page's remote pane's
/// own.
///
/// Before this, the page's *Download* asked the **browser** for its
/// selection: the person clicked a row in the page, pressed *Download*, and
/// the window said *"nothing is selected — click a row first"* — the click
/// had been thrown away.
#[test]
fn the_download_asks_about_the_pages_own_selection() {
    use std::sync::Arc;

    let asked = Arc::new(RecordingPicker {
        asked: std::sync::Mutex::new(Vec::new()),
    });
    let mut app = an_app().with_file_picker(asked.clone());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv/log".to_string();
        tab.remote
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("run.bin")]);
        // The **page's** remote pane's row is chosen.
        tab.remote
            .select_visible(0, emuterra_ui::file_pane::SelectMode::Plain);
    }

    app.files_download_with_picker();

    let asked = asked.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "the picker was asked: {asked:?}");
    assert_eq!(
        asked[0].suggested_name, "run.bin",
        "and it was asked about the **page's** row: {asked:?}"
    );
}

/// The page's **Upload** goes to the **page's own** remote folder.
///
/// The folder the page shows is the destination, and the files are the ones
/// the person chose in the **OS's** dialog.
#[test]
fn the_upload_goes_to_the_pages_own_remote_folder() {
    use std::sync::Arc;

    let asked = Arc::new(RecordingPicker {
        asked: std::sync::Mutex::new(Vec::new()),
    });
    let mut app = an_app().with_file_picker(asked.clone());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv/log".to_string();
    }

    app.files_upload_with_picker();

    let asked = asked.asked.lock().expect("the asked list");
    assert_eq!(asked.len(), 1, "the picker was asked: {asked:?}");
    assert!(
        asked[0].multiple,
        "the upload asks for **several** files: {asked:?}"
    );
}

/// **The page's queue holds the engine's rows**: the page
/// draws the **projection** and keeps **no** second copy of a task's state.
///
/// A page that kept its own list of transfers could disagree with the engine,
/// and the disagreement would be a transfer that says one thing and does
/// another.
#[test]
fn the_pages_queue_holds_the_engines_rows() {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.local.move_cursor(0);
    }
    app.files_copy();

    let page = app.files_page_model().expect("the page");
    let queue = app.files_tab().expect("the tab").queue.rows();
    assert_eq!(page.queue.len(), queue.len(), "the same rows");
    for (drawn, engine) in page.queue.iter().zip(queue.iter()) {
        assert_eq!(drawn.id, engine.id, "the same row, and not a copy of it");
        assert_eq!(drawn.text(), engine.text(), "and the same words");
    }
}

/// The page shows the two panes, the queue and the aggregate.
#[test]
fn the_page_shows_the_two_panes_and_the_queue() {
    let mut app = an_app();
    app.open_files_tab();

    let page = app.files_page_model().expect("the page");
    assert!(
        !page.local_path.is_empty(),
        "the local pane's path: {:?}",
        page.local_path
    );
    assert!(
        page.aggregate.contains("active"),
        "the aggregate line: {:?}",
        page.aggregate
    );
    assert!(
        page.queue.is_empty(),
        "and the queue is empty: {:?}",
        page.queue
    );
}

/// `F5` in the panel queues the selection of the local pane.
#[test]
fn f5_queues_the_selection() {
    let mut app = an_app();
    app.open_files_tab();

    // The local pane starts in the home folder, which the test cannot rely
    // on holding anything: the queue's claim is about the **plan**, so the
    // pane is given one entry of its own.
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.local.move_cursor(0);
    }

    app.files_copy();
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.queue.rows().len(), 1, "one transfer was queued");
    assert_eq!(tab.queue.rows()[0].name, "report.txt");
}

/// The Files tab is **not** a session pane.
#[test]
fn the_files_tab_owns_no_session_pane() {
    assert_eq!(TabKind::Files.session(), None);
    assert_eq!(
        TabKind::Home.session(),
        None,
        "and the Home tab is the other kind that owns none"
    );
}

/// The **Sync…** button opens the sync panel — the mouse's door.
///
/// The panel had `sftp.sync_key` (`F9`) and no button, so the sweep could
/// click every control in the panel and could not **open** it. The button is
/// the same call the key makes.
#[test]
fn the_sync_button_opens_the_sync_panel() {
    let mut app = an_app();
    app.open_files_tab();
    assert!(!app.sync_panel_is_open(), "the panel is not open yet");
    assert!(
        app.files_button(emuterra_ui::transfer_queue::SYNC),
        "the button is the Files tab's"
    );
    assert!(app.sync_panel_is_open(), "and it opened the sync panel");
}

/// A **panel's** button is the **panel's** own — and not the page's.
///
/// The Files **page** is a **tab**, and its own buttons are the page's own
/// targets: they are answered where the click happened, and not through the
/// panel's dispatcher. That matters because the page's queue *Cancel* and the
/// sync panel's *Cancel* carry the **same key** ("cancel").
///
/// Before this, the page's branch came first in the dispatcher, and a person
/// who pressed *Cancel* on the sync panel — with the Files page showing
/// behind it — cancelled a **transfer** and the panel stayed up.
#[test]
fn a_panels_cancel_is_the_panels_own_and_not_the_pages() {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("report.txt")]);
        tab.local
            .select_visible(0, emuterra_ui::file_pane::SelectMode::Plain);
    }
    app.files_copy();
    let before = app.files_page_model().expect("the page").queue;
    assert_eq!(before.len(), 1, "the queue holds the copy: {before:?}");

    // The sync panel opens **over** the page.
    app.files_button(emuterra_ui::transfer_queue::SYNC);
    assert!(app.sync_panel_is_open(), "the panel is open");

    // Its own **Cancel** is pressed — the fourth button of its foot.
    let pressed = app.modal_button_press(3);
    assert_eq!(
        pressed.as_deref(),
        Some("cancel"),
        "the fourth button of the sync panel is its Cancel: {pressed:?}"
    );

    assert!(
        !app.sync_panel_is_open(),
        "the panel closed: the button was the panel's"
    );
    let after = app.files_page_model().expect("the page").queue;
    assert_eq!(after.len(), 1, "the queue still holds its row: {after:?}");
    assert_ne!(
        after[0].state,
        emuterra_ui::transfer_queue::QueueState::Cancelled,
        "and the row was **not** cancelled: the page did not answer the panel's \
         button: {after:?}"
    );
}

/// The **sync panel**'s state goes with the panel.
///
/// A state without a panel is nobody's: the window's own dispatcher asks
/// *"is this panel's state there?"* and answers with the first one that is,
/// so a dismissed panel's state answers for the panel that came after it.
///
/// The shape of it: the panel's **✕** closed the panel and left the **model**
/// behind, and the window still said the sync panel was open. A keystroke in
/// any other panel then **replaced** that panel with the sync panel's — a
/// person typing in a form was thrown into a comparison they had closed.
#[test]
fn the_sync_panels_state_goes_with_the_panel() {
    let mut app = an_app();
    app.open_files_tab();
    app.files_button(emuterra_ui::transfer_queue::SYNC);
    assert!(app.sync_panel_is_open(), "the panel is open");

    // The panel goes away — the **✕** and **Esc** both come through here.
    app.close_modal();

    assert!(
        !app.sync_panel_is_open(),
        "the model went with the panel: a state without a panel is nobody's"
    );

    // And the consequence: another panel is not replaced by the sync panel's
    // when a key is typed into it.
    //
    // The **key generator** is the panel here: the Keybindings **panel** is
    // a **page** now, and a page is not a panel.
    app.open_keygen_dialog();
    let title = app.modal_title().to_string();
    assert!(!title.is_empty(), "the panel is up: {title:?}");
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('x'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(
        app.modal_title(),
        title,
        "the panel is still the panel: the sync panel did not come back"
    );
}

/// The **Files page**'s buttons are the pane's own toolbar and the queue's
/// own buttons, and **every** key the panel had is still answered.
///
/// The panel's eleven buttons are the page's **eight** (the pane's five tools
/// and the page's three transfer actions) and the queue's **four**. Every key
/// the panel answered by is still a key the window answers by — a door that
/// went away with the panel would be a door nobody has any more.
#[test]
fn the_files_page_has_every_button_the_panel_had() {
    let mut app = an_app();
    app.open_files_tab();
    draw_one_frame(&mut app);

    // The page's **toolbar**: the pane's five tools, the page's three transfer
    // actions, the entry's three own actions and the entry's **removal** (the
    // the page needs a way to remove an entry).
    let tools = emuterra_ui::chrome::FILES_PAGE_TOOLS;
    assert_eq!(tools.len(), 14, "fourteen buttons on the toolbar");
    for tool in tools {
        assert!(
            !tool.label().is_empty(),
            "every button has a word: {tool:?}"
        );
    }
    // The queue's **own** buttons.
    let queue = emuterra_ui::chrome::FILES_QUEUE_BUTTONS;
    // Ten since the Files third pass: Pause, Resume, Cancel, Cancel all,
    // Move up, Move down, Speed limit, Pause all, Resume all and When done.
    assert_eq!(queue.len(), 10, "ten buttons on the queue");
    for key in queue {
        assert!(
            !emuterra_ui::chrome::files_queue_button_label(key).is_empty(),
            "every queue button has a word: {key}"
        );
    }

    // And every key the **panel** answered by is still answered by the window.
    for key in [
        "copy",
        "move",
        "pause",
        "resume",
        "cancel",
        "cancel-all",
        "sync",
    ] {
        assert!(
            emuterra_ui::chrome::FILES_QUEUE_BUTTONS.contains(&key)
                || tools.iter().any(|tool| tool.key() == key),
            "the page has a `{key}` button"
        );
    }
}

// ── the picker's flows ───────────────────────────────────
//
// The download asks with the **operating system's own Save dialog** and the
// upload with its **Open dialog**. These tests are the flows' own: the
// picker is a **scripted** one, so nothing opens a window and nobody is
// asked — the OS's dialog is the real one, and the seam's own tests prove
// what it does with an answer.

/// A **scripted** picker: it answers what the test says and records what it
/// was asked.
struct Scripted {
    /// The answer the next ask gets.
    answer: Mutex<Result<Pick, PickerError>>,
    /// What it was asked.
    asked: Mutex<Vec<PickRequest>>,
}

impl Scripted {
    /// A picker that answers `answer`.
    fn new(answer: Result<Pick, PickerError>) -> Scripted {
        Scripted {
            answer: Mutex::new(answer),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// The requests the picker was asked, in order.
    fn asked(&self) -> Vec<PickRequest> {
        self.asked.lock().expect("the asked list").clone()
    }

    /// The answer, handed to the worker.
    fn answer(&self) -> Result<Pick, PickerError> {
        self.answer.lock().expect("the answer").clone()
    }
}

impl FilePicker for Scripted {
    fn pick_save(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        let answer = self.answer();
        emuterra_ui::file_dialog::on_worker(move || answer)
    }

    fn pick_open(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().expect("the asked list").push(request);
        let answer = self.answer();
        emuterra_ui::file_dialog::on_worker(move || answer)
    }
}

/// A lister that answers with **one** listing — the browser's remote side.
struct OneListing {
    /// The entries it lists.
    entries: Vec<RemoteEntry>,
}

impl DirectoryLister for OneListing {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        Ok(RemoteListing {
            entries: self.entries.clone(),
            truncated: false,
        })
    }
}

impl RemoteFiles for OneListing {
    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not make folders".to_string(),
        ))
    }
    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not rename".to_string(),
        ))
    }
    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not remove".to_string(),
        ))
    }
    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not set permissions".to_string(),
        ))
    }
    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other(
            "the scripted lister does not stat".to_string(),
        ))
    }
}

/// A file on the remote side.
fn remote_file(name: &str) -> RemoteEntry {
    RemoteEntry {
        name: name.to_string(),
        kind: RemoteEntryKind::File,
        size: 11,
        modified: Some(1_700_000_000),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o100_644),
        target: None,
    }
}

/// An application with a **scripted remote** and a **scripted picker**.
fn an_app_with(answer: Result<Pick, PickerError>) -> (TerminalApp, Arc<Scripted>) {
    let mut app = an_app();
    app.open_sftp_pane_with(
        Box::new(OneListing {
            entries: vec![remote_file("alpha.txt")],
        }),
        Some("web-1".into()),
    );
    // The listing arrives on the pane's **worker**, and the browser's rows
    // are there when it does.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sftp_rows().is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.sftp_rows().is_empty(),
        "the browser never listed the remote side"
    );
    // The row is **chosen**: the pane's cursor is not set until a person
    // clicks, and the download takes the browser's **target** rows.
    app.sftp_click(0, false, emuterra_ui::file_pane::SelectMode::Plain);
    let picker = Arc::new(Scripted::new(answer));
    let app = app.with_file_picker(picker.clone());
    (app, picker)
}

/// Waits for the picker's answer and drains it.
fn drain_pick(app: &mut TerminalApp) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if app.tick_file_pick() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the picker's answer did not arrive")
}

/// A file on **this** machine, in a directory of its own.
fn a_chosen_file(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join(name);
    std::fs::write(&path, b"x").expect("the file");
    (dir, path)
}

/// **The download asks**: a download with a chosen path queues a transfer
/// **to that path** — the destination is the person's answer, and the old
/// typed panel is gone.
#[test]
fn the_download_queues_a_transfer_to_the_chosen_path() {
    let (_dir, chosen) = a_chosen_file("report.txt");
    let (mut app, picker) = an_app_with(Ok(Pick::Chosen(vec![chosen.clone()])));

    app.download_with_picker();

    // The picker was asked **once**, and it was asked for a **save**.
    let asked = picker.asked();
    assert_eq!(asked.len(), 1, "the download asked the picker once");
    assert_eq!(
        asked[0].suggested_name, "alpha.txt",
        "the dialog suggests the file's own name"
    );
    assert!(
        !asked[0].multiple,
        "a save chooses one file, and not several"
    );

    drain_pick(&mut app);

    // The plan's destination is the **person's answer**.
    let plan = app.sftp_planned_transfers();
    assert_eq!(plan.len(), 1, "one transfer was planned: {plan:?}");
    assert_eq!(
        plan[0].destination,
        chosen.to_string_lossy().into_owned(),
        "the transfer goes where the person said"
    );
    assert!(
        plan[0].source.ends_with("alpha.txt"),
        "and it comes from the remote file: {}",
        plan[0].source
    );

    // The queue has a row for it.
    let rows = app.files_tab().expect("the files tab").queue.rows();
    assert_eq!(rows.len(), 1, "the queue holds the transfer: {rows:?}");
}

/// **The upload asks**: a chosen **list** of files becomes **one queue row
/// each**, and each row's source is the file the person chose.
#[test]
fn the_upload_queues_one_row_for_each_chosen_file() {
    let (_one_dir, one) = a_chosen_file("one.txt");
    let (_two_dir, two) = a_chosen_file("two.txt");
    let (mut app, picker) = an_app_with(Ok(Pick::Chosen(vec![one.clone(), two.clone()])));

    app.upload_with_picker();

    // The picker was asked for an **open** that may choose **several**.
    let asked = picker.asked();
    assert_eq!(asked.len(), 1, "the upload asked the picker once");
    assert!(
        asked[0].multiple,
        "the upload's dialog chooses several files at once"
    );

    drain_pick(&mut app);

    // **One row each**, and each row's source is the file the person chose.
    let plan = app.sftp_planned_transfers();
    assert_eq!(plan.len(), 2, "two files were planned: {plan:?}");
    assert_eq!(plan[0].source, one.to_string_lossy().into_owned());
    assert_eq!(plan[1].source, two.to_string_lossy().into_owned());
    for transfer in &plan {
        assert!(
            transfer.destination.ends_with("one.txt") || transfer.destination.ends_with("two.txt"),
            "and each lands in the browser's folder with its own name: {}",
            transfer.destination
        );
    }

    let rows = app.files_tab().expect("the files tab").queue.rows();
    assert_eq!(rows.len(), 2, "the queue holds both: {rows:?}");
}

/// **Upload folder…** asks a **directory** dialog and queues the chosen
/// folder as one **tree** row.
#[test]
fn upload_folder_asks_a_directory_dialog_and_queues_a_tree() {
    let dir = tempfile::tempdir().expect("a directory");
    let folder = dir.path().join("site");
    std::fs::create_dir_all(folder.join("inner")).expect("the folder");
    std::fs::write(folder.join("inner").join("a.txt"), b"x").expect("a file");
    let (mut app, picker) = an_app_with(Ok(Pick::Chosen(vec![folder.clone()])));

    app.upload_folder_with_picker();

    let asked = picker.asked();
    assert_eq!(asked.len(), 1, "one dialog");
    assert!(asked[0].directory, "the dialog chooses a directory");
    assert!(!asked[0].multiple, "and one folder at a time");

    drain_pick(&mut app);
    let plan = app.sftp_planned_transfers();
    assert_eq!(plan.len(), 1, "one tree: {plan:?}");
    assert!(plan[0].is_folder, "queued as a folder tree");
    assert_eq!(plan[0].source, folder.to_string_lossy().into_owned());
    assert!(
        !app.files_is_open(),
        "no Files page: the OS dialog answered"
    );
}

/// **Cancel queues nothing and opens no page**, on every upload gesture, and
/// a machine that has a picker never sees the Files page from Upload.
#[test]
fn an_upload_cancel_queues_nothing_and_opens_no_page() {
    for folder in [false, true] {
        let (mut app, _picker) = an_app_with(Ok(Pick::Cancelled));
        if folder {
            app.upload_folder_with_picker();
        } else {
            app.upload_with_picker();
        }
        drain_pick(&mut app);
        assert!(app.sftp_planned_transfers().is_empty());
        assert!(
            !app.files_is_open(),
            "a cancel opens no page (folder={folder})"
        );
    }
    // The side tab's Put button and the menu row ask the dialog and never
    // the local pane's selection.
    let (mut app, picker) = an_app_with(Ok(Pick::Cancelled));
    app.sftp_tool_action(emuterra_ui::chrome::SftpTool::Upload);
    assert_eq!(picker.asked().len(), 1, "Put asks the OS dialog");
    drain_pick(&mut app);
    assert!(
        !app.files_is_open(),
        "Put with a picker never opens the page"
    );
}

/// **A cancelled answer queues nothing**: the cancel is not an error and the
/// queue is unchanged.
#[test]
fn a_cancelled_answer_queues_nothing_and_is_not_an_error() {
    let (mut app, _picker) = an_app_with(Ok(Pick::Cancelled));

    app.download_with_picker();
    drain_pick(&mut app);

    assert!(
        app.sftp_planned_transfers().is_empty(),
        "nothing was planned"
    );
    // The queue is **unchanged**: a cancel queues nothing, so there is
    // nothing to look at — and the tab was never built.
    let queued = app
        .files_tab()
        .map(|tab| tab.queue.rows().len())
        .unwrap_or(0);
    assert_eq!(queued, 0, "the queue is unchanged");
    // The note is the **catalogue's** cancel sentence — and not a failure: a
    // person who changed their mind is shown no error.
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.cancelled"),
        "the person is shown the cancel, and not a failure: {:?}",
        app.note()
    );
}

/// **An answer with no file in it is not an answer**: the window says so
/// instead of leaving the person looking at a question that will never be
/// answered.
#[test]
fn an_answer_with_no_file_in_it_says_so() {
    let (mut app, _picker) = an_app_with(Ok(Pick::Chosen(Vec::new())));

    app.download_with_picker();
    drain_pick(&mut app);

    assert_eq!(
        app.note(),
        "nothing was chosen",
        "the person is told: {:?}",
        app.note()
    );
    assert!(
        app.sftp_planned_transfers().is_empty(),
        "and nothing was planned"
    );
}

/// **One picker at a time**: a second ask while the OS's dialog is up is
/// refused, so there is never a second dialog on the screen and the first
/// one's answer is not thrown away.
#[test]
fn a_second_ask_while_the_picker_is_up_is_refused() {
    let (mut app, picker) = an_app_with(Ok(Pick::Cancelled));

    app.download_with_picker();
    app.upload_with_picker();

    assert_eq!(picker.asked().len(), 1, "the second ask was refused");
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.busy"),
        "and the person is told why: {:?}",
        app.note()
    );

    drain_pick(&mut app);
}

/// **The fallback is not a failure**: a machine with **no picker** opens the
/// page's own pane, and the person is not shown an error.
#[test]
fn a_machine_with_no_picker_opens_the_pages_own_pane() {
    let (mut app, _picker) = an_app_with(Err(PickerError::NoPicker));

    app.download_with_picker();
    drain_pick(&mut app);

    assert!(
        app.files_is_open(),
        "the Files page is open: the person's file is still chosen, in the app's own browser"
    );
    // The note is the **catalogue's** sentence about the fallback, and not a
    // failure: the machine has no picker, and the person's file is still
    // chosen — in the app's own pane.
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.no-picker"),
        "the person is told where the file is chosen instead: {:?}",
        app.note()
    );
    assert!(
        app.sftp_planned_transfers().is_empty(),
        "and nothing was planned"
    );
}

/// **`sftp.download_dir` is where the dialog opens** — and an **empty** key
/// means the platform's own default place, not a folder named "".
#[test]
fn the_download_dialog_opens_in_the_keys_folder() {
    // The **key's** folder: the settings the window holds are the ones the
    // caller read, and the key is one of them.
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("sftp.download_dir", "/srv/downloads")
        .expect("the key takes the folder");

    let mut app = an_app().with_settings(&settings);
    app.open_sftp_pane_with(
        Box::new(OneListing {
            entries: vec![remote_file("alpha.txt")],
        }),
        Some("web-1".into()),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sftp_rows().is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    app.sftp_click(0, false, emuterra_ui::file_pane::SelectMode::Plain);
    let picker = Arc::new(Scripted::new(Ok(Pick::Cancelled)));
    let mut app = app.with_file_picker(picker.clone());

    app.download_with_picker();

    // The confirmation form replaced the Save dialog: the picker is asked
    // only by *Browse…*, and the form opens on the key's folder.
    assert!(picker.asked().is_empty(), "the form asks, not the picker");
    assert!(app.modal_is_open(), "the confirmation form is up");
    let folder = app.modal_rows().iter().find_map(|row| match row {
        emuterra_ui::modal::ModalRow::Input { key, field, .. }
            if key == emuterra_ui::transfer_confirm::FOLDER =>
        {
            Some(field.value().to_string())
        }
        _ => None,
    });
    assert_eq!(
        folder.as_deref(),
        Some("/srv/downloads"),
        "the form opens on the key's folder"
    );
}

/// **An empty key means the platform's own default place** — and not a
/// folder named "".
#[test]
fn an_empty_key_means_the_platforms_own_default_place() {
    let (mut app, picker) = an_app_with(Ok(Pick::Cancelled));

    app.download_with_picker();

    let asked = picker.asked();
    assert_eq!(asked.len(), 1, "the download asked the picker once");
    assert_eq!(
        asked[0].folder, None,
        "the dialog opens in the platform's own default place"
    );
}

/// **The page's layout rules** at two window sizes: rows never reach the
/// Transfers area, the two panes are equal halves, the toolbar is a strip
/// above both, and each pane has a scrollbar once its rows do not fit.
#[test]
fn the_layout_keeps_rows_above_transfers_and_the_halves_equal() {
    for size in [(816u32, 639u32), (1843, 826)] {
        let mut app = an_app();
        app.open_files_tab();
        {
            let tab = app.files_tab_mut().expect("the tab");
            let entries: Vec<_> = (0..200)
                .map(|i| emuterra_ui::file_pane::Entry::file(format!("f{i:03}")).with_size(5))
                .collect();
            tab.local.set_entries(entries.clone());
            tab.remote.set_entries(entries);
        }
        app.refresh_hits(size);
        let layout = app.files_page_layout().expect("the layout");
        assert!(
            layout.local_shown > 0 && layout.local_shown < 200,
            "{size:?}"
        );
        for side in [
            emuterra_ui::transfer_queue::PaneSide::Local,
            emuterra_ui::transfer_queue::PaneSide::Remote,
        ] {
            for i in 0..200 {
                if let Some(band) = layout.pane_row(side, i) {
                    assert!(
                        band.y + band.h <= layout.transfers.y + 0.01,
                        "row {i} of {side:?} reaches Transfers at {size:?}"
                    );
                }
            }
        }
        assert!(
            (layout.local.w - layout.remote.w).abs() < 0.5,
            "equal halves at {size:?}: {} vs {}",
            layout.local.w,
            layout.remote.w
        );
        assert!(layout.tools.y + layout.tools.h <= layout.local.y);
        assert!(layout.local_bar.h > 0.0 && layout.remote_bar.h > 0.0);
        for band in &layout.queue_rows {
            assert!(band.y + band.h <= layout.aggregate.y + 0.01);
        }
        // The empty state and rows are exclusive.
        let page = app.files_page_model().expect("the model");
        assert_eq!(
            page.queue_empty.is_some(),
            page.queue.is_empty() && page.offer.is_empty()
        );
    }
}

// ── the rename and the refresh ───────────────────
//
// The Files page had **no rename** and **no refresh key**: `sftp.rename_key`
// (`F2`) did nothing on the page and `sftp.refresh_key` (`Ctrl+R`) reached only
// the SFTP **side tab**. The rename existed only in that panel's row menu, and
// the page's toolbar re-read both panes while the documented key did nothing.

/// A lister that **records** what it was asked: the listings it read and the
/// renames it carried out.
///
/// The rename is the point of the record: the page's rename is a **request to
/// the server**, and a test that cannot see the request cannot tell a rename
/// from a panel that opened and did nothing.
struct Recorder {
    /// The entries every listing answers with.
    entries: Vec<RemoteEntry>,
    /// How many times the directory was listed.
    lists: Arc<Mutex<usize>>,
    /// The renames that were carried out — `(old, new)`.
    renames: Arc<Mutex<Vec<(String, String)>>>,
}

impl Recorder {
    /// The recorder over the two handles the test watches.
    fn new(
        entries: Vec<RemoteEntry>,
        lists: Arc<Mutex<usize>>,
        renames: Arc<Mutex<Vec<(String, String)>>>,
    ) -> Recorder {
        Recorder {
            entries,
            lists,
            renames,
        }
    }
}

impl DirectoryLister for Recorder {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        *self.lists.lock().expect("the counter") += 1;
        Ok(RemoteListing {
            entries: self.entries.clone(),
            truncated: false,
        })
    }
}

impl RemoteFiles for Recorder {
    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the recorder does not make folders".to_string(),
        ))
    }

    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault> {
        self.renames
            .lock()
            .expect("the renames")
            .push((old.to_string(), new.to_string()));
        Ok(())
    }

    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other("the recorder does not remove".to_string()))
    }

    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the recorder does not set permissions".to_string(),
        ))
    }

    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other("the recorder does not stat".to_string()))
    }
}

/// The rename panel's own **button** and its own **field** — the catalogue's
/// names and not a second spelling of them.
fn the_rename_button(new_name: &str) -> Vec<(String, String)> {
    vec![(
        emuterra_ui::file_ops_dialog::NAME.to_string(),
        new_name.to_string(),
    )]
}

/// The **remote** row under the cursor, in the page's own remote pane.
fn the_page_has_a_remote_row(app: &mut TerminalApp) {
    let tab = app.files_tab_mut().expect("the tab");
    tab.remote_available = true;
    tab.remote_path = "/srv/log".to_string();
    tab.remote
        .set_entries(vec![emuterra_ui::file_pane::Entry::file("alpha.txt")]);
    tab.remote.move_cursor(0);
    // The keyboard is in the **remote** pane — the pane the person is looking
    // at.
    tab.focus = emuterra_ui::transfer_queue::PaneSide::Remote;
}

/// **`F2` on a remote row renames it on the server**.
///
/// The key is the **binding** of `sftp.rename_key` and not a hard-coded `F2`,
/// and the rename is the server's own `RENAME`: the page's panel asks the
/// worker and the worker carries it out.
#[test]
fn f2_on_a_remote_row_renames_the_row_on_the_server() {
    let lists = Arc::new(Mutex::new(0usize));
    let renames = Arc::new(Mutex::new(Vec::new()));
    let recorder = Recorder::new(
        vec![remote_file("alpha.txt")],
        lists.clone(),
        renames.clone(),
    );
    let mut app = an_app();
    app.open_sftp_pane_with(Box::new(recorder), Some("web-1".into()));
    // The listing arrives on the pane's **worker**.
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sftp_rows().is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.sftp_rows().is_empty(),
        "the browser listed the remote side"
    );

    app.open_files_tab();
    the_page_has_a_remote_row(&mut app);

    // `F2` — the binding of `sftp.rename_key`.
    app.press(key(emuterra_termcore::KeyCode::F(2)));
    assert!(
        app.file_ops_is_open(),
        "the rename panel is up: {:?}",
        app.note()
    );

    // The new name, and the panel's own button.
    app.file_ops_button(
        emuterra_ui::file_ops_dialog::RENAME,
        &the_rename_button("beta.txt"),
    );
    assert!(!app.file_ops_is_open(), "the panel closed");

    // And the **server** was asked to do it.
    let deadline = Instant::now() + Duration::from_secs(5);
    while renames.lock().expect("the renames").is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    let asked = renames.lock().expect("the renames").clone();
    assert_eq!(asked.len(), 1, "the server was asked once: {asked:?}");
    assert_eq!(asked[0].0, "/srv/log/alpha.txt", "the old path");
    assert_eq!(asked[0].1, "/srv/log/beta.txt", "and the new one");
}

/// **`F2` on a local row renames the local file**.
///
/// The local pane is this machine's own, so the rename is `std::fs::rename` —
/// and the **same** name rules as the remote side, so a name the server would
/// refuse is a name this machine refuses too.
#[test]
fn f2_on_a_local_row_renames_the_local_file() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("before.txt"), b"x").expect("the file");

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("before.txt")]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }

    app.press(key(emuterra_termcore::KeyCode::F(2)));
    assert!(
        app.file_ops_is_open(),
        "the rename panel is up: {:?}",
        app.note()
    );

    app.file_ops_button(
        emuterra_ui::file_ops_dialog::RENAME,
        &the_rename_button("after.txt"),
    );
    wait_for(&mut app, "the local rename", |app| {
        app.note()
            == emuterra_session::tr!(
                "status.renamed",
                "to" => &dir.path().join("after.txt").display().to_string()
            )
    });

    assert!(
        !dir.path().join("before.txt").exists(),
        "the old name is gone"
    );
    assert!(
        dir.path().join("after.txt").exists(),
        "and the new name is there"
    );
}

/// **A name that is already there is refused** — with the catalogue's own
/// sentence, and the panel stays open.
#[test]
fn a_local_rename_that_is_taken_is_refused_with_the_catalogues_sentence() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("one.txt"), b"x").expect("the file");
    std::fs::write(dir.path().join("two.txt"), b"x").expect("the file");

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local.set_entries(vec![
            emuterra_ui::file_pane::Entry::file("one.txt"),
            emuterra_ui::file_pane::Entry::file("two.txt"),
        ]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }

    app.press(key(emuterra_termcore::KeyCode::F(2)));
    assert!(app.file_ops_is_open(), "the rename panel is up");

    app.file_ops_button(
        emuterra_ui::file_ops_dialog::RENAME,
        &the_rename_button("two.txt"),
    );

    assert!(
        app.file_ops_is_open(),
        "the panel stays open: the person may fix the name"
    );
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate_with("file-ops.rename.exists", &[("name", "two.txt")]),
        "the refusal is the catalogue's own sentence: {:?}",
        app.note()
    );
    assert!(
        dir.path().join("one.txt").exists(),
        "and nothing was renamed"
    );
}

/// **A name that is taken is refused** — even when the listing is **stale**.
///
/// The listing is what the panel judges the name against, and it can be old:
/// this machine's `rename` **replaces** what is there, and the server's
/// `RENAME` refuses it. The local side is protected the same way, with the
/// same sentence.
#[test]
fn a_local_rename_over_a_file_that_arrived_after_the_listing_is_refused() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("one.txt"), b"x").expect("the file");
    std::fs::write(dir.path().join("two.txt"), b"x").expect("the file");

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        // The **stale** listing: it knows one file, and the folder has two.
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::file("one.txt")]);
        tab.local.move_cursor(0);
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    }

    app.press(key(emuterra_termcore::KeyCode::F(2)));
    assert!(app.file_ops_is_open(), "the rename panel is up");

    app.file_ops_button(
        emuterra_ui::file_ops_dialog::RENAME,
        &the_rename_button("two.txt"),
    );
    wait_for(&mut app, "the local rename refusal", |app| {
        app.file_ops_is_open()
            && app.note()
                == emuterra_session::i18n::translate_with(
                    "file-ops.rename.exists",
                    &[("name", "two.txt")],
                )
    });

    assert!(
        app.file_ops_is_open(),
        "the panel stays open: the person may fix the name"
    );
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate_with("file-ops.rename.exists", &[("name", "two.txt")]),
        "the refusal is the catalogue's own sentence: {:?}",
        app.note()
    );
    assert_eq!(
        std::fs::read(dir.path().join("two.txt")).expect("the file"),
        b"x",
        "and the file that was there is untouched"
    );
}

/// **The Rename button is a target** — at the smallest window and at a large
/// one.
///
/// The button is the **mouse's** door to the same panel the key opens, and a
/// thirteenth button on a strip of twelve has to fit: a button that hangs over
/// the page's edge is a button a person cannot click.
#[test]
fn the_rename_button_is_a_target_at_both_window_sizes() {
    for size in [(800u32, 600u32), (1600, 1000)] {
        let dir = tempfile::tempdir().expect("a directory");
        std::fs::write(dir.path().join("one.txt"), b"x").expect("the file");

        let mut app = an_app();
        app.open_files_tab();
        {
            let tab = app.files_tab_mut().expect("the tab");
            tab.local_path = dir.path().to_path_buf();
            tab.local
                .set_entries(vec![emuterra_ui::file_pane::Entry::file("one.txt")]);
            tab.local.move_cursor(0);
        }
        app.refresh_hits(size);

        let map = app.hit_map();
        let spot = map
            .files_hits
            .iter()
            .find(|spot| {
                matches!(
                    spot.hit,
                    emuterra_ui::chrome::Hit::FilesTool(
                        emuterra_ui::transfer_queue::PaneSide::Local,
                        emuterra_ui::chrome::FilesPageTool::Rename,
                    )
                )
            })
            .expect("the Rename button is a target");
        assert!(!spot.band.is_empty(), "the button has a size at {size:?}");

        // And it is **inside** the page.
        let layout = app.files_page_layout().expect("the layout");
        assert!(
            spot.band.x + spot.band.w <= layout.page.x + layout.page.w + 0.5,
            "the Rename button is inside the page at {size:?}: {:?} in {:?}",
            spot.band,
            layout.page
        );
        // And so is **every** button of the strip: a thirteenth button on a
        // strip of twelve has to fit, or the last one hangs over the edge.
        // The pane's **row** of buttons - the seven that fit - and every
        // one of them is inside the page.
        for (index, tool) in
            emuterra_ui::chrome::files_pane_toolbar(emuterra_ui::transfer_queue::PaneSide::Local)
                .iter()
                .enumerate()
        {
            let band = layout.tool_buttons[index];
            assert!(
                band.x + band.w <= layout.page.x + layout.page.w + 0.5,
                "the {tool:?} button ({index}) is inside the page at {size:?}: {:?} in {:?}",
                band,
                layout.page
            );
            // And it does not sit under the page's own `✕`.
            assert!(
                band.x + band.w <= layout.close.x + 0.5,
                "the {tool:?} button ({index}) is clear of the close control at {size:?}: \
                 {:?} and {:?}",
                band,
                layout.close
            );
        }

        // And a click on it opens the rename panel — the mouse's door.
        app.click_at(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );
        assert!(
            app.file_ops_is_open(),
            "the click opened the rename panel at {size:?}: {:?}",
            app.note()
        );
    }
}

/// A tool click gives the pane whose labelled control was pressed the focus.
///
/// The session has a **remote side** — a local-only session's remote toolbar
/// is disabled, and a disabled control is not a target.
#[test]
fn a_remote_tool_click_gives_the_remote_pane_focus() {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab is open");
        tab.remote_available = true;
    }
    let map = app.refresh_hits((1200, 800));
    let spot = map
        .files_hits
        .iter()
        .find(|spot| {
            spot.hit
                == emuterra_ui::chrome::Hit::FilesTool(
                    emuterra_ui::transfer_queue::PaneSide::Remote,
                    emuterra_ui::chrome::FilesPageTool::Up,
                )
        })
        .expect("the Remote pane has its own Up button");
    app.click_at(
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        app.files_tab().expect("the tab remains open").focus,
        emuterra_ui::transfer_queue::PaneSide::Remote
    );
}

/// **`Ctrl+R` re-reads both panes**.
///
/// The toolbar's *Refresh* button did that; the documented
/// `sftp.refresh_key` did not reach the page at all — it was read only by the
/// SFTP **side tab**, whose own key is a different reader of the same
/// setting.
#[test]
fn ctrl_r_re_reads_both_panes() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("one.txt"), b"x").expect("the file");

    let lists = Arc::new(Mutex::new(0usize));
    let renames = Arc::new(Mutex::new(Vec::new()));
    let recorder = Recorder::new(
        vec![remote_file("alpha.txt")],
        lists.clone(),
        renames.clone(),
    );
    let mut settings = emuterra_session::Settings::default();
    settings
        .set(
            "sftp.local_start_dir",
            dir.path().to_string_lossy().as_ref(),
        )
        .expect("the key takes the folder");
    let mut app = an_app().with_settings(&settings);
    app.open_sftp_pane_with(Box::new(recorder), Some("web-1".into()));
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.sftp_rows().is_empty() && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !app.sftp_rows().is_empty(),
        "the browser listed the remote side"
    );

    app.open_files_tab();
    wait_for(&mut app, "the local listing", |app| {
        app.files_tab()
            .is_some_and(|tab| tab.local.rows().len() == 1)
    });
    assert_eq!(
        app.files_tab().expect("the tab").local.rows().len(),
        1,
        "the local pane listed the folder"
    );

    // A file appears on this machine, and the server's listing is asked for
    // again.
    std::fs::write(dir.path().join("two.txt"), b"x").expect("the file");
    let before = *lists.lock().expect("the counter");

    // `Ctrl+R` — the binding of `sftp.refresh_key`.
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('r'),
        shift: false,
        ctrl: true,
        alt: false,
    });
    wait_for(&mut app, "the local refresh", |app| {
        app.files_tab()
            .is_some_and(|tab| tab.local.rows().len() == 2)
    });

    assert_eq!(
        app.files_tab().expect("the tab").local.rows().len(),
        2,
        "the local pane was read again"
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while *lists.lock().expect("the counter") <= before && Instant::now() < deadline {
        app.collect_sftp_events();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        *lists.lock().expect("the counter") > before,
        "the remote pane was listed again"
    );
}

/// A **folder** that is there already is **merged**, not refused.
///
/// The window's own row asks — the question that is already there — and the
/// **skip** does not throw the folder away: the tree still goes, and the
/// files that are on **both** sides are left as they are. A copy that threw
/// the folder away would be a copy that could not merge.
#[test]
fn a_folder_that_is_there_already_is_merged_and_the_window_keeps_it() {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv".to_string();
        // The server holds a folder of the same name.
        tab.remote
            .set_entries(vec![emuterra_ui::file_pane::Entry::dir("docs")]);
        tab.local_path = std::path::PathBuf::from("/home/you");
        tab.local
            .set_entries(vec![emuterra_ui::file_pane::Entry::dir("docs")]);
        tab.local.move_cursor(0);
    }

    // `F5`: the local pane's folder goes to the remote pane's folder.
    app.files_copy();

    let question = app
        .files_tab()
        .expect("the tab")
        .questions
        .first()
        .cloned()
        .expect("the row asks about the folder that is there already");
    assert_eq!(
        question.transfer.destination, "/srv/docs",
        "the tree's root is the folder itself — that is the merge"
    );
    assert!(question.transfer.is_folder, "and it is a folder");

    // The **skip**: the folder still goes. The row is not a cancelled one.
    app.files_answer_question(
        question.id,
        emuterra_ui::transfer_queue::ConflictAnswer::Skip,
    );
    let tab = app.files_tab().expect("the tab");
    assert!(
        tab.queue
            .rows()
            .iter()
            .all(|row| row.state != emuterra_ui::transfer_queue::QueueState::Cancelled),
        "the folder was not thrown away: {:?}",
        tab.queue.rows()
    );
}

/// A **conflict** opens **one dialog per batch** that names both files, its
/// default is *Keep both* (never Replace), and the answer reaches the row
/// (Files redesign, part 6).
#[test]
fn a_conflict_opens_one_dialog_whose_default_keeps_both() {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv".to_string();
        tab.remote.set_entries(vec![
            emuterra_ui::file_pane::Entry::file("a.txt").with_size(10)
        ]);
        tab.local_path = std::path::PathBuf::from("/home/you");
        tab.local.set_entries(vec![
            emuterra_ui::file_pane::Entry::file("a.txt").with_size(2048)
        ]);
        tab.local.move_cursor(0);
    }
    app.files_copy();
    assert!(
        !app.files_tab().expect("the tab").questions.is_empty(),
        "the row asks"
    );
    app.tick();
    assert!(app.modal_is_open(), "the conflict asks in a dialog");
    let buttons = app.modal_buttons();
    assert_eq!(
        buttons.first().map(|b| b.2.as_str()),
        Some(emuterra_ui::conflict_dialog::KEEP_BOTH),
        "the first, default button keeps both: {buttons:?}"
    );
    assert!(
        buttons
            .iter()
            .any(|b| b.2 == emuterra_ui::conflict_dialog::REPLACE),
        "Replace is offered but is not first"
    );
    app.modal_button_press(buttons[0].0);
    assert!(!app.modal_is_open(), "the answer closes the dialog");
    assert!(
        app.files_tab().expect("the tab").questions.is_empty(),
        "the question is answered"
    );
}

/// **One picker at a time** — and the Files page's own upload is one of the
/// entry points.
///
/// The page's upload used to start a **second** picker while the first one was
/// up: the single pending slot was **replaced** and the first dialog's answer
/// was thrown away. Every entry point now comes through the one door, so a
/// second ask is refused — and the answer that is already on its way is kept.
#[test]
fn the_files_pages_upload_does_not_replace_a_pending_picker() {
    let picker = Arc::new(Scripted::new(Ok(Pick::Cancelled)));
    let mut app = an_app().with_file_picker(picker.clone());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv/log".to_string();
    }

    // The **first** ask: the picker is up and waiting for its answer.
    app.files_upload_with_picker();
    assert_eq!(
        picker.asked().len(),
        1,
        "the page's upload asked the operating system: {:?}",
        picker.asked()
    );

    // The **second** ask: refused, because the first dialog is still up.
    app.files_upload_with_picker();
    assert_eq!(
        picker.asked().len(),
        1,
        "the second ask was refused: there is one dialog on the screen, not two"
    );
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.busy"),
        "and the person is told why: {:?}",
        app.note()
    );

    // And the **first** answer is still the window's: it is the upload's own
    // cancel, not the second ask's.
    assert!(drain_pick(&mut app), "the first answer arrived");
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.cancelled"),
        "the pending answer was kept: {:?}",
        app.note()
    );
}

/// The **other** direction of the same invariant: a picker that is up for a
/// **download** is not replaced by the Files page's upload.
#[test]
fn a_pending_download_is_not_replaced_by_the_files_pages_upload() {
    let (mut app, picker) = an_app_with(Ok(Pick::Cancelled));

    // The download asks first.
    app.download_with_picker();
    assert_eq!(picker.asked().len(), 1, "the download asked");

    // The Files page's upload is refused while the download's dialog is up.
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv/log".to_string();
    }
    app.files_upload_with_picker();
    assert_eq!(
        picker.asked().len(),
        1,
        "the page's upload was refused: one picker at a time"
    );
    assert_eq!(
        app.note(),
        emuterra_session::i18n::translate("sftp-picker.busy"),
        "and the person is told why: {:?}",
        app.note()
    );
}

/// **Commander keys on the Files page** (Files redesign, part 7): letters jump
/// to the entry they begin, `Insert` selects and moves down.
#[test]
fn the_page_has_type_to_jump_and_insert_selection() {
    use emuterra_termcore::KeyCode;
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![
            emuterra_ui::file_pane::Entry::file("alpha.txt"),
            emuterra_ui::file_pane::Entry::file("bravo.txt"),
            emuterra_ui::file_pane::Entry::file("charlie.txt"),
        ]);
        tab.local.move_cursor(0);
    }
    // A letter is the page's only once a pane is engaged: the arrow key
    // engages it, and the cursor goes back to the first row.
    app.press(key(KeyCode::Down));
    app.press(key(KeyCode::Up));
    app.press(key(KeyCode::Char('c')));
    let name = |app: &TerminalApp| {
        app.files_tab()
            .and_then(|tab| tab.local.cursor().map(|row| row.entry.name.clone()))
    };
    assert_eq!(name(&app).as_deref(), Some("charlie.txt"));

    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.move_cursor(-10);
    }
    app.press(key(KeyCode::Insert));
    app.press(key(KeyCode::Insert));
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.local.selection_len(), 1, "alpha off, bravo on");
    assert_eq!(
        tab.local.cursor().map(|row| row.entry.name.as_str()),
        Some("charlie.txt")
    );
}

/// A pane of 120 fictional names, scrolled, like a large home folder.
fn a_scrolled_page(app: &mut TerminalApp, scroll: usize) {
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        let entries: Vec<_> = (0..120)
            .map(|i| {
                // Names are not in index order: a sort by name reorders them.
                emuterra_ui::file_pane::Entry::file(format!(".dot-{:03}", (i * 7) % 120))
                    .with_size(10 + i as u64)
            })
            .collect();
        tab.local.set_entries(entries.clone());
        tab.remote.set_entries(entries);
        tab.local.scroll_to(scroll);
        tab.remote.scroll_to(scroll);
    }
    draw_one_frame(app);
}

/// The row the frame draws first in the local pane, and a click on its middle.
fn click_shown_row(
    app: &mut TerminalApp,
    side: emuterra_ui::transfer_queue::PaneSide,
    nth: usize,
) -> String {
    let layout = app.files_page_layout().expect("the layout");
    let first = match side {
        emuterra_ui::transfer_queue::PaneSide::Local => layout.local_first,
        emuterra_ui::transfer_queue::PaneSide::Remote => layout.remote_first,
    };
    let index = first + nth;
    let band = layout.pane_row(side, index).expect("the row is shown");
    let clicked = app
        .files_tab()
        .expect("the tab")
        .pane(side)
        .rows()
        .get(index)
        .expect("a row")
        .entry
        .name
        .clone();
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    clicked
}

/// **Data safety**: the row that is clicked is the row that is selected and the
/// row the focus ring is on, in a scrolled list, in both panes.
#[test]
fn a_click_in_a_scrolled_list_selects_the_row_that_was_drawn_there() {
    use emuterra_ui::transfer_queue::PaneSide;
    for side in [PaneSide::Local, PaneSide::Remote] {
        let mut app = an_app();
        a_scrolled_page(&mut app, 5);
        let clicked = click_shown_row(&mut app, side, 3);
        let tab = app.files_tab().expect("the tab");
        assert_eq!(
            tab.selection(side),
            vec![clicked.clone()],
            "{side:?}: the selection is the clicked name"
        );
        assert_eq!(
            tab.pane(side).cursor().map(|r| r.entry.name.clone()),
            Some(clicked.clone()),
            "{side:?}: the cursor is on it"
        );
        // The painter's own marks: plate (the row's `selected`) and ring
        // (`*_cursor`) are on one index.
        let page = tab.page(
            Duration::ZERO,
            emuterra_ui::clock::ZoneOffset {
                seconds: 0,
                known: true,
            },
        );
        let (rows, cursor) = match side {
            PaneSide::Local => (&page.local, page.local_cursor),
            PaneSide::Remote => (&page.remote, page.remote_cursor),
        };
        let selected: Vec<usize> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.selected)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(selected.len(), 1, "{side:?}");
        assert_eq!(cursor, Some(selected[0]), "{side:?}: ring and plate agree");
        assert_eq!(rows[selected[0]].name, clicked, "{side:?}");
    }
}

/// The same after the sort changes: the clicked name, plate and ring agree.
#[test]
fn a_click_after_a_sort_change_in_a_scrolled_list_stays_on_the_clicked_row() {
    use emuterra_ui::file_pane::SortColumn;
    use emuterra_ui::transfer_queue::PaneSide;
    for column in [SortColumn::Name, SortColumn::Size, SortColumn::Date] {
        let mut app = an_app();
        a_scrolled_page(&mut app, 7);
        {
            let tab = app.files_tab_mut().expect("the tab");
            tab.local.sort_by(column);
            tab.local.sort_by(column);
            tab.local.scroll_to(9);
        }
        draw_one_frame(&mut app);
        let clicked = click_shown_row(&mut app, PaneSide::Local, 2);
        let tab = app.files_tab().expect("the tab");
        assert_eq!(
            tab.selection(PaneSide::Local),
            vec![clicked.clone()],
            "{column:?}"
        );
        let page = tab.page(
            Duration::ZERO,
            emuterra_ui::clock::ZoneOffset {
                seconds: 0,
                known: true,
            },
        );
        let at = page.local_cursor.expect("a ring");
        assert!(page.local[at].selected, "{column:?}: ring on the plate");
        assert_eq!(page.local[at].name, clicked, "{column:?}");
    }
}

/// A filter changes the visible list: the click still lands on the drawn row.
#[test]
fn a_click_with_a_filter_selects_the_drawn_row() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app();
    a_scrolled_page(&mut app, 0);
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_filter("-0");
        tab.local.scroll_to(4);
    }
    draw_one_frame(&mut app);
    let clicked = click_shown_row(&mut app, PaneSide::Local, 1);
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.selection(PaneSide::Local), vec![clicked]);
}

/// Wheel-scrolling alone does not move the cursor or the selection, and a
/// click after the scroll acts on the highlighted name (the
/// rename and delete targets are the selection).
#[test]
fn the_remote_targets_are_the_highlighted_names_after_a_scrolled_click() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app();
    a_scrolled_page(&mut app, 11);
    let clicked = click_shown_row(&mut app, PaneSide::Remote, 4);
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.selection(PaneSide::Remote), vec![clicked.clone()]);
    assert_eq!(
        tab.remote.cursor().map(|r| r.entry.name.clone()),
        Some(clicked)
    );
}

/// The keyboard after a scrolled click: `Down` moves the cursor to the next
/// drawn row and the plate follows it, so ring and plate never part.
#[test]
fn down_after_a_scrolled_click_keeps_ring_and_plate_together() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app();
    a_scrolled_page(&mut app, 9);
    let clicked = click_shown_row(&mut app, PaneSide::Local, 2);
    app.press(key(emuterra_termcore::KeyCode::Down));
    let tab = app.files_tab().expect("the tab");
    let names: Vec<String> = tab
        .local
        .rows()
        .iter()
        .map(|r| r.entry.name.clone())
        .collect();
    let at = names.iter().position(|n| *n == clicked).expect("clicked") + 1;
    let page = tab.page(
        Duration::ZERO,
        emuterra_ui::clock::ZoneOffset {
            seconds: 0,
            known: true,
        },
    );
    assert_eq!(page.local_cursor, Some(at));
    assert_eq!(tab.selection(PaneSide::Local), vec![names[at].clone()]);
}

/// An app whose Files page has `note.txt` under the cursor of the local pane.
fn an_app_on_a_local_file(dir: &std::path::Path) -> TerminalApp {
    std::fs::write(dir.join("note.txt"), b"x").expect("the file");
    let mut app = an_app();
    app.open_files_tab();
    let tab = app.files_tab_mut().expect("the tab");
    tab.local_path = dir.to_path_buf();
    tab.local
        .set_entries(vec![emuterra_ui::file_pane::Entry::file("note.txt")]);
    tab.local.move_cursor(0);
    tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
    tab.region = emuterra_ui::transfer_queue::FilesRegion::Local;
    app
}

#[test]
fn f7_in_the_local_pane_creates_a_local_folder() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_on_a_local_file(dir.path());
    app.press(key(emuterra_termcore::KeyCode::F(7)));
    assert!(app.file_ops_is_open(), "no panel: {:?}", app.note());
    app.file_ops_button(
        emuterra_ui::file_ops_dialog::CREATE,
        &the_rename_button("made"),
    );
    assert!(dir.path().join("made").is_dir(), "{:?}", app.note());
}

#[test]
fn alt_enter_shows_the_properties_of_a_local_file() {
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = an_app_on_a_local_file(dir.path());
    let mut enter = key(emuterra_termcore::KeyCode::Enter);
    enter.alt = true;
    app.press(enter);
    assert!(app.file_ops_is_open(), "no panel: {:?}", app.note());
}

#[test]
fn f4_opens_the_local_file_for_editing() {
    #[derive(Default)]
    struct Opened(std::sync::Mutex<Vec<std::path::PathBuf>>);
    impl emuterra_ui::urls::FileOpener for Opened {
        fn open_file(&self, path: &std::path::Path) -> Result<(), String> {
            self.0.lock().expect("the list").push(path.to_path_buf());
            Ok(())
        }
    }
    let dir = tempfile::tempdir().expect("a directory");
    let opened = Arc::new(Opened::default());
    let mut app = an_app_on_a_local_file(dir.path()).with_file_opener(opened.clone());
    app.press(key(emuterra_termcore::KeyCode::F(4)));
    assert_eq!(
        *opened.0.lock().expect("the list"),
        vec![dir.path().join("note.txt")]
    );
}

/// The question describes the two files it was raised about, wherever the
/// panes are browsed to afterwards.
#[test]
fn a_conflict_question_keeps_the_facts_of_its_own_files() {
    use emuterra_ui::file_pane::Entry;

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv".to_string();
        tab.remote
            .set_entries(vec![Entry::file("a.txt").with_size(10)]);
        tab.local_path = std::path::PathBuf::from("/home/you");
        tab.local
            .set_entries(vec![Entry::file("a.txt").with_size(2048)]);
        tab.local.move_cursor(0);
    }
    app.files_copy();
    {
        // Another folder, with other files of the same name.
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_path = "/elsewhere".to_string();
        tab.remote
            .set_entries(vec![Entry::file("a.txt").with_size(5000)]);
        tab.local_path = std::path::PathBuf::from("/tmp/other");
        tab.local
            .set_entries(vec![Entry::file("a.txt").with_size(1)]);
    }
    app.tick();
    let lines = app.modal_lines().join("\n");
    for size in [10, 2048] {
        let said = emuterra_ui::conflict_dialog::describe(Some(size), None);
        assert!(lines.contains(&said), "{said:?} is not in {lines:?}");
    }
}

/// A frame of the page formats the rows it shows, not the whole folders.
#[test]
fn a_frame_formats_only_the_rows_on_the_screen() {
    use emuterra_ui::file_pane::Entry;

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv".to_string();
        let entries: Vec<Entry> = (0..50_000)
            .map(|index| Entry::file(format!("file-{index}")).with_size(index))
            .collect();
        tab.remote.set_entries(entries.clone());
        tab.local.set_entries(entries);
    }
    let count = |app: &mut emuterra_ui::app::TerminalApp| {
        app.files_tab().expect("the tab").formatted_rows.get()
    };
    let before = count(&mut app);
    let _ = app.frame_parts_for((1200, 800), false, "00:00:00");
    let formatted = count(&mut app) - before;
    assert!(formatted > 0, "the rows on the screen are formatted");
    assert!(
        formatted < 500,
        "{formatted} rows were formatted for one frame"
    );
}
