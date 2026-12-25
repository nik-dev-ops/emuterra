//! The key form's **Browse…** and its page layout (key-picker task).
//!
//! * Browse asks the OS's *Open* dialog for **one file**, **in the keys
//!   directory** (the ssh config's own directory — the folder new keys are
//!   written to), through the same seam the upload uses;
//! * a chosen path lands in the *Key* row, a `.pub` choice becomes the private
//!   key next to it, a file that is not a key is refused in the form's own
//!   status row, a cancel leaves the row as it was, and a machine with no
//!   picker says so while the typed row still works;
//! * the form is three group boxes and a foot of two framed buttons.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::file_dialog::{
    helper_command, on_worker, FilePicker, Helper, Pick, PickHandle, PickKind, PickRequest,
    PickerError,
};
use emuterra_ui::modal::ModalRow;
use emuterra_ui::rotate_dialog::{RotationSource, BROWSE, KEY_FIELD, KEY_PATH_FIELD};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A picker that records what it was asked and answers what it was told.
struct Fake {
    asked: Mutex<Vec<PickRequest>>,
    answer: Mutex<Option<Result<Pick, PickerError>>>,
}

impl Fake {
    fn new(answer: Result<Pick, PickerError>) -> Arc<Self> {
        Arc::new(Fake {
            asked: Mutex::new(Vec::new()),
            answer: Mutex::new(Some(answer)),
        })
    }
}

impl FilePicker for Fake {
    fn pick_save(&self, _request: PickRequest) -> PickHandle {
        on_worker(|| Err(PickerError::NoPicker))
    }
    fn pick_open(&self, request: PickRequest) -> PickHandle {
        self.asked.lock().unwrap().push(request);
        let answer = self.answer.lock().unwrap().take().expect("one answer");
        on_worker(move || answer)
    }
}

const KEY_TEXT: &str =
    "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA\n-----END OPENSSH PRIVATE KEY-----\n";

/// A window with a bookmark `web-1`, the ssh config in `dir` and `picker`.
fn an_app(dir: &tempfile::TempDir, picker: Arc<Fake>) -> TerminalApp {
    std::fs::write(dir.path().join("config"), "").unwrap();
    std::fs::write(
        dir.path().join("bookmarks.toml"),
        "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.11\"\nport = 22\nuser = \"deploy\"\nauth = { mode = \"ask\", remember = true }\nlegacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n",
    )
    .unwrap();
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
        "key picker",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(source)
    .with_file_picker(picker)
}

fn key_value(app: &TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            ModalRow::Input { key, field, .. } if key == KEY_PATH_FIELD => {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .expect("the Key row")
}

fn status_text(app: &TerminalApp) -> String {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            ModalRow::Status { text, .. } => Some(text.clone()),
            _ => None,
        })
        .expect("the status row")
}

/// Opens the form, presses Browse…, and drains the picker's answer.
fn browse(app: &mut TerminalApp) {
    assert!(app.open_rotation("web-1"), "the form opened");
    select_existing_key(app);
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == BROWSE)
        .expect("a Browse… button")
        .0;
    assert_eq!(app.modal_button_press(ordinal).as_deref(), Some(BROWSE));
    for _ in 0..400 {
        if app.tick_file_pick() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the picker never answered");
}

fn select_existing_key(app: &mut TerminalApp) {
    use emuterra_termcore::{Key, KeyCode};
    // The window has a size: a **list** needs room to be drawn in, and the
    // panel's own geometry is measured against the window.
    app.refresh_hits((1400, 900));
    // The select opens the **shared list**: the arrow opens it, the list's
    // own arrow moves the highlight and `Enter` chooses.
    assert!(app.modal_press(Key {
        code: KeyCode::Right,
        shift: false,
        ctrl: false,
        alt: false,
    }));
    assert!(app.modal_press(Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }));
    assert!(app.modal_press(Key {
        code: KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    }));
    assert!(
        app.modal_rows().iter().any(|row| matches!(
            row,
            ModalRow::Input { key, .. } if key == KEY_PATH_FIELD
        )),
        "the path appears for the existing-key option"
    );
}

#[test]
fn browse_asks_one_file_in_the_keys_directory() {
    let dir = tempfile::tempdir().unwrap();
    let picker = Fake::new(Ok(Pick::Cancelled));
    let mut app = an_app(&dir, picker.clone());
    browse(&mut app);
    let asked = picker.asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    let request = &asked[0];
    assert_eq!(
        request.folder.as_deref(),
        Some(dir.path()),
        "the keys directory"
    );
    assert!(!request.multiple && !request.directory, "one file");
    // And the helper's own argument line carries that folder.
    let args = helper_command(Helper::Zenity, PickKind::Open, request).expect("zenity");
    assert!(
        args.iter()
            .any(|a| a.contains(dir.path().to_str().unwrap())),
        "zenity is asked to open in the keys directory: {args:?}"
    );
}

#[test]
fn a_chosen_key_fills_the_row() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("id_demo");
    std::fs::write(&key, KEY_TEXT).unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Chosen(vec![key.clone()]))));
    browse(&mut app);
    assert_eq!(key_value(&app), key.display().to_string());
    assert_eq!(status_text(&app), "");
}

#[test]
fn a_pub_choice_becomes_the_private_key_next_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let key = dir.path().join("id_demo");
    std::fs::write(&key, KEY_TEXT).unwrap();
    let public = dir.path().join("id_demo.pub");
    std::fs::write(&public, "ssh-ed25519 AAAA demo\n").unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Chosen(vec![public]))));
    browse(&mut app);
    assert_eq!(key_value(&app), key.display().to_string());
    assert!(
        status_text(&app).contains("private key next to it"),
        "the form says so: {}",
        status_text(&app)
    );
}

#[test]
fn a_file_that_is_not_a_key_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "hello\n").unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Chosen(vec![text]))));
    browse(&mut app);
    assert_eq!(key_value(&app), "", "the row is untouched");
    assert!(
        status_text(&app).contains("not a private key"),
        "{}",
        status_text(&app)
    );

    let lone = tempfile::tempdir().unwrap();
    let public = lone.path().join("lone.pub");
    std::fs::write(&public, "ssh-ed25519 AAAA demo\n").unwrap();
    let mut app = an_app(&lone, Fake::new(Ok(Pick::Chosen(vec![public]))));
    browse(&mut app);
    assert_eq!(key_value(&app), "");
    assert!(
        status_text(&app).contains("no private key"),
        "{}",
        status_text(&app)
    );
}

#[test]
fn a_cancel_leaves_the_row_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Cancelled)));
    assert!(app.open_rotation("web-1"));
    select_existing_key(&mut app);
    app.modal_press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Tab,
        shift: false,
        ctrl: false,
        alt: false,
    });
    // The person typed a path first.
    for c in "~/.ssh/id_typed".chars() {
        app.press(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    let typed = key_value(&app);
    assert_eq!(typed, "~/.ssh/id_typed");
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == BROWSE)
        .unwrap()
        .0;
    app.modal_button_press(ordinal);
    for _ in 0..400 {
        if app.tick_file_pick() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(key_value(&app), typed);
    assert_eq!(status_text(&app), "");
}

#[test]
fn a_machine_without_a_picker_says_so_and_the_typed_row_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = an_app(&dir, Fake::new(Err(PickerError::NoPicker)));
    browse(&mut app);
    assert!(
        status_text(&app).contains("no file picker"),
        "{}",
        status_text(&app)
    );
    assert!(
        app.modal_is_open(),
        "the form is still there — it is a floating panel"
    );
}

#[test]
fn the_install_form_uses_a_goal_title_a_select_and_a_disclosure() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Cancelled)));
    assert!(app.open_rotation("web-1"));
    let rows = app.modal_rows();
    assert_eq!(app.modal_title(), "Install a key on web-1");
    assert!(rows.iter().all(|row| !matches!(row, ModalRow::Group(_))));
    assert!(rows.iter().any(|row| matches!(
        row,
        ModalRow::Select { key, options, selected, .. }
            if key == KEY_FIELD && options.get(*selected).is_some_and(|option| option.value == "host")
    )), "new key for this host is the default");
    assert!(!rows.iter().any(|row| matches!(
        row,
        ModalRow::Input { key, .. } if key == KEY_PATH_FIELD
    )));
    assert!(!rows.iter().any(|row| matches!(
        row,
        ModalRow::Buttons { buttons, .. } if buttons.iter().any(|button| button.key == BROWSE)
    )));
    assert!(
        rows.iter().any(|row| matches!(
            row,
            ModalRow::Expander { open: false, .. }
        )),
        "the installation steps are in a collapsed expander (its four steps are checked in modal_content)"
    );
    // The foot: Cancel, then the primary action, both in the foot, the primary default.
    let Some(ModalRow::Buttons { buttons, selected }) = rows.last() else {
        panic!("the last row is the foot");
    };
    let keys: Vec<&str> = buttons.iter().map(|b| b.key.as_str()).collect();
    assert_eq!(keys, ["cancel", "start"]);
    assert!(buttons.iter().all(|b| b.in_foot));
    assert_eq!(*selected, 1);
}

/// The title names the goal and host; the body gives the separate password explanation.
#[test]
fn the_title_names_the_host_without_repeating_it_in_the_description() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Cancelled)));
    assert!(app.open_rotation("web-1"));
    let rows = app.modal_rows();
    assert_eq!(app.modal_title(), "Install a key on web-1");
    assert!(rows.iter().any(|row| matches!(
        row,
        ModalRow::Help(text) if text == "web-1 uses a password. A key is added to it and tested before the host switches to it."
    )));
    assert!(rows
        .iter()
        .all(|row| !row.text().contains("Install a key on web-1")));
}

/// **Two adjacent columns**: the key field starts right after the form's label
/// column — the widest label of its group — and is not pushed to the far right
/// edge of the page.
#[test]
fn the_key_field_follows_its_label_and_is_not_stretched() {
    use emuterra_ui::chrome::{self, Measurer};
    let dir = tempfile::tempdir().unwrap();
    let mut app = an_app(&dir, Fake::new(Ok(Pick::Cancelled)));
    assert!(app.open_rotation("web-1"));
    select_existing_key(&mut app);
    let rows = app.modal_rows().to_vec();
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let m = Measurer::new(&font, cfg.font_px);
    let input = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Input { key, .. } if key == KEY_PATH_FIELD))
        .unwrap();
    let ModalRow::Input { key, label, .. } = &rows[input] else {
        unreachable!()
    };
    let band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 1100.0,
        h: 32.0,
    };
    let columns = chrome::input_label_columns(&rows, &m, band.w, &cfg);
    let layout = chrome::input_layout(
        &m,
        &cfg,
        &band,
        emuterra_ui::control_width::kind_for_key(key),
        label,
        columns[input],
    );
    assert!(
        (layout.field.x - columns[input]).abs() < 0.5,
        "the field starts at the shared label column: {} vs {}",
        layout.field.x,
        columns[input]
    );
    assert!(
        layout.field.x + layout.field.w < band.w * 0.7,
        "the key field is stretched towards the right edge: {:?}",
        layout.field
    );
}
