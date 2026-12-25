//! The **transfer confirmation** in the window (Files second pass, part 3):
//! F5 and F6 ask first, the answer starts the transfer, *Don't ask again*
//! turns the question off, and a move deletes its originals only after the
//! copy is done.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::file_pane::Entry;
use emuterra_ui::transfer_confirm as tc;

fn an_app() -> TerminalApp {
    let s = emuterra_session::Settings::default();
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
    .with_tree(Vec::new(), "hosts".to_string())
}

/// A page with one local file `report.txt`, the remote side available.
fn a_page() -> TerminalApp {
    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.remote_available = true;
        tab.remote_path = "/srv/in".to_string();
        tab.local_path = std::path::PathBuf::from("/home/you");
        tab.local
            .set_entries(vec![Entry::file("report.txt").with_size(10)]);
        tab.local.move_cursor(0);
    }
    app
}

fn folder_field(app: &TerminalApp) -> Option<String> {
    app.modal_rows().iter().find_map(|row| match row {
        emuterra_ui::modal::ModalRow::Input { key, field, .. } if key == tc::FOLDER => {
            Some(field.value().to_string())
        }
        _ => None,
    })
}

fn press(app: &mut TerminalApp, key: &str) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|button| button.2 == key)
        .unwrap_or_else(|| panic!("no button {key}"))
        .0;
    app.modal_button_press(ordinal);
}

#[test]
fn f5_asks_first_with_the_other_panes_folder_and_queues_nothing_until_the_answer() {
    let mut app = a_page();
    app.files_copy();
    assert!(app.modal_is_open(), "the confirmation is up");
    assert_eq!(folder_field(&app).as_deref(), Some("/srv/in"));
    assert!(
        app.files_tab().expect("the tab").queue.rows().is_empty(),
        "nothing is queued before the answer"
    );
    assert!(
        app.modal_buttons().iter().any(|button| button.2 == tc::GO),
        "the primary button is there"
    );
}

#[test]
fn cancel_queues_nothing_and_go_queues_the_row() {
    let mut app = a_page();
    app.files_copy();
    press(&mut app, tc::CANCEL);
    assert!(!app.modal_is_open());
    assert!(app.files_tab().expect("the tab").queue.rows().is_empty());

    app.files_copy();
    press(&mut app, tc::GO);
    assert!(!app.modal_is_open(), "the answer closes the form");
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.queue.rows().len(), 1, "one transfer was queued");
    assert_eq!(tab.queue.rows()[0].name, "report.txt");
}

#[test]
fn dont_ask_again_turns_the_question_off() {
    // The setting is written to a file: a throwaway one of this test's own.
    let dir = tempfile::tempdir().expect("a directory");
    let mut app = a_page().with_settings_path(dir.path().join("settings.toml"));
    app.files_copy();
    // The check box is a value of the form; the answer carries it.
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|button| button.2 == tc::GO)
        .expect("go")
        .0;
    app.modal_set_choice(tc::DONT_ASK, true);
    app.modal_button_press(ordinal);
    assert!(
        !app.setting_is_on("sftp.confirm_transfer"),
        "the setting is off now"
    );
    // The next F5 queues at once.
    app.files_copy();
    assert!(!app.modal_is_open(), "no form the second time");
}

#[test]
fn f6_across_the_panes_warns_that_the_originals_are_deleted() {
    let mut app = a_page();
    app.files_move();
    assert!(app.modal_is_open(), "the move asks");
    let warns = app.modal_rows().iter().any(|row| {
        matches!(row, emuterra_ui::modal::ModalRow::Text(text)
            if text == &emuterra_session::tr!("transfer-confirm.move-warning"))
    });
    assert!(warns, "the warning bar says the originals are deleted");
}

#[test]
fn move_up_and_down_need_a_waiting_transfer_and_say_so() {
    let mut app = a_page();
    app.files_button(emuterra_ui::transfer_queue::MOVE_UP);
    assert_eq!(
        app.note(),
        emuterra_session::tr!("transfer-queue.move-only-waiting"),
        "nothing chosen: the button says why it did nothing"
    );
    assert!(
        emuterra_ui::chrome::FILES_QUEUE_BUTTONS.contains(&emuterra_ui::transfer_queue::MOVE_DOWN)
    );
}
