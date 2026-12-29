//! The **edit of a remote file** in the window.
//!
//! ## What is under test
//!
//! The **double click** of the Files tab's remote pane — the first reader of
//! `sftp.double_click_action` — and the *Edit* row that stands beside it.
//!
//! * `preview` — the **default** — says that the preview is **not built** in
//!   yet;
//! * `ask` — the double click **asks**;
//! * `download` — the double click **fetches** the file.
//!
//! ## What is **not** touched
//!
//! No host and no network: the remote pane is filled by hand, and the answers
//! that need a server are the ones the window gives **before** it asks the
//! worker.

use emuterra_session::Settings;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::RowAction;
use emuterra_ui::file_pane::{Entry, EntryKind};
use emuterra_ui::transfer_queue::QueueState;

/// An application with the real settings and the real font.
fn an_app(settings: Settings) -> TerminalApp {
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
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_settings(&settings)
}

/// An application with the Files tab open and **one** remote file in it.
fn an_app_with_a_remote_file(settings: Settings) -> TerminalApp {
    let mut app = an_app(settings);
    app.open_files_tab();
    let tab = app.files_tab_mut().expect("the Files tab");
    tab.remote_path = "/srv/log".to_string();
    tab.remote.set_entries(vec![Entry {
        name: "app.conf".to_string(),
        kind: EntryKind::File,
        size: 12,
        modified: None,
        owner: None,
        hidden: false,
        permissions: None,
    }]);
    app
}

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings.set(key, value).expect("the key is in the schema");
    settings
}

/// The **save-conflict** panel's default is the answer that keeps **both**
/// copies.
///
/// The panel has four answers: *Overwrite* and *Discard* carry the danger fill —
/// one throws the server's copy away, the other the person's — *Save as…* keeps
/// both, and *Cancel* writes nothing. The keyboard's `Enter` belongs to whoever
/// is reading the sentence, and a stray press must not be the one that loses a
/// copy. Before this, `selected` was **0**: *Overwrite*.
///
/// The claim is made on the **roles**, not on the keys: the module that owns the
/// keys is private to the window, and what a person can lose is a fact about the
/// role the painter draws with.
#[test]
fn the_save_conflict_panel_defaults_to_the_answer_that_keeps_both_copies() {
    use emuterra_ui::modal::ButtonRole;
    let mut app = an_app_with_a_remote_file(Settings::default());
    app.files_edit_conflict("/srv/log/app.conf".to_string());

    let (buttons, selected) = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons {
                buttons, selected, ..
            } => Some((buttons.clone(), *selected)),
            _ => None,
        })
        .expect("the conflict panel has a row of buttons");

    let roles = || buttons.iter().map(|b| b.role).collect::<Vec<ButtonRole>>();
    let default = &buttons[selected];
    assert!(
        !matches!(default.role, ButtonRole::Danger),
        "a destructive answer is never the default of a destructive question: {:?}",
        roles()
    );
    assert!(
        matches!(default.role, ButtonRole::Primary),
        "the default is the panel's own primary action — the answer that keeps \
         both copies — and not Cancel either: {:?}",
        roles()
    );
    // And the two answers that lose a copy are still there, still marked: the
    // fix moves the default, it does not hide the risk.
    let danger: Vec<usize> = (0..buttons.len())
        .filter(|i| matches!(buttons[*i].role, ButtonRole::Danger))
        .collect();
    assert_eq!(
        danger,
        vec![0, 2],
        "the two destructive answers keep the danger fill: {:?}",
        roles()
    );
    assert!(
        buttons
            .iter()
            .any(|b| b.key == emuterra_ui::file_ops_dialog::CANCEL),
        "Cancel stands: {:?}",
        buttons.iter().map(|b| b.key.as_str()).collect::<Vec<_>>()
    );
}

/// A click on every conflict choice must reach the edit panel handler instead
/// of merely closing the generic modal.
#[test]
fn mouse_conflict_choices_reach_the_edit_panel_handler() {
    use emuterra_ui::chrome::Hit;

    for ordinal in 0..3 {
        let mut app = an_app_with_a_remote_file(Settings::default());
        let before = app.note.clone();
        app.files_edit_conflict("/srv/log/app.conf".to_string());
        let map = app.refresh_hits(SIZE);
        let spot = map
            .modal_buttons
            .iter()
            .find(|spot| spot.hit == Hit::ModalButton(ordinal))
            .unwrap_or_else(|| panic!("conflict button {ordinal} has a hit target"));

        app.click_at(
            spot.band.x + spot.band.w * 0.5,
            spot.band.y + spot.band.h * 0.5,
        );

        assert!(
            !app.edit_panel_is_open(),
            "conflict button {ordinal} reached the edit handler"
        );
        assert_ne!(
            app.note, before,
            "conflict button {ordinal} attempted the worker request"
        );
    }
}

/// Enter answers each of the three conflict choices through the same modal
/// dispatcher as a pointer click.
#[test]
fn keyboard_conflict_choices_reach_the_edit_panel_handler() {
    use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};

    for (ordinal, direction) in [
        (0, NamedKey::ArrowLeft),
        (1, NamedKey::Enter),
        (2, NamedKey::ArrowRight),
    ] {
        let mut app = an_app_with_a_remote_file(Settings::default());
        let before = app.note.clone();
        app.files_edit_conflict("/srv/log/app.conf".to_string());
        assert!(app.modal_press(emuterra_ui::app::key_from(
            WinitKey::Named(NamedKey::Tab),
            ModifiersState::empty(),
        )));
        if direction != NamedKey::Enter {
            assert!(app.modal_press(emuterra_ui::app::key_from(
                WinitKey::Named(direction),
                ModifiersState::empty(),
            )));
        }
        assert!(app.modal_press(emuterra_ui::app::key_from(
            WinitKey::Named(NamedKey::Enter),
            ModifiersState::empty(),
        )));

        assert!(!app.edit_panel_is_open(), "keyboard choice {ordinal} ran");
        assert_ne!(
            app.note, before,
            "keyboard choice {ordinal} attempted the worker request"
        );
    }
}

/// With the default setting a double click on a text file starts the **edit**.
///
/// There is no server here, so the edit cannot start and the window says so.
#[test]
fn the_default_double_click_edits_a_text_file() {
    let mut clicked = an_app_with_a_remote_file(Settings::default());
    clicked.files_double_click(0);
    assert_eq!(clicked.note, emuterra_session::tr!("edit.no-remote"));
    assert!(!clicked.edit_panel_is_open(), "the default does not ask");
}

/// The double click **asks** when the setting says *ask*.
#[test]
fn the_double_click_asks_when_the_setting_says_ask() {
    let mut app = an_app_with_a_remote_file(settings_with("sftp.double_click_action", "ask"));
    app.files_double_click(0);
    assert!(
        app.edit_panel_is_open(),
        "the double click asked: {}",
        app.note
    );
}

/// The double click **fetches** the file when the setting says *download*.
///
/// There is no server here, so the fetch cannot happen — and the window says
/// so instead of pretending that it did.
#[test]
fn the_double_click_downloads_when_the_setting_says_download() {
    let mut app = an_app_with_a_remote_file(settings_with("sftp.double_click_action", "download"));
    app.files_double_click(0);
    assert!(
        !app.edit_panel_is_open(),
        "the double click did not ask: {}",
        app.note
    );
}

// ── The gestures of the Files page ─────────────────────

/// The window's size in the tests that read the page's geometry.
const SIZE: (u32, u32) = (1200, 800);

/// Gives the application its click map, exactly as `draw()` would.
fn draw_one_frame(app: &mut TerminalApp) {
    app.refresh_hits(SIZE);
}

/// The band of one of the page's rows, from the frame's own hit map.
fn row_band(
    app: &TerminalApp,
    side: emuterra_ui::transfer_queue::PaneSide,
    index: usize,
) -> emuterra_ui::chrome::Band {
    app.hit_map()
        .files_hits
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                emuterra_ui::chrome::Hit::FilesRow(whose, i) if whose == side && i == index
            )
        })
        .map(|spot| spot.band)
        .unwrap_or_else(|| panic!("the page has no row {index} of {side:?}"))
}

/// **A drag between the panes is a transfer**.
///
/// The plan is the **source** file and the **destination pane's current
/// folder**, and the plan is the one a drop from the desktop is planned
/// with — the name is sanitised and the path is one component.
#[test]
fn a_drag_between_the_panes_is_a_transfer() {
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![Entry::file("one.txt")]);
        tab.remote_path = "/srv/log".to_string();
    }
    draw_one_frame(&mut app);

    // The press on the local pane's row starts the drag.
    let band = row_band(&app, emuterra_ui::transfer_queue::PaneSide::Local, 0);
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);

    // The pointer moves over the **remote** pane, and the release there is
    // the transfer.
    let layout = app.files_page_layout().expect("the page's layout");
    let over = (
        layout.remote.x + layout.remote.w * 0.5,
        layout.remote.y + layout.remote.h * 0.5,
    );
    app.on_pointer_moved(over.0, over.1);
    assert!(app.files_drag_release(), "the release is the transfer");

    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.queue.rows().len(),
        1,
        "the queue holds the transfer: {:?}",
        tab.queue.rows()
    );
    assert_eq!(tab.queue.rows()[0].name, "one.txt", "and it is the file");
    let planned = app.sftp_planned_transfers();
    assert_eq!(
        planned.len(),
        1,
        "and the plan is the transfer: {planned:?}"
    );
    assert!(
        planned[0].destination.starts_with("/srv/log/"),
        "the destination is the **remote** pane's folder: {planned:?}"
    );
}

/// The window's own events, as winit delivers them during a drag.
fn pointer_to(app: &mut TerminalApp, at: (f32, f32)) {
    app.on_window_event(winit::event::WindowEvent::CursorMoved {
        device_id: winit::event::DeviceId::dummy(),
        position: winit::dpi::PhysicalPosition::new(f64::from(at.0), f64::from(at.1)),
    });
    draw_one_frame(app);
}

fn left(app: &mut TerminalApp, state: winit::event::ElementState) {
    app.on_window_event(winit::event::WindowEvent::MouseInput {
        device_id: winit::event::DeviceId::dummy(),
        state,
        button: winit::event::MouseButton::Left,
    });
    draw_one_frame(app);
}

/// **The real gesture**: the events winit delivers — move, press, several
/// moves, release — and not the helpers the tests above call.
#[test]
fn the_real_drag_gesture_uploads_and_downloads() {
    use emuterra_ui::transfer_queue::PaneSide;
    // `.` is the remote pane's own word for the server's home — the folder a
    // session opens in when the shell does not report its directory: F5
    // copies there, so the drag must too.
    for remote_path in ["/srv/log", "."] {
        for (from, to) in [
            (PaneSide::Local, PaneSide::Remote),
            (PaneSide::Remote, PaneSide::Local),
        ] {
            let mut app = an_app(Settings::default());
            app.open_files_tab();
            {
                let tab = app.files_tab_mut().expect("the tab");
                tab.local.set_entries(vec![Entry::file("one.txt")]);
                tab.remote.set_entries(vec![Entry::file("app.conf")]);
                tab.remote_path = remote_path.to_string();
            }
            draw_one_frame(&mut app);
            let band = row_band(&app, from, 0);
            let start = (band.x + band.w * 0.5, band.y + band.h * 0.5);
            pointer_to(&mut app, start);
            left(&mut app, winit::event::ElementState::Pressed);
            let layout = app.files_page_layout().expect("the page's layout");
            let target = match to {
                PaneSide::Local => layout.local,
                PaneSide::Remote => layout.remote,
            };
            let end = (target.x + target.w * 0.5, target.y + target.h * 0.5);
            for step in 1..=8 {
                let t = step as f32 / 8.0;
                pointer_to(
                    &mut app,
                    (
                        start.0 + (end.0 - start.0) * t,
                        start.1 + (end.1 - start.1) * t,
                    ),
                );
            }
            assert_eq!(
                app.files_drag_target(),
                Some(to),
                "{from:?} -> {to:?}: the target pane is marked during the drag"
            );
            left(&mut app, winit::event::ElementState::Released);
            let planned = app.sftp_planned_transfers();
            assert_eq!(
            planned.len(),
            1,
            "{remote_path} {from:?} -> {to:?}: the release planned the transfer: {planned:?} note={}",
            app.note
        );
        }
    }
}

/// The middle of a band.
fn mid(band: emuterra_ui::chrome::Band) -> (f32, f32) {
    (band.x + band.w * 0.5, band.y + band.h * 0.5)
}

/// Press at `start`, move in steps to `end` (refreshing the hit map like the
/// frames do), and answer before the release.
fn press_and_move(app: &mut TerminalApp, start: (f32, f32), end: (f32, f32)) {
    pointer_to(app, start);
    left(app, winit::event::ElementState::Pressed);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        pointer_to(
            app,
            (
                start.0 + (end.0 - start.0) * t,
                start.1 + (end.1 - start.1) * t,
            ),
        );
    }
}

/// A **multi-selection** is dragged whole: the plain press on one of its rows
/// keeps it, and every selected file is planned.
#[test]
fn a_drag_of_a_multi_selection_carries_every_selected_row() {
    use emuterra_ui::file_pane::SelectMode;
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![
            Entry::file("a.txt"),
            Entry::file("b.txt"),
            Entry::file("c.txt"),
        ]);
        tab.remote_path = "/srv/log".to_string();
        tab.local.select_at(0, SelectMode::Plain);
        tab.local.select_at(2, SelectMode::Toggle);
    }
    draw_one_frame(&mut app);
    let start = mid(row_band(&app, PaneSide::Local, 2));
    let layout = app.files_page_layout().expect("the layout");
    press_and_move(&mut app, start, mid(layout.remote));
    assert_eq!(
        app.pointer_shape(),
        emuterra_ui::splitter::PointerIcon::Grabbing,
        "the pointer wears the hand while a row is dragged"
    );
    left(&mut app, winit::event::ElementState::Released);
    let mut names: Vec<String> = app
        .sftp_planned_transfers()
        .iter()
        .map(|transfer| transfer.destination.clone())
        .collect();
    names.sort();
    assert_eq!(names, vec!["/srv/log/a.txt", "/srv/log/c.txt"]);
}

/// A press on a row of a multi-selection that does **not** become a drag is
/// a plain click: the selection narrows to that row.
#[test]
fn a_click_on_a_row_of_a_multi_selection_narrows_it() {
    use emuterra_ui::file_pane::SelectMode;
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local
            .set_entries(vec![Entry::file("a.txt"), Entry::file("b.txt")]);
        tab.local.select_at(0, SelectMode::Plain);
        tab.local.select_at(1, SelectMode::Toggle);
    }
    draw_one_frame(&mut app);
    let at = mid(row_band(&app, PaneSide::Local, 1));
    pointer_to(&mut app, at);
    left(&mut app, winit::event::ElementState::Pressed);
    left(&mut app, winit::event::ElementState::Released);
    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.local.selection_len(),
        1,
        "the click narrowed the selection"
    );
    assert!(
        app.sftp_planned_transfers().is_empty(),
        "and queued nothing"
    );
}

/// Dropped on a **folder row** of the other pane, the files land in that
/// folder — and the row is the one the drag marks.
#[test]
fn a_drop_on_a_folder_row_lands_in_that_folder() {
    use emuterra_ui::transfer_queue::PaneSide;
    for (from, to) in [
        (PaneSide::Local, PaneSide::Remote),
        (PaneSide::Remote, PaneSide::Local),
    ] {
        let mut app = an_app(Settings::default());
        app.open_files_tab();
        {
            let tab = app.files_tab_mut().expect("the tab");
            tab.local_path = std::path::PathBuf::from("/home/demo");
            tab.local
                .set_entries(vec![Entry::dir("inbox"), Entry::file("one.txt")]);
            tab.remote
                .set_entries(vec![Entry::dir("incoming"), Entry::file("app.conf")]);
            tab.remote_path = "/srv/log".to_string();
        }
        draw_one_frame(&mut app);
        // Row 1 is the file on each side; row 0 the folder.
        let start = mid(row_band(&app, from, 1));
        let end = mid(row_band(&app, to, 0));
        press_and_move(&mut app, start, end);
        let folder = app.files_drag_target_folder();
        left(&mut app, winit::event::ElementState::Released);
        let planned = app.sftp_planned_transfers();
        assert_eq!(planned.len(), 1, "{from:?}: {planned:?} note={}", app.note);
        let destination = planned[0].destination.replace('\\', "/");
        match to {
            PaneSide::Remote => {
                assert_eq!(folder.as_deref(), Some("incoming"));
                assert_eq!(destination, "/srv/log/incoming/one.txt");
            }
            PaneSide::Local => {
                assert_eq!(folder.as_deref(), Some("inbox"));
                assert_eq!(destination, "/home/demo/inbox/app.conf");
            }
        }
    }
}

/// A name that is there already asks the **conflict question**, as `F5`
/// does — the drop goes through the same door.
#[test]
fn a_drop_onto_an_existing_name_asks_the_conflict_question() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app(settings_with("sftp.copy_mode", "prompt"));
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![Entry::file("one.txt")]);
        tab.remote.set_entries(vec![Entry::file("one.txt")]);
        tab.remote_path = "/srv/log".to_string();
    }
    draw_one_frame(&mut app);
    let start = mid(row_band(&app, PaneSide::Local, 0));
    let layout = app.files_page_layout().expect("the layout");
    press_and_move(&mut app, start, mid(layout.remote));
    left(&mut app, winit::event::ElementState::Released);
    let page = app.files_page_model().expect("the page");
    assert_eq!(
        page.questions.len(),
        1,
        "the row asks: {:?}",
        page.questions
    );
}

/// A planned row's id is never one a row still in the queue carries — after
/// a *Remove* the count of rows went down and the next plan reused the id of
/// the last row.
#[test]
fn a_new_plan_after_a_removal_does_not_reuse_a_live_row_id() {
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    let tab = app.files_tab_mut().expect("the tab");
    let plan = |name: &str| emuterra_ui::transfer_queue::PlannedTransfer {
        source: format!("/home/demo/{name}"),
        destination: format!("/srv/log/{name}"),
        is_folder: false,
        files: None,
    };
    let first = tab.enqueue_ids(vec![plan("a.txt"), plan("b.txt")]);
    assert!(tab.queue.remove(first[0]));
    let next = tab.enqueue_ids(vec![plan("c.txt")]);
    assert_ne!(next[0], first[1], "the new row has an id of its own");
    let ids: Vec<u64> = tab.queue.rows().iter().map(|row| row.id).collect();
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids.len(), 2);
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
}

/// A drag that ends **anywhere but** the other pane is not a transfer.
#[test]
fn a_drag_that_ends_in_the_same_pane_is_not_a_transfer() {
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![Entry::file("one.txt")]);
    }
    draw_one_frame(&mut app);

    let band = row_band(&app, emuterra_ui::transfer_queue::PaneSide::Local, 0);
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    // The pointer stays in the **local** pane.
    let layout = app.files_page_layout().expect("the page's layout");
    app.on_pointer_moved(
        layout.local.x + layout.local.w * 0.5,
        layout.local.y + layout.local.h * 0.5,
    );
    assert!(
        !app.files_drag_release(),
        "a drag that ends where it began is not a transfer"
    );
    assert!(
        app.files_tab().expect("the tab").queue.rows().is_empty(),
        "and nothing was queued"
    );
}

/// **The double click on the local pane opens the file** — the file is this
/// machine's own, so there is nothing to download and nothing to ask: the
/// operating system's own opener opens it.
#[test]
fn the_double_click_on_the_local_pane_opens_the_file() {
    use emuterra_ui::urls::FileOpener;
    use std::sync::{Arc, Mutex};

    let opened: Arc<Mutex<Vec<std::path::PathBuf>>> = Arc::new(Mutex::new(Vec::new()));

    struct RecordingOpener(Arc<Mutex<Vec<std::path::PathBuf>>>);
    impl FileOpener for RecordingOpener {
        fn open_file(&self, path: &std::path::Path) -> Result<(), String> {
            self.0.lock().expect("the lock").push(path.to_path_buf());
            Ok(())
        }
    }

    let mut app =
        an_app(Settings::default()).with_file_opener(Arc::new(RecordingOpener(opened.clone())));
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![Entry::file("one.txt")]);
    }

    app.files_double_click_local(0);

    let opened = opened.lock().expect("the lock");
    assert_eq!(opened.len(), 1, "the file was opened: {opened:?}");
    assert!(
        opened[0].to_string_lossy().ends_with("one.txt"),
        "and it is the file: {opened:?}"
    );
}

/// **The double click on a local folder goes into it** — the pane's folder
/// becomes that folder and its contents are listed (the local pane
/// must not be changeable only by typing a path).
#[test]
fn the_double_click_on_a_local_folder_goes_into_it() {
    let dir = tempfile::tempdir().expect("the directory");
    let inner = dir.path().join("download");
    std::fs::create_dir(&inner).expect("the folder");
    std::fs::write(inner.join("inside.txt"), b"x").expect("the file");

    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.local.set_entries(vec![Entry::dir("download")]);
    }

    app.files_double_click_local(0);
    // The folder is read on the local-files worker (CODE-A-9).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.files_tab().is_none_or(|tab| {
        !tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "inside.txt")
    }) {
        app.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "the inner listing never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let tab = app.files_tab_mut().expect("the tab");
    assert_eq!(tab.local_path, inner, "the pane went into the folder");
    assert!(
        tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "inside.txt"),
        "and lists what is in it"
    );
}

/// **The resume offer is read from the journal** and it
/// is **not** a queue row.
#[test]
fn the_resume_offer_is_read_from_the_journal_and_is_not_a_queue_row() {
    let dir = tempfile::tempdir().expect("the directory");
    let journal_path = dir.path().join("transfers.json");
    let mut journal = emuterra_ui::transfer_queue::Journal::new();
    journal.push(
        emuterra_ui::transfer_queue::JournalTask::new("id-1", "fixture", "root@192.0.2.10:22")
            .with_paths("/home/you/a.bin", "/srv/a.bin")
            .with_state(emuterra_ui::transfer_queue::JournalState::Running)
            .with_direction(emuterra_ui::transfer_queue::TransferDirection::ToLocal),
    );
    std::fs::write(
        &journal_path,
        emuterra_ui::transfer_queue::Journal::to_bytes(&journal).expect("the journal's bytes"),
    )
    .expect("the journal is written");

    let mut settings = Settings::default();
    settings
        .set(
            "transfer.journal_path",
            &journal_path.to_string_lossy().replace('\\', "/"),
        )
        .expect("the key is in the schema");

    let mut app = an_app(settings);
    app.open_files_tab();

    let page = app.files_page_model().expect("the page");
    assert_eq!(
        page.offer.len(),
        1,
        "the offer is on the bar: {:?}",
        page.offer
    );
    assert!(
        page.offer[0].contains("a.bin"),
        "and it names the file: {:?}",
        page.offer
    );
    assert!(
        page.queue.is_empty(),
        "and it is **not** a queue row: {:?}",
        page.queue
    );
}

/// A task of a host that no longer exists can be cancelled and cleared:
/// Cancel forgets the chosen one, and the trash forgets the rest.
#[test]
fn offers_of_a_host_that_is_gone_are_cancelled_and_cleared() {
    let dir = tempfile::tempdir().expect("the directory");
    let journal_path = dir.path().join("transfers.json");
    let mut journal = emuterra_ui::transfer_queue::Journal::new();
    for (id, file) in [("id-1", "a.bin"), ("id-2", "b.bin"), ("id-3", "c.bin")] {
        journal.push(
            emuterra_ui::transfer_queue::JournalTask::new(id, "gone-host", "gone-host")
                .with_paths(format!("/home/you/{file}"), format!("/srv/{file}"))
                .with_state(emuterra_ui::transfer_queue::JournalState::Paused)
                .with_direction(emuterra_ui::transfer_queue::TransferDirection::ToServer),
        );
    }
    std::fs::write(
        &journal_path,
        emuterra_ui::transfer_queue::Journal::to_bytes(&journal).expect("the journal's bytes"),
    )
    .expect("the journal is written");
    let mut settings = Settings::default();
    settings
        .set(
            "transfer.journal_path",
            &journal_path.to_string_lossy().replace('\\', "/"),
        )
        .expect("the key is in the schema");
    let mut app = an_app(settings);
    app.open_files_tab();
    assert_eq!(
        app.files_page_model().expect("the page").offer_tasks.len(),
        3
    );

    assert!(app.files_tab_mut().expect("the tab").select_resume_offer(0));
    app.files_button(emuterra_ui::transfer_queue::CANCEL);
    let page = app.files_page_model().expect("the page");
    assert_eq!(page.offer_tasks.len(), 2, "Cancel forgot the chosen task");

    app.files_button(emuterra_ui::transfer_queue::CANCEL_ALL);
    let page = app.files_page_model().expect("the page");
    assert!(page.offer_tasks.is_empty(), "the trash cleared the rest");
    let left = std::fs::read(&journal_path).expect("the journal");
    assert!(
        !String::from_utf8_lossy(&left).contains("gone-host"),
        "and the journal no longer names the host"
    );
}

/// The *Edit* row is a row of its own — and the setting has no "edit" value.
#[test]
fn the_edit_row_is_a_row_of_its_own() {
    let _app = an_app_with_a_remote_file(settings_with("sftp.double_click_action", "download"));
    // The **page**'s toolbar holds the *Edit* button: the panel's eleven
    // buttons became the page's eleven, and the *Edit* row is one of them.
    let keys: Vec<&'static str> = emuterra_ui::chrome::FILES_PAGE_TOOLS
        .iter()
        .map(|tool| tool.key())
        .filter(|key| !key.is_empty())
        .collect();
    assert!(
        keys.contains(&emuterra_ui::transfer_queue::EDIT),
        "the page holds the *Edit* row: {keys:?}"
    );
}

/// The drag between the panes **marks the destination** before the release.
///
/// A person who drags a row onto the other pane has to see where the file
/// would go **before** letting go of it: the destination pane is marked, and
/// the label beside the pointer is planned by the **same** plan the release
/// carries out — a label that says one thing and an action that does another
/// would be worse than no label at all.
#[test]
fn a_drag_over_the_other_pane_marks_the_destination() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local.set_entries(vec![Entry::file("one.txt")]);
        tab.remote_path = "/srv/log".to_string();
        tab.remote_alias = Some("demo".to_string());
    }
    draw_one_frame(&mut app);

    // The press on the local pane's row starts the drag.
    let band = row_band(&app, PaneSide::Local, 0);
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    assert_eq!(
        app.files_drag_target(),
        None,
        "a drag that has not moved yet has no destination"
    );

    // The pointer moves over the **remote** pane: that pane is the
    // destination, and the label says where the file would land.
    let layout = app.files_page_layout().expect("the page's layout");
    app.on_pointer_moved(
        layout.remote.x + layout.remote.w * 0.5,
        layout.remote.y + layout.remote.h * 0.5,
    );
    assert_eq!(
        app.files_drag_target(),
        Some(PaneSide::Remote),
        "the destination is the pane the pointer is over"
    );
    let preview = app
        .files_drag_preview()
        .expect("the drag says where the file would go");
    assert!(
        preview.contains("/srv/log"),
        "the label names the destination folder: {preview}"
    );
    assert!(
        preview.contains("demo"),
        "the label names the host as well: {preview}"
    );
}

/// The **reverse** drag — a row of the remote pane onto the local one — is
/// marked the same way, and its label names the **local** folder.
#[test]
fn a_drag_over_the_local_pane_marks_the_local_pane() {
    use emuterra_ui::transfer_queue::PaneSide;
    let mut app = an_app(Settings::default());
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_path = "/srv/log".to_string();
        tab.remote.set_entries(vec![Entry::file("app.conf")]);
        tab.local_path = std::path::PathBuf::from("C:/Temp/emuterra-test");
    }
    draw_one_frame(&mut app);

    let band = row_band(&app, PaneSide::Remote, 0);
    app.click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    let layout = app.files_page_layout().expect("the page's layout");
    app.on_pointer_moved(
        layout.local.x + layout.local.w * 0.5,
        layout.local.y + layout.local.h * 0.5,
    );
    assert_eq!(
        app.files_drag_target(),
        Some(PaneSide::Local),
        "the destination is the pane the pointer is over"
    );
    let preview = app
        .files_drag_preview()
        .expect("the drag says where the file would go");
    assert!(
        preview.contains("emuterra-test"),
        "the label names the local folder the file comes into: {preview}"
    );
}

/// An edit goes to the host of the pane it was asked from, whichever host was
/// edited on first.
#[test]
fn an_edit_reaches_the_host_of_its_own_pane() {
    use crate::two_hosts::{a_window, an_editor, files_row, wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let beta = Host::serve("beta", &["a.conf"]);
    let mut settings = Settings::default();
    let editor = an_editor(temp.path());
    settings
        .set("sftp.editor", &editor.to_string_lossy())
        .expect("the key");
    settings.set("sftp.edit_poll_ms", "200").expect("the key");
    let mut app = a_window(settings, &temp.path().join("cache"));

    alpha.connect(&mut app);
    let row = files_row(&mut app, "alpha", "a.conf");
    app.files_double_click(row);
    wait_until(&mut app, "the first edit did not reach alpha", |_| {
        alpha.read("a.conf").contains("edited")
    });
    let after_the_first = alpha.read("a.conf");

    beta.connect(&mut app);
    let row = files_row(&mut app, "beta", "a.conf");
    app.files_double_click(row);
    wait_until(&mut app, "the second edit did not finish", |_| {
        beta.read("a.conf").contains("edited") || alpha.read("a.conf") != after_the_first
    });
    assert_eq!(alpha.read("a.conf"), after_the_first, "alpha was written");
    assert!(
        beta.read("a.conf").starts_with("beta"),
        "beta: its own file"
    );
    assert!(beta.read("a.conf").contains("edited"));
}

/// Closing the pane ends its edit: the last change still reaches the server.
#[test]
fn closing_the_pane_saves_its_edit_once_more() {
    use crate::two_hosts::{a_window, an_editor, files_row, wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let mut settings = Settings::default();
    let editor = an_editor(temp.path());
    settings
        .set("sftp.editor", &editor.to_string_lossy())
        .expect("the key");
    // Longer than the test: only the end of the edit can save.
    settings.set("sftp.edit_poll_ms", "60000").expect("the key");
    let mut app = a_window(settings, &temp.path().join("cache"));

    alpha.connect(&mut app);
    let pane = app.active_pane_index().expect("the session's pane");
    let row = files_row(&mut app, "alpha", "a.conf");
    app.files_double_click(row);
    wait_until(&mut app, "the editor did not get the copy", |app| {
        app.note().contains("private copy")
    });
    wait_until(&mut app, "the editor did not save", |_| {
        std::fs::read_dir(temp.path().join("cache")).is_ok_and(|mut copies| {
            copies.any(|dir| {
                std::fs::read_to_string(dir.expect("entry").path().join("a.conf"))
                    .is_ok_and(|text| text.contains("edited"))
            })
        })
    });
    app.close_pane(pane);
    wait_until(&mut app, "the change did not reach the server", |_| {
        alpha.read("a.conf").contains("edited")
    });
}

/// A double click that downloads never replaces a local file unasked, and the
/// finished file is in the local pane.
#[test]
fn a_double_click_download_asks_before_replacing_a_local_file() {
    use crate::two_hosts::{a_window, files_row, wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let local = temp.path().join("local");
    std::fs::create_dir_all(&local).expect("local");
    std::fs::write(local.join("dump.bin"), b"mine").expect("the local file");
    let alpha = Host::serve("alpha", &["dump.bin", "other.bin"]);
    let settings = settings_with("sftp.double_click_action", "download");
    let mut app = a_window(settings, &temp.path().join("cache"));

    alpha.connect(&mut app);
    let row = files_row(&mut app, "alpha", "dump.bin");
    app.files_tab_mut().expect("the page").local_path = local.clone();
    app.files_double_click(row);
    wait_until(&mut app, "no question and no answer", |app| {
        app.modal_is_open() || std::fs::read(local.join("dump.bin")).is_ok_and(|b| b != b"mine")
    });
    assert_eq!(
        std::fs::read(local.join("dump.bin")).expect("the local file"),
        b"mine",
        "replaced without an answer"
    );

    app.close_modal();
    let row = files_row(&mut app, "alpha", "other.bin");
    app.files_double_click(row);
    wait_until(
        &mut app,
        "the download did not land in the local pane",
        |app| {
            app.files_tab_mut().is_some_and(|tab| {
                tab.local
                    .rows()
                    .iter()
                    .any(|row| row.entry.name == "other.bin")
            })
        },
    );
    assert!(
        !app.note().contains("being fetched"),
        "still said: {:?}",
        app.note()
    );
}

/// A window for the retry tests: its own journal, no conflict questions.
fn retry_window(scratch: &std::path::Path) -> TerminalApp {
    let mut settings = Settings::default();
    for (key, value) in [
        ("sftp.copy_mode", "overwrite".to_string()),
        ("transfer.verify", "length".to_string()),
        (
            "transfer.journal_path",
            scratch
                .join("transfers.json")
                .to_string_lossy()
                .into_owned(),
        ),
    ] {
        settings.set(key, &value).expect("the key");
    }
    crate::two_hosts::a_window(settings, &scratch.join("cache"))
}

/// The row of the upload of `source` in `state`, once it is there.
fn row_of(app: &mut TerminalApp, source: &std::path::Path, state: QueueState) -> u64 {
    let source = source.to_string_lossy().into_owned();
    let find = move |app: &mut TerminalApp| {
        app.files_tab_mut().and_then(|tab| {
            tab.queue
                .rows()
                .iter()
                .find(|row| {
                    row.state == state
                        && row
                            .details
                            .as_ref()
                            .is_some_and(|details| details.source == source)
                })
                .map(|row| row.id)
        })
    };
    crate::two_hosts::wait_until(app, "the row did not reach its state", |app| {
        find(app).is_some()
    });
    find(app).expect("the row")
}

/// *Retry* repeats the transfer on the host of its row, with that row's own
/// files, whichever session is showing and whatever was queued since.
#[test]
fn retry_goes_to_the_host_and_the_files_of_its_row() {
    use crate::two_hosts::Host;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let beta = Host::serve("beta", &[]);
    let local: Vec<_> = ["one", "two"]
        .iter()
        .map(|folder| {
            let path = temp.path().join(folder).join("app.conf");
            std::fs::create_dir_all(path.parent().expect("parent")).expect("folder");
            std::fs::write(&path, format!("{folder}\n")).expect("the file");
            path
        })
        .collect();
    // A file stands where each folder should be, so both uploads fail.
    for folder in ["one", "two"] {
        std::fs::write(alpha.file(folder), "in the way").expect("in the way");
        std::fs::create_dir(beta.file(folder)).expect("the folder");
    }
    let mut app = retry_window(temp.path());

    alpha.connect(&mut app);
    for (path, folder) in local.iter().zip(["one", "two"]) {
        assert!(
            app.enqueue_upload_for_test(&path.to_string_lossy(), &format!("/{folder}/app.conf"))
        );
    }
    let first = row_of(&mut app, &local[0], QueueState::Failed);
    row_of(&mut app, &local[1], QueueState::Failed);
    for folder in ["one", "two"] {
        std::fs::remove_file(alpha.file(folder)).expect("out of the way");
        std::fs::create_dir(alpha.file(folder)).expect("the folder");
    }

    beta.connect(&mut app);
    app.files_row_action(first, RowAction::Retry);
    crate::two_hosts::wait_until(&mut app, "the retry did not arrive", |_| {
        alpha.file("one/app.conf").is_file()
            || beta.file("one/app.conf").exists()
            || beta.file("two/app.conf").exists()
    });
    assert!(
        !beta.file("one/app.conf").exists(),
        "sent to the host on the screen"
    );
    assert_eq!(alpha.read("one/app.conf"), "one\n");
    assert!(!alpha.file("two/app.conf").exists(), "another row's files");
}

/// A row whose session has closed says so and sends nothing; the same host
/// connected again takes it over.
#[test]
fn retry_waits_for_a_session_of_its_own_host() {
    use crate::two_hosts::Host;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let beta = Host::serve("beta", &[]);
    let local = temp.path().join("app.conf");
    std::fs::write(&local, "mine\n").expect("the file");
    std::fs::write(alpha.file("sub"), "in the way").expect("in the way");
    std::fs::create_dir(beta.file("sub")).expect("the folder");
    let mut app = retry_window(temp.path());

    alpha.connect(&mut app);
    let pane = app.active_pane_index().expect("alpha's pane");
    assert!(app.enqueue_upload_for_test(&local.to_string_lossy(), "/sub/app.conf"));
    let row = row_of(&mut app, &local, QueueState::Failed);
    std::fs::remove_file(alpha.file("sub")).expect("out of the way");
    std::fs::create_dir(alpha.file("sub")).expect("the folder");
    beta.connect(&mut app);
    app.close_pane(pane);

    app.files_row_action(row, RowAction::Retry);
    let gone = emuterra_session::tr!("transfer-queue.retry-session-gone", "host" => "alpha");
    assert_eq!(app.note(), gone);
    let kept = app.files_tab_mut().and_then(|tab| {
        tab.queue
            .rows()
            .iter()
            .find(|kept| kept.id == row)
            .map(|kept| (kept.state, kept.note.clone()))
    });
    let (state, note) = kept.expect("the row stays");
    assert!(state.is_finished());
    assert_eq!(note, Some(gone));
    assert!(!beta.file("sub/app.conf").exists());

    alpha.connect(&mut app);
    beta.connect(&mut app);
    app.files_row_action(row, RowAction::Retry);
    crate::two_hosts::wait_until(&mut app, "the retry did not arrive", |_| {
        alpha.file("sub/app.conf").is_file() || beta.file("sub/app.conf").exists()
    });
    assert!(!beta.file("sub/app.conf").exists());
    assert_eq!(alpha.read("sub/app.conf"), "mine\n");
}

/// A row's own button acts on that row, whatever offer is chosen in the bar.
#[test]
fn a_row_button_is_not_taken_by_a_chosen_offer() {
    let temp = tempfile::tempdir().expect("temp");
    let mut app = retry_window(temp.path());
    app.open_files_tab();
    let tab = app.files_tab_mut().expect("the page");
    let row = tab.enqueue_ids(vec![emuterra_ui::transfer_queue::PlannedTransfer {
        source: "/a".to_string(),
        destination: "/b".to_string(),
        is_folder: false,
        files: None,
    }])[0];
    tab.queue.rows_mut()[0].state = QueueState::Paused;
    tab.offer_tasks = vec![emuterra_transfer::journal::JournalTask::new(
        "offered",
        "nowhere",
        "tester@127.0.0.1:9",
    )];
    assert!(tab.select_resume_offer(0));
    app.files_row_action(row, RowAction::Resume);
    let state = app.files_tab_mut().expect("the page").queue.rows()[0].state;
    assert_eq!(state, QueueState::Queued);
}

/// The local pane shows `folder` with the cursor on `name`; F6 is pressed and
/// the question is up.
fn ask_to_move(app: &mut TerminalApp, folder: &std::path::Path, name: &str) {
    use emuterra_ui::transfer_queue::PaneSide;
    app.files_read_local(folder.to_path_buf());
    let wanted = name.to_string();
    let shown = folder.to_path_buf();
    crate::two_hosts::wait_until(app, "the local listing", |app| {
        app.files_tab_mut().is_some_and(|tab| {
            tab.local_path == shown && tab.local.rows().iter().any(|row| row.entry.name == wanted)
        })
    });
    let tab = app.files_tab_mut().expect("the page");
    let at = tab
        .local
        .rows()
        .iter()
        .position(|row| row.entry.name == name)
        .expect("the row");
    tab.local.move_cursor(i64::MIN / 2);
    tab.local.move_cursor(at as i64);
    tab.focus = PaneSide::Local;
    app.files_button(emuterra_ui::transfer_queue::MOVE);
    assert!(app.modal_is_open(), "the move asks: {:?}", app.note());
}

fn answer(app: &mut TerminalApp, key: &str) {
    let button = app
        .modal_buttons()
        .iter()
        .find(|button| button.2 == key)
        .map(|button| button.0)
        .unwrap_or_else(|| panic!("no button {key}: {:?}", app.modal_buttons()));
    app.modal_button_press(button);
}

/// Lets the window run for a while.
fn settle(app: &mut TerminalApp) {
    for _ in 0..50 {
        app.tick();
        app.collect_queue_events();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// A window on one host, the Files page open with its listing there.
fn move_window(
    scratch: &std::path::Path,
    copy_mode: &str,
    host: &crate::two_hosts::Host,
) -> TerminalApp {
    let mut settings = Settings::default();
    for (key, value) in [
        ("sftp.copy_mode", copy_mode.to_string()),
        (
            "transfer.journal_path",
            scratch
                .join("transfers.json")
                .to_string_lossy()
                .into_owned(),
        ),
    ] {
        settings.set(key, &value).expect("the key");
    }
    let mut app = crate::two_hosts::a_window(settings, &scratch.join("cache"));
    host.connect(&mut app);
    crate::two_hosts::files_row(&mut app, host.name, host.name);
    app
}

/// A folder of more files than the queue keeps finished rows for is moved
/// whole, and a second move beside it is followed too.
#[test]
fn a_large_folder_and_a_second_move_both_finish() {
    use crate::two_hosts::{wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let local = temp.path().join("local");
    let album = local.join("album");
    std::fs::create_dir_all(&album).expect("folder");
    for index in 0..150 {
        std::fs::write(album.join(format!("{index}.txt")), "x").expect("file");
    }
    std::fs::write(local.join("note.txt"), "note").expect("file");
    let mut app = move_window(temp.path(), "overwrite", &alpha);

    ask_to_move(&mut app, &local, "album");
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    ask_to_move(&mut app, &local, "note.txt");
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    let note = local.join("note.txt");
    wait_until(&mut app, "the originals stayed", |_| {
        !album.exists() && !note.exists()
    });
    assert_eq!(alpha.read("note.txt"), "note\n".trim_end());
    let arrived = std::fs::read_dir(alpha.file("album"))
        .expect("there")
        .count();
    assert_eq!(arrived, 150);
}

/// An entry the copy leaves out keeps the whole original, and is named.
#[test]
fn a_move_keeps_a_folder_it_could_not_copy_whole() {
    use crate::two_hosts::{wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let local = temp.path().join("local");
    let album = local.join("album");
    let elsewhere = temp.path().join("elsewhere");
    std::fs::create_dir_all(&album).expect("folder");
    std::fs::create_dir_all(&elsewhere).expect("folder");
    std::fs::write(album.join("a.txt"), "a").expect("file");
    let link = album.join("linked");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&elsewhere, &link).expect("a link");
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&elsewhere)
            .output()
            .expect("mklink");
        assert!(made.status.success(), "{made:?}");
    }
    let mut app = move_window(temp.path(), "overwrite", &alpha);

    ask_to_move(&mut app, &local, "album");
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    let shown = "linked was not copied";
    wait_until(&mut app, "nothing said about the link", |app| {
        app.note().contains(shown)
    });
    assert!(
        album.join("a.txt").is_file(),
        "part of the original is gone"
    );
    assert!(std::fs::symlink_metadata(&link).is_ok());
}

/// An older finished row of the same name, or a skipped file, never counts as
/// the move's own copy.
#[test]
fn a_move_follows_its_own_rows() {
    use crate::two_hosts::{wait_until, Host};
    use emuterra_ui::conflict_dialog::SKIP;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let local = temp.path().join("local");
    std::fs::create_dir_all(&local).expect("folder");
    let note = local.join("note.txt");
    std::fs::write(&note, "old").expect("file");
    let mut app = move_window(temp.path(), "prompt", &alpha);
    assert!(app.enqueue_upload_for_test(&note.to_string_lossy(), "/note.txt"));
    row_of(&mut app, &note, QueueState::Done);
    std::fs::write(&note, "new").expect("file");
    app.sftp_refresh();
    wait_until(&mut app, "the upload is not listed", |app| {
        app.files_tab_mut()
            .is_some_and(|tab| tab.destination_remote().holds("note.txt"))
    });

    ask_to_move(&mut app, &local, "note.txt");
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    // The conflict question waits, and the older row is done.
    settle(&mut app);
    assert!(note.is_file(), "removed before it was copied");
    answer(&mut app, SKIP);
    settle(&mut app);
    assert!(note.is_file(), "removed after Skip");
    assert_eq!(alpha.read("note.txt"), "old");
}

/// A question answered after its pane closed sends nothing to the other host.
#[test]
fn a_transfer_question_dies_with_its_pane() {
    use crate::two_hosts::{files_row, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let beta = Host::serve("beta", &[]);
    let local = temp.path().join("local");
    std::fs::create_dir_all(&local).expect("folder");
    std::fs::write(local.join("note.txt"), "mine").expect("file");
    let mut app = move_window(temp.path(), "overwrite", &alpha);
    let pane = app.active_pane_index().expect("alpha's pane");

    ask_to_move(&mut app, &local, "note.txt");
    beta.connect(&mut app);
    files_row(&mut app, "beta", "beta");
    app.close_pane(pane);
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    assert_eq!(
        app.note(),
        emuterra_session::tr!("transfer-confirm.session-gone")
    );
    settle(&mut app);
    assert!(!beta.file("note.txt").exists(), "sent to the other host");
    assert!(local.join("note.txt").is_file());
}

/// A move from the server removes the originals on that server.
#[test]
fn a_move_from_the_server_removes_the_originals_there() {
    use crate::two_hosts::{wait_until, Host};
    use emuterra_ui::transfer_queue::PaneSide;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["note.txt"]);
    let local = temp.path().join("local");
    std::fs::create_dir_all(&local).expect("folder");
    let mut app = move_window(temp.path(), "overwrite", &alpha);
    app.files_read_local(local.clone());
    let shown = local.clone();
    wait_until(&mut app, "the local listing", |app| {
        app.files_tab_mut()
            .is_some_and(|tab| tab.local_path == shown)
    });
    let row = crate::two_hosts::files_row(&mut app, "alpha", "note.txt");
    let tab = app.files_tab_mut().expect("the page");
    tab.remote.move_cursor(i64::MIN / 2);
    tab.remote.move_cursor(row as i64);
    tab.focus = PaneSide::Remote;
    app.files_button(emuterra_ui::transfer_queue::MOVE);
    answer(&mut app, emuterra_ui::transfer_confirm::GO);
    wait_until(&mut app, "the original stayed", |_| {
        !alpha.file("note.txt").exists()
    });
    assert_eq!(
        std::fs::read_to_string(local.join("note.txt")).expect("arrived"),
        "alpha\n"
    );
}

/// "Close the session" when the queue is done closes the session that did the
/// work, not the one on the screen.
#[test]
fn when_done_closes_the_session_that_did_the_work() {
    use crate::two_hosts::{wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &[]);
    let beta = Host::serve("beta", &[]);
    let local = temp.path().join("note.txt");
    std::fs::write(&local, "x").expect("file");
    let mut settings = Settings::default();
    for (key, value) in [
        ("transfer.when_done", "close_session".to_string()),
        (
            "transfer.journal_path",
            temp.path()
                .join("transfers.json")
                .to_string_lossy()
                .into_owned(),
        ),
    ] {
        settings.set(key, &value).expect("the key");
    }
    let mut app = crate::two_hosts::a_window(settings, &temp.path().join("cache"));
    alpha.connect(&mut app);
    let first = app
        .pane_id(app.active_pane_index().expect("pane"))
        .expect("id");
    assert!(app.enqueue_upload_for_test(&local.to_string_lossy(), "/note.txt"));
    // The queue is seen running before the person moves to the other tab.
    app.tick();
    beta.connect(&mut app);
    let second = app
        .pane_id(app.active_pane_index().expect("pane"))
        .expect("id");
    wait_until(&mut app, "no session was closed", |app| {
        let open: Vec<_> = (0..4).filter_map(|index| app.pane_id(index)).collect();
        !open.contains(&first) || !open.contains(&second)
    });
    let open: Vec<_> = (0..4).filter_map(|index| app.pane_id(index)).collect();
    assert!(
        open.contains(&second),
        "the session on the screen was closed"
    );
}

/// A dialog of the operating system that answers when the test says so.
#[derive(Default)]
struct HeldPicker(std::sync::Mutex<Option<std::sync::mpsc::Sender<std::path::PathBuf>>>);

impl HeldPicker {
    fn choose(&self, path: &std::path::Path) {
        let waiting = self.0.lock().expect("the dialog").take();
        let waiting = waiting.expect("a dialog is up");
        waiting.send(path.to_path_buf()).expect("the dialog waits");
    }

    fn ask(&self) -> emuterra_ui::file_dialog::PickHandle {
        let (answer, chosen) = std::sync::mpsc::channel::<std::path::PathBuf>();
        *self.0.lock().expect("the dialog") = Some(answer);
        emuterra_ui::file_dialog::on_worker(move || {
            Ok(chosen
                .recv()
                .map_or(emuterra_ui::file_dialog::Pick::Cancelled, |path| {
                    emuterra_ui::file_dialog::Pick::Chosen(vec![path])
                }))
        })
    }
}

impl emuterra_ui::file_dialog::FilePicker for HeldPicker {
    fn pick_save(
        &self,
        _request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        self.ask()
    }

    fn pick_open(
        &self,
        _request: emuterra_ui::file_dialog::PickRequest,
    ) -> emuterra_ui::file_dialog::PickHandle {
        self.ask()
    }
}

/// What the person chose in a dialog goes over the connection the dialog was
/// opened for, and nowhere when that pane has connected to another host.
#[test]
fn a_picker_answer_does_not_follow_a_pane_to_another_host() {
    use crate::two_hosts::{a_window, files_row, wait_until, Host};

    let temp = tempfile::tempdir().expect("temp");
    let folder = temp.path().join("up");
    std::fs::create_dir_all(&folder).expect("the folder");
    std::fs::write(folder.join("new.txt"), b"new").expect("the file");
    let alpha = Host::serve("alpha", &[]);
    let beta = Host::serve("beta", &[]);
    let gamma = Host::serve("gamma", &[]);
    let picker = std::sync::Arc::new(HeldPicker::default());
    let settings = settings_with("sftp.confirm_transfer", "false");
    let mut app = a_window(settings, &temp.path().join("cache")).with_file_picker(picker.clone());
    beta.connect(&mut app);
    alpha.connect(&mut app);
    files_row(&mut app, "alpha", "alpha");

    app.files_upload_folder_with_picker();
    app.active_session_mut()
        .expect("alpha's pane")
        .replace_connection(gamma.session())
        .expect("the pane connects again");
    picker.choose(&folder);
    wait_until(&mut app, "the answer was not taken", |app| {
        app.tick_file_pick() || app.note() == emuterra_session::tr!("sftp-picker.session-gone")
    });

    assert_eq!(
        app.note(),
        emuterra_session::tr!("sftp-picker.session-gone")
    );
    assert!(app.sftp_planned_transfers().is_empty());
    for host in [&alpha, &beta, &gamma] {
        assert!(!host.file("up").exists(), "{} was written", host.name);
    }
}

/// A conflict question asked over one connection is not answered over the
/// next one of the same pane.
#[test]
fn a_conflict_answer_does_not_follow_a_pane_that_connected_again() {
    use crate::two_hosts::{a_window, files_row, wait_until, Host};
    use emuterra_ui::file_pane::Entry;

    let temp = tempfile::tempdir().expect("temp");
    let local = temp.path().join("local");
    std::fs::create_dir_all(&local).expect("local");
    std::fs::write(local.join("a.conf"), b"mine").expect("the local file");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let gamma = Host::serve("gamma", &["a.conf"]);
    let settings = settings_with("sftp.confirm_transfer", "false");
    let mut app = a_window(settings, &temp.path().join("cache"));
    alpha.connect(&mut app);
    files_row(&mut app, "alpha", "a.conf");
    {
        let tab = app.files_tab_mut().expect("the page");
        tab.local_path = local.clone();
        tab.local
            .set_entries(vec![Entry::file("a.conf").with_size(4)]);
        tab.local.move_cursor(0);
    }
    app.files_copy();
    wait_until(&mut app, "no conflict question", |app| app.modal_is_open());

    app.active_session_mut()
        .expect("alpha's pane")
        .replace_connection(gamma.session())
        .expect("the pane connects again");
    let replace = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::conflict_dialog::REPLACE)
        .expect("the question has Replace")
        .0;
    app.modal_button_press(replace);

    assert_eq!(
        app.note(),
        emuterra_session::tr!("transfer-queue.session-gone")
    );
    let rows = app.files_tab().expect("the page").queue.rows();
    assert!(rows
        .iter()
        .all(|row| row.state == emuterra_ui::transfer_queue::QueueState::Cancelled));
    assert_eq!(gamma.read("a.conf"), "gamma\n");
    assert_eq!(alpha.read("a.conf"), "alpha\n");
}

/// A window with no folder for edit copies says so and writes none.
#[test]
fn an_edit_without_a_cache_is_refused_with_a_sentence() {
    use crate::two_hosts::{a_window, files_row, Host};

    let alpha = Host::serve("alpha", &["a.conf"]);
    let mut app = a_window(Settings::default(), std::path::Path::new(""));
    alpha.connect(&mut app);
    let row = files_row(&mut app, "alpha", "a.conf");
    app.files_double_click(row);
    assert_eq!(app.note(), emuterra_session::tr!("edit.no-cache"));
}
