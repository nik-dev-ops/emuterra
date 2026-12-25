use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
#[cfg(unix)]
use emuterra_ui::app::Action;
use emuterra_ui::app::{key_from, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit, SideTab};
use emuterra_ui::context_menu::ContextAction;
use emuterra_ui::macro_steps as steps;

#[cfg(unix)]
use crate::shell_ready;

const SIZE: (u32, u32) = (800, 600);

fn demo() -> Macro {
    Macro::with_steps("demo", vec![Step::Keys(b"ls\r".to_vec()), Step::Sleep(500)])
}

fn an_app(dir: &std::path::Path) -> TerminalApp {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let mut settings = emuterra_session::Settings::default();
    // The hosts sidebar's narrow-window auto-collapse is not what these tests
    // exercise: the window is 800x600, so the sidebar folds itself and the
    // macro rows are not drawn at all. The switch is off here, so the macro
    // list is where the test expects it.
    settings
        .set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_macro_dir(dir)
}

fn open_editor(dir: &std::path::Path, store: &MacroStore) -> TerminalApp {
    store.save(&demo()).expect("the macro is written");
    let mut app = an_app(dir);
    let map = app.refresh_hits(SIZE);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Macros))
        .expect("the Macros tab is on screen")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    let map = app.refresh_hits(SIZE);
    let row = map.macro_rows[0].band;
    assert!(app.on_button(
        emuterra_ui::mouse::Button::Right,
        (row.x + row.w / 2.0, row.y + row.h / 2.0)
    ));
    app.run_context_action(ContextAction::MacroEdit);
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!("macro-steps.title")
    );
    app
}

fn button(app: &mut TerminalApp, key: &str) {
    let ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, found)| found == key)
        .unwrap_or_else(|| panic!("no modal button {key}: {:?}", app.modal_buttons()))
        .0;
    app.modal_button_press(ordinal);
}

fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

fn named(key: winit::keyboard::NamedKey) -> Key {
    key_from(
        winit::keyboard::Key::Named(key),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// A key with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// A letter, as the field would receive it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Types into the modal's row `row`, replacing what was there.
fn type_into(app: &mut TerminalApp, row: usize, text: &str) {
    app.focus_modal_row(row);
    press(app, key(KeyCode::End, false, false));
    for _ in 0..60 {
        press(app, key(KeyCode::Backspace, false, false));
    }
    for character in text.chars() {
        press(app, typed(character));
    }
}

fn input_row(app: &TerminalApp, key: &str) -> usize {
    app.modal_rows()
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { key: k, .. } if k == key))
        .unwrap_or_else(|| panic!("no `{key}` field: {:?}", app.modal_rows()))
}

/// Opens the *Add step…* menu with Space and chooses one of its seven kinds.
fn choose_add(app: &mut TerminalApp, kind: &str) {
    let row = app
        .modal_rows()
        .iter()
        .position(|r| {
            matches!(r, emuterra_ui::modal::ModalRow::Select { key, .. } if key == steps::ADD_STEP)
        })
        .expect("the Add step menu");
    app.focus_modal_row(row);
    app.refresh_hits(SIZE);
    press(app, key(KeyCode::Char(' '), false, false));
    assert!(
        app.panel_select_popup_layout().is_some(),
        "the Add step menu opens the shared list"
    );
    let index = steps::ADD_STEP_KINDS
        .iter()
        .position(|k| *k == kind)
        .unwrap_or_else(|| panic!("`{kind}` is not in the Add step menu"));
    for _ in 0..=index {
        press(app, named(winit::keyboard::NamedKey::ArrowDown));
    }
    press(app, named(winit::keyboard::NamedKey::Enter));
}

#[test]
fn add_wait_is_mouse_reachable_in_english_and_keyboard_reachable_in_serbian() {
    let _language = crate::language::hold();

    let _english = _language.install(emuterra_session::i18n::Translator::for_language("en"));
    let english_dir = tempfile::tempdir().expect("English macro directory");
    let english_store = MacroStore::new(english_dir.path());
    let mut english = open_editor(english_dir.path(), &english_store);
    // The *Add step…* control is a hit target of the panel; a click opens the
    // shared list and a click on its Wait row adds the step.
    let row = english
        .modal_rows()
        .iter()
        .position(|r| {
            matches!(r, emuterra_ui::modal::ModalRow::Select { key, .. } if key == steps::ADD_STEP)
        })
        .expect("the Add step menu");
    let map = english.refresh_hits(SIZE);
    let control = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalSelect { row })
        .expect("the Add step menu has a hit target at 800x600")
        .band;
    assert!(
        control.x >= 0.0
            && control.y >= 0.0
            && control.x + control.w <= SIZE.0 as f32
            && control.y + control.h <= SIZE.1 as f32,
        "the target is within the 800x600 window: {control:?}"
    );
    assert_eq!(
        english.click_at(control.x + control.w / 2.0, control.y + control.h / 2.0),
        Hit::ModalSelect { row }
    );
    let list = english
        .panel_select_popup_layout()
        .expect("the click opened the shared list");
    let wait = list
        .options
        .iter()
        .position(|option| option.value == steps::ADD_WAIT)
        .expect("the list holds the wait kind");
    let (_, band) = list
        .rows
        .iter()
        .find(|(index, _)| *index == wait)
        .copied()
        .expect("the wait row is on the list");
    english.click_at(band.x + band.w / 2.0, band.y + band.h / 2.0);
    button(&mut english, steps::SAVE);
    assert_eq!(
        english_store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Sleep(1000),
            Step::Sleep(500)
        ],
        "mouse Add wait inserts the existing one-second Sleep step"
    );

    let _serbian = _language.install(emuterra_session::i18n::Translator::for_language("sr"));
    let serbian_dir = tempfile::tempdir().expect("Serbian macro directory");
    let serbian_store = MacroStore::new(serbian_dir.path());
    let mut serbian = open_editor(serbian_dir.path(), &serbian_store);
    // Focus begins on the list; Tab reaches the Add step menu; Space opens the
    // list, the arrows choose the translated Wait row and Enter adds it.
    press(&mut serbian, named(winit::keyboard::NamedKey::Tab));
    press(&mut serbian, key(KeyCode::Char(' '), false, false));
    assert!(
        serbian.panel_select_popup_layout().is_some(),
        "Space on the Add step menu opens the shared list"
    );
    for _ in 0..4 {
        press(&mut serbian, named(winit::keyboard::NamedKey::ArrowDown));
    }
    press(&mut serbian, named(winit::keyboard::NamedKey::Enter));
    button(&mut serbian, steps::SAVE);
    assert_eq!(
        serbian_store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Sleep(1000),
            Step::Sleep(500)
        ],
        "Tab, Space, arrows and Enter activate Add wait in the translated editor"
    );
}

#[test]
fn add_key_opens_the_dropdown_and_appends_the_selected_key() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    let mut app = open_editor(dir.path(), &store);
    choose_add(&mut app, steps::ADD_KEY);
    assert!(
        app.panel_select_popup_layout().is_some(),
        "the key kind opens the shared key dropdown"
    );
    press(&mut app, named(winit::keyboard::NamedKey::Enter));
    button(&mut app, steps::SAVE);
    assert_eq!(
        store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Keys(b"\r".to_vec()),
            Step::Sleep(500)
        ],
        "the selected Enter key is stored as its PTY bytes"
    );
}

#[test]
fn record_key_captures_the_next_chord_and_keeps_it_out_of_the_shell() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    let mut app = open_editor(dir.path(), &store);
    button(&mut app, steps::RECORD_KEY);
    press(&mut app, named(winit::keyboard::NamedKey::ArrowUp));
    button(&mut app, steps::SAVE);
    assert_eq!(
        store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Keys(b"\x1b[A".to_vec()),
            Step::Sleep(500)
        ],
        "the key chord is added and consumed by the editor"
    );
}

#[test]
fn add_paste_creates_a_bracketed_paste_row() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    let mut app = open_editor(dir.path(), &store);
    choose_add(&mut app, steps::ADD_PASTE);
    button(&mut app, steps::SAVE);
    let paste = [
        emuterra_termcore::PASTE_START.as_bytes(),
        b"",
        emuterra_termcore::PASTE_END.as_bytes(),
    ]
    .concat();
    assert_eq!(
        store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::Keys(paste),
            Step::Sleep(500)
        ]
    );
}

/// The editor writes the steps the **recorder** does not: a wait for a text,
/// a call of another macro and a folder.
///
/// The recorder writes the bytes, the gestures and the pauses — and the
/// playback knows three more steps. A person has to be able to author them,
/// or a macro that waits for a prompt cannot be written at all.
#[test]
fn the_editor_adds_a_wait_for_and_a_call_and_the_playback_resolves_them() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    store.save(&demo()).expect("the macro is written");
    store
        .save(&Macro::with_steps(
            "inner",
            vec![Step::Keys(b"inner\r".to_vec())],
        ))
        .expect("the called macro is written");

    let mut app = an_app(dir.path());
    app.refresh_macros();
    assert!(app.open_macro_steps(0), "the step editor opened");

    // A **wait for a text**: the text to wait for and the timeout.
    choose_add(&mut app, steps::ADD_WAIT_FOR);
    let row = input_row(&app, steps::TEXT_KEY);
    type_into(&mut app, row, "ready");
    let row = input_row(&app, steps::MS_KEY);
    type_into(&mut app, row, "3000");

    // A **call** of another macro: its name.
    choose_add(&mut app, steps::ADD_CALL);
    let row = input_row(&app, steps::TEXT_KEY);
    type_into(&mut app, row, "inner");

    button(&mut app, steps::SAVE);
    assert_eq!(
        store.load("demo").expect("saved macro").steps,
        vec![
            Step::Keys(b"ls\r".to_vec()),
            Step::WaitFor {
                text: "ready".into(),
                timeout_ms: Some(3000),
            },
            Step::Call("inner".to_string()),
            Step::Sleep(500),
        ],
        "the editor wrote the two steps"
    );

    // And the **playback** resolves them: the wait is a wait, and the call
    // runs the named macro's steps in the place the call stands.
    use emuterra_ui::macro_playback::{Action, Playback};
    let playback = Playback::load("demo", &store, &emuterra_session::Settings::default())
        .expect("the macro loads");
    assert_eq!(
        playback.actions(),
        vec![
            Action::Send(b"ls\r".to_vec()),
            Action::WaitFor {
                text: "ready".to_string(),
                timeout: std::time::Duration::from_millis(3000),
            },
            Action::Send(b"inner\r".to_vec()),
            Action::Sleep(std::time::Duration::from_millis(500)),
        ],
        "the playback resolved the wait and the call"
    );
}

#[test]
fn ime_commit_is_written_and_recorded_as_utf8() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    let mut app = an_app(dir.path());
    assert!(app.start_recording("ime"));
    app.on_window_event(winit::event::WindowEvent::Ime(winit::event::Ime::Commit(
        "č漢🙂".to_string(),
    )));
    assert!(app.stop_recording());
    assert_eq!(
        store.load("ime").expect("recorded macro").steps,
        vec![Step::Keys("č漢🙂".as_bytes().to_vec())]
    );
}

// Unix only: the test turns on application cursor mode with `printf` in the
// local shell, and the Windows default shell (cmd.exe) has no `printf`. The
// recorder path it checks is the same code on both platforms.
#[cfg(unix)]
#[test]
fn application_cursor_arrows_are_recorded_as_the_bytes_sent_to_the_pty() {
    let _language = crate::language::hold();
    let dir = tempfile::tempdir().expect("macro directory");
    let store = MacroStore::new(dir.path());
    let mut app = an_app(dir.path());
    shell_ready::wait_for_shell_ready("the local application-cursor shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });
    app.apply(Action::Write(b"printf '\\033[?1h'\r".to_vec()));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let arrow = loop {
        app.tick();
        if let Some(Action::Write(bytes)) = app.press(named(winit::keyboard::NamedKey::ArrowUp)) {
            if bytes == b"\x1bOA" {
                break bytes;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "application cursor mode did not reach the terminal"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert!(app.start_recording("application-arrow"));
    app.apply(Action::Write(arrow));
    assert!(app.stop_recording());
    assert_eq!(
        store
            .load("application-arrow")
            .expect("recorded macro")
            .steps,
        vec![Step::Keys(b"\x1bOA".to_vec())]
    );
}
