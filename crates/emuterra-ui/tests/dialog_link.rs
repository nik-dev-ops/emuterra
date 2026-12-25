//! **The dialog link**.
//!
//! The owner (`TerminalApp`) keeps the open panel and the whole answer chain;
//! the dialog window is a view. These tests drive both ends of the link
//! without a window: the owner emits [`DialogRequest`]s and takes
//! [`DialogInput`]s, and every input must give the **same** answer as the same
//! gesture in the in-window sheet.

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::dialog_link::{DialogInput, DialogRequest, PointerKind};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalPurpose, ModalResult, ModalRow};

const SECRET: &str = "correct horse 7";

fn an_app(dialog_windows: bool) -> TerminalApp {
    let settings = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "dialog-link",
        emuterra_ui::session::Session::placeholder(80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    app.set_dialog_windows(dialog_windows);
    app
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn typed(text: &str) -> Vec<Key> {
    text.chars().map(|c| key(KeyCode::Char(c))).collect()
}

/// A password prompt: a masked field and two buttons, `Cancel` first.
fn a_password_prompt() -> Modal {
    Modal::new(
        "Password for 192.0.2.7",
        vec![
            ModalRow::Heading("Password".into()),
            ModalRow::Input {
                key: "password".into(),
                label: "Password".into(),
                field: Field::with_text("").masked(true),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("connect", "Connect"),
                ],
                selected: 0,
            },
        ],
    )
}

/// A confirmation: two buttons, the second is the default.
fn a_confirm() -> Modal {
    Modal::new(
        "Delete host",
        vec![
            ModalRow::Text("Delete lab-1?".into()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("no", "Keep"),
                    ModalButton::new("yes", "Delete"),
                ],
                selected: 1,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(9))
}

/// Everything a person (or a test) can see of the owner after a run.
fn state_of(app: &mut TerminalApp) -> String {
    format!(
        "results={:?} open={} title={} focus={} rows={:?}",
        app.take_modal_results(),
        app.modal_purpose().is_some(),
        if app.modal_purpose().is_some() {
            app.modal_title().to_string()
        } else {
            String::new()
        },
        app.modal_focus(),
        app.modal_rows(),
    )
}

/// The same keys, once as the in-window sheet gets them and once from the
/// dialog window.
fn same_outcome(open: impl Fn(&mut TerminalApp), keys: &[Key]) {
    let mut in_window = an_app(false);
    open(&mut in_window);
    for k in keys {
        in_window.window_press(*k);
    }
    let expected = state_of(&mut in_window);

    let mut dialog = an_app(true);
    open(&mut dialog);
    let _ = dialog.take_dialog_requests();
    for k in keys {
        dialog.apply_dialog_input(DialogInput::Key(*k));
    }
    assert_eq!(
        state_of(&mut dialog),
        expected,
        "a key from the dialog window must do what it does in the sheet"
    );
}

#[test]
fn opening_a_panel_emits_one_open_with_the_modal() {
    let mut app = an_app(true);
    app.open_prompt_modal(7, a_password_prompt());

    let requests = app.take_dialog_requests();

    assert_eq!(requests.len(), 1, "one request: {requests:?}");
    let DialogRequest::Open(view) = &requests[0] else {
        panic!("the request is an Open: {requests:?}");
    };
    assert_eq!(view.modal.title, "Password for 192.0.2.7");
    assert_eq!(view.title, "Password for 192.0.2.7");
    assert_eq!(
        view.modal.rows,
        app.modal_rows(),
        "the snapshot is the panel"
    );
    assert!(
        app.dialog_open(),
        "the owner knows a dialog window shows it"
    );
    assert!(
        app.take_dialog_requests().is_empty(),
        "a request is taken, not read: the second take is empty"
    );
}

#[test]
fn a_key_from_the_dialog_runs_the_same_outcome_as_in_window() {
    // A confirmation answered with Enter (the default button).
    same_outcome(
        |app| app.open_prompt_modal(9, a_confirm()),
        &[key(KeyCode::Enter)],
    );
    // A confirmation walked with Tab and refused with Esc.
    same_outcome(
        |app| app.open_prompt_modal(9, a_confirm()),
        &[key(KeyCode::Tab), key(KeyCode::Escape)],
    );
    // A password typed and submitted.
    let mut keys = typed(SECRET);
    keys.push(key(KeyCode::Enter));
    same_outcome(|app| app.open_prompt_modal(7, a_password_prompt()), &keys);
    // A password typed and abandoned.
    let mut keys = typed(SECRET);
    keys.push(key(KeyCode::Escape));
    same_outcome(|app| app.open_prompt_modal(7, a_password_prompt()), &keys);
    // The Connect form (the form with the most rows that needs no store):
    // walk it, type into a field, tick the disclosure, leave.
    let mut keys = vec![key(KeyCode::Tab), key(KeyCode::Tab)];
    keys.extend(typed("192.0.2.30"));
    keys.push(key(KeyCode::Escape));
    same_outcome(
        |app| {
            app.open_connect_dialog();
        },
        &keys,
    );
}

#[test]
fn a_button_hit_from_the_dialog_runs_modal_chosen() {
    let mut in_window = an_app(false);
    in_window.open_prompt_modal(7, a_password_prompt());
    in_window.modal_button_press(1);
    let expected = format!("{:?}", in_window.take_modal_results());
    assert!(
        expected.contains("connect"),
        "the fixture presses Connect: {expected}"
    );

    let mut app = an_app(true);
    app.open_prompt_modal(7, a_password_prompt());
    let _ = app.take_dialog_requests();
    app.apply_dialog_input(DialogInput::Pointer {
        hit: Hit::ModalButton(1),
        x: 10.0,
        y: 10.0,
        kind: PointerKind::Press,
    });

    assert_eq!(format!("{:?}", app.take_modal_results()), expected);
    assert_eq!(
        app.take_dialog_requests(),
        vec![DialogRequest::Close],
        "the answer closed the panel, so the dialog window closes"
    );
}

#[test]
fn a_click_on_nothing_does_not_close_an_info_panel_in_a_dialog_window() {
    let mut app = an_app(true);
    app.open_modal(
        Modal::new("About", vec![ModalRow::Text("emuterra".into())])
            .with_purpose(ModalPurpose::Info),
        emuterra_ui::icons::IconId("info"),
    );
    let _ = app.take_dialog_requests();

    app.apply_dialog_input(DialogInput::Pointer {
        hit: Hit::Nothing,
        x: 1.0,
        y: 1.0,
        kind: PointerKind::Press,
    });

    assert!(
        app.modal_purpose().is_some(),
        "the dialog window has no outside: a click on empty space keeps the panel"
    );
}

#[test]
fn close_requested_cancels_and_wipes_masked_fields() {
    let mut app = an_app(true);
    app.open_prompt_modal(7, a_password_prompt());
    for k in typed(SECRET) {
        app.apply_dialog_input(DialogInput::Key(k));
    }
    // The snapshot with the typed secret is queued but not yet taken.
    assert!(app.dialog_open());

    app.apply_dialog_input(DialogInput::CloseRequested);

    let results = app.take_modal_results();
    assert_eq!(results.len(), 1, "one answer: {results:?}");
    assert_eq!(results[0].0, ModalPurpose::Prompt(7));
    assert!(
        matches!(results[0].1, ModalResult::Cancelled),
        "closing the window is Cancelled: {results:?}"
    );
    assert!(app.modal_purpose().is_none(), "the panel is gone");
    assert!(!app.dialog_open());

    let requests = app.take_dialog_requests();
    assert_eq!(
        requests,
        vec![DialogRequest::Close],
        "only the Close is left: the queued Open and Update are dropped"
    );
    assert!(
        !format!("{requests:?}").contains(SECRET),
        "no request may still carry the typed secret"
    );
}

#[test]
fn rebuilds_coalesce_to_one_update_per_tick() {
    let mut app = an_app(true);
    app.open_connect_dialog();
    let _ = app.take_dialog_requests();

    // Three changes inside one tick.
    app.apply_dialog_input(DialogInput::Key(key(KeyCode::Tab)));
    app.apply_dialog_input(DialogInput::Key(key(KeyCode::Tab)));
    for k in typed("a") {
        app.apply_dialog_input(DialogInput::Key(k));
    }

    let requests = app.take_dialog_requests();
    assert_eq!(
        requests.len(),
        1,
        "one Update for three changes: {requests:?}"
    );
    let DialogRequest::Update(view) = &requests[0] else {
        panic!("the request is an Update: {requests:?}");
    };
    assert_eq!(
        view.modal.rows,
        app.modal_rows(),
        "it carries the latest state"
    );
    assert_eq!(view.modal.focus, app.modal_focus());

    // A tick in which nothing changed asks for nothing.
    assert!(app.take_dialog_requests().is_empty());
}

#[test]
fn text_from_the_dialog_reaches_the_field() {
    let mut app = an_app(true);
    app.open_prompt_modal(7, a_password_prompt());
    let _ = app.take_dialog_requests();
    // The password field is the first focusable row.
    app.apply_dialog_input(DialogInput::Text(SECRET.to_string()));
    app.apply_dialog_input(DialogInput::Key(key(KeyCode::Enter)));

    let results = format!("{:?}", app.take_modal_results());
    assert!(results.contains(SECRET), "the text was typed: {results}");
}

#[test]
fn no_requests_when_dialog_windows_are_off() {
    let mut app = an_app(false);
    app.open_prompt_modal(7, a_password_prompt());
    app.window_press(key(KeyCode::Tab));
    app.window_press(key(KeyCode::Escape));

    assert!(app.take_dialog_requests().is_empty());
    assert!(!app.dialog_open());
}

/// A left press, with the pointer at (5, 5), delivered to the owner window.
fn click_owner(app: &mut TerminalApp) {
    app.on_window_event(winit::event::WindowEvent::CursorMoved {
        device_id: winit::event::DeviceId::dummy(),
        position: winit::dpi::PhysicalPosition::new(5.0, 5.0),
    });
    app.on_window_event(winit::event::WindowEvent::MouseInput {
        device_id: winit::event::DeviceId::dummy(),
        state: winit::event::ElementState::Pressed,
        button: winit::event::MouseButton::Left,
    });
}

fn an_info_panel() -> Modal {
    Modal::new("About", vec![ModalRow::Text("emuterra".into())]).with_purpose(ModalPurpose::Info)
}

/// While a dialog window shows the panel, the owner window takes no
/// keyboard or pointer input (X11 has no `set_enable`; Windows disables the
/// window as well).
#[test]
fn the_owner_ignores_input_while_its_dialog_is_open() {
    // The control: in the window itself a click outside an Info panel closes it.
    let mut in_window = an_app(false);
    in_window.open_modal(an_info_panel(), emuterra_ui::icons::IconId("info"));
    click_owner(&mut in_window);
    assert!(
        in_window.modal_purpose().is_none(),
        "the fixture: an outside click closes an Info sheet"
    );

    let mut app = an_app(true);
    app.open_modal(an_info_panel(), emuterra_ui::icons::IconId("info"));
    click_owner(&mut app);
    assert!(
        app.modal_purpose().is_some(),
        "the owner must not answer a click while the dialog window has the panel"
    );

    // And it answers again once the dialog is gone.
    app.apply_dialog_input(DialogInput::CloseRequested);
    assert!(app.modal_purpose().is_none());
}

/// `ui.dialog_windows` against the display server.
#[test]
fn auto_opens_windows_except_on_wayland_and_the_two_overrides_win() {
    use emuterra_ui::app::dialog_windows_active as active;
    // setting, on_wayland, expected
    for (setting, wayland, expected) in [
        ("auto", false, true), // Windows and X11
        ("auto", true, false), // Wayland has no parent relation
        ("windows", false, true),
        ("windows", true, true),
        ("in_window", false, false),
        ("in_window", true, false),
        ("nonsense", false, true), // an unknown value is `auto`
        ("nonsense", true, false),
    ] {
        assert_eq!(
            active(setting, wayland),
            expected,
            "{setting} on_wayland={wayland}"
        );
    }
}

#[test]
fn the_setting_defaults_to_auto_and_refuses_an_unknown_value() {
    assert_eq!(
        Settings::default().str_or_default("ui.dialog_windows"),
        "auto"
    );
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "ui.dialog_windows = \"sideways\"\n").expect("the file");
    let loaded = Settings::load(&path).expect("an unknown value is normalised, not fatal");
    assert_eq!(loaded.str_or_default("ui.dialog_windows"), "auto");
}

#[test]
fn writing_the_setting_switches_the_running_window_at_once() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(false).with_settings_path(dir.path().join("settings.toml"));
    assert!(app.apply_setting("ui.dialog_windows", "windows"));
    assert!(
        app.dialog_windows_on(),
        "\"windows\" is on on every platform"
    );
    assert!(app.apply_setting("ui.dialog_windows", "in_window"));
    assert!(!app.dialog_windows_on());
    assert!(app.apply_setting("ui.dialog_windows", "auto"));
    // No window yet, so not Wayland: auto means windows.
    assert!(app.dialog_windows_on());
}

// ---- the owner lays the panel out in the dialog window's band ----

fn an_input_panel() -> Modal {
    Modal::new(
        "Note",
        vec![
            ModalRow::Input {
                key: "note".into(),
                label: "Reason".into(),
                field: Field::with_text("abcdefgh"),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("ok", "OK")],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(5))
}

fn resize(app: &mut TerminalApp, width: u32, height: u32) {
    app.apply_dialog_input(DialogInput::Resize {
        width,
        height,
        scale: 1.0,
    });
}

#[test]
fn a_click_resolves_to_a_caret_in_the_dialogs_own_geometry() {
    let mut app = an_app(true);
    app.open_modal(an_input_panel(), emuterra_ui::icons::IconId("info"));
    let sheet_origin = app.modal_input_origin(0);

    resize(&mut app, 480, 240);
    let origin = app
        .modal_input_origin(0)
        .expect("an input row in the dialog");
    assert_ne!(
        Some(origin),
        sheet_origin,
        "the field starts where the dialog window draws it, not where the sheet would"
    );

    // A click between the third and fourth character lands the caret there.
    let x = origin + app.modal_panel_text_width("abc");
    assert_eq!(app.modal_caret_at(0, x), Some(3));
}

#[test]
fn the_wheel_scrolls_by_the_dialogs_own_page() {
    let rows: Vec<ModalRow> = (0..80)
        .map(|n| ModalRow::Text(format!("line {n}")))
        .collect();
    let mut app = an_app(true);
    app.open_modal(
        Modal::new("Licences", rows).with_purpose(ModalPurpose::Info),
        emuterra_ui::icons::IconId("info"),
    );
    let _ = app.take_dialog_requests();
    // Without the dialog's size there is nothing laid out to scroll through.
    assert!(!app.scroll_modal(3));

    resize(&mut app, 560, 420);
    assert!(
        app.scroll_modal(3),
        "a page of 80 rows scrolls in a 420 px window"
    );
    let requests = app.take_dialog_requests();
    let Some(DialogRequest::Update(view)) = requests.last() else {
        panic!("a scroll is an update: {requests:?}");
    };
    assert_eq!(view.scroll, 3.0);
}

/// While a dialog window shows the panel the owner neither
/// paints its sheet nor puts the sheet's controls in its hit map.
#[test]
fn the_owner_has_no_modal_hits_while_a_dialog_window_shows_the_panel() {
    const SIZE: (u32, u32) = (1280, 800);
    let is_modal_hit = |hit: &Hit| format!("{hit:?}").starts_with("Modal");
    let probe = |app: &TerminalApp| -> Vec<Hit> {
        let map = app.hit_map();
        let mut hits = Vec::new();
        for y in (0..SIZE.1).step_by(8) {
            for x in (0..SIZE.0).step_by(8) {
                hits.push(map.hit_test(x as f32, y as f32));
            }
        }
        hits
    };

    // The control: the in-window sheet has modal targets in the map.
    let mut sheet = an_app(false);
    sheet.open_modal(an_input_panel(), emuterra_ui::icons::IconId("info"));
    sheet.refresh_hits(SIZE);
    assert!(
        probe(&sheet).iter().any(is_modal_hit),
        "the fixture: a sheet's map has modal targets"
    );

    let mut owner = an_app(true);
    owner.open_modal(an_input_panel(), emuterra_ui::icons::IconId("info"));
    assert!(owner.dialog_open());
    owner.refresh_hits(SIZE);
    assert!(
        !probe(&owner).iter().any(is_modal_hit),
        "a dialog window has the panel; the owner's map has none of it"
    );
}

/// Up and Down in a multi-line field of a dialog move the caret by a line and
/// leave the focus where it is.
#[test]
fn up_and_down_in_a_multiline_field_move_the_caret_not_the_focus() {
    let mut field = Field::with_text("ab\ncd\nef").multiline(4);
    field.set_caret(8);
    let panel = Modal::new(
        "Notes",
        vec![
            ModalRow::Input {
                key: "notes".into(),
                label: "Notes".into(),
                field,
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("ok", "OK")],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(9));
    let mut app = an_app(true);
    app.open_modal(panel, emuterra_ui::icons::IconId("info"));
    resize(&mut app, 480, 240);
    let focus = app.modal_focus();

    app.apply_dialog_input(DialogInput::Key(key(KeyCode::Up)));
    let caret = |app: &TerminalApp| match &app.modal_rows()[0] {
        ModalRow::Input { field, .. } => field.caret(),
        _ => unreachable!(),
    };
    assert_eq!(caret(&app), 5, "one line up, same column");
    assert_eq!(app.modal_focus(), focus, "the focus stayed on the field");

    app.apply_dialog_input(DialogInput::Key(key(KeyCode::Down)));
    assert_eq!(caret(&app), 8, "and back down");
    assert_eq!(app.modal_focus(), focus);
}

/// The updates the dialog window gets for one key press.
fn updates_after(app: &mut TerminalApp, press: Key) -> Vec<DialogRequest> {
    app.take_dialog_requests();
    app.apply_dialog_input(DialogInput::Key(press));
    app.take_dialog_requests()
}

/// `Ctrl+A` with the caret already at the end changes neither the text nor the
/// caret, only the selection. The dialog window showed nothing until the next
/// click.
#[test]
fn select_all_and_its_end_reach_the_dialog_window_at_once() {
    let mut app = an_app(true);
    app.open_modal(
        Modal::new(
            "Edit session",
            vec![ModalRow::Input {
                key: "hostname".into(),
                label: "Hostname".into(),
                field: Field::with_text("192.0.2.7"),
            }],
        ),
        emuterra_ui::icons::IconId("info"),
    );
    let selected = |requests: &[DialogRequest]| match requests {
        [DialogRequest::Update(view)] => match &view.modal.rows[0] {
            ModalRow::Input { field, .. } => field.selected_text(),
            other => panic!("not the field: {other:?}"),
        },
        other => panic!("the key must send exactly one update, sent {}", other.len()),
    };
    let ctrl_a = Key {
        ctrl: true,
        ..key(KeyCode::Char('a'))
    };

    let shown = updates_after(&mut app, ctrl_a);
    assert_eq!(selected(&shown).as_deref(), Some("192.0.2.7"));

    let shown = updates_after(&mut app, key(KeyCode::End));
    assert_eq!(selected(&shown), None, "End drops the highlight at once");

    assert!(
        updates_after(&mut app, key(KeyCode::End)).is_empty(),
        "a key that changes nothing sends nothing"
    );
}

#[test]
fn a_revealed_password_is_a_change_the_dialog_window_must_show() {
    let hidden = Field::with_text("fictional").masked(true);
    let mut shown = hidden.clone();
    shown.toggle_reveal();
    assert_ne!(hidden, shown, "the eye button changes what is drawn");
}

/// Every editing chord, pressed in the dialog window: what is selected and what
/// the field holds afterwards. The text is `one two` with the caret at its end.
#[test]
fn every_windows_editing_chord_works_in_a_dialog_field() {
    let press = |code, ctrl, shift| Key {
        code,
        ctrl,
        shift,
        alt: false,
    };
    use KeyCode::{Backspace, Char, Delete, End, Home, Left, Right};
    let cases: &[(&str, &[Key], &str, Option<&str>)] = &[
        (
            "Shift+Home",
            &[press(Home, false, true)],
            "one two",
            Some("one two"),
        ),
        (
            "Shift+Left",
            &[press(Left, false, true)],
            "one two",
            Some("o"),
        ),
        (
            "Home, Shift+End",
            &[press(Home, false, false), press(End, false, true)],
            "one two",
            Some("one two"),
        ),
        (
            "Home, Shift+Right",
            &[press(Home, false, false), press(Right, false, true)],
            "one two",
            Some("o"),
        ),
        (
            "Ctrl+Shift+Left",
            &[press(Left, true, true)],
            "one two",
            Some("two"),
        ),
        (
            "Ctrl+Home, Ctrl+Shift+Right",
            &[press(Home, true, false), press(Right, true, true)],
            "one two",
            Some("one "),
        ),
        (
            "Ctrl+Shift+Home",
            &[press(Home, true, true)],
            "one two",
            Some("one two"),
        ),
        (
            "Ctrl+Backspace",
            &[press(Backspace, true, false)],
            "one ",
            None,
        ),
        (
            "Home, Ctrl+Delete",
            &[press(Home, false, false), press(Delete, true, false)],
            "two",
            None,
        ),
        (
            "Ctrl+Backspace, Ctrl+Z",
            &[press(Backspace, true, false), press(Char('z'), true, false)],
            "one two",
            None,
        ),
        (
            "Ctrl+Backspace, Ctrl+Z, Ctrl+Y",
            &[
                press(Backspace, true, false),
                press(Char('z'), true, false),
                press(Char('y'), true, false),
            ],
            "one ",
            None,
        ),
        (
            "Ctrl+A, Shift+Delete, Shift+Insert",
            &[
                press(Char('a'), true, false),
                press(Delete, false, true),
                press(KeyCode::Insert, false, true),
            ],
            "one two",
            None,
        ),
        (
            "Ctrl+A, Ctrl+Insert, End, Shift+Insert",
            &[
                press(Char('a'), true, false),
                press(KeyCode::Insert, true, false),
                press(End, false, false),
                press(KeyCode::Insert, false, true),
            ],
            "one twoone two",
            None,
        ),
    ];
    for (name, keys, value, selected) in cases {
        let mut app = an_app(true);
        app = app.with_clipboard(Box::new(emuterra_ui::clipboard::MemoryClipboard::default()));
        app.open_modal(
            Modal::new(
                "Edit session",
                vec![ModalRow::Input {
                    key: "hostname".into(),
                    label: "Hostname".into(),
                    field: Field::with_text("one two"),
                }],
            ),
            emuterra_ui::icons::IconId("info"),
        );
        let mut last = Vec::new();
        for k in *keys {
            last = updates_after(&mut app, *k);
        }
        let ModalRow::Input { field, .. } = &app.modal_rows()[0] else {
            panic!("not the field");
        };
        assert_eq!(field.value(), *value, "{name}: the value");
        assert_eq!(
            field.selected_text().as_deref(),
            *selected,
            "{name}: the selection"
        );
        assert_eq!(last.len(), 1, "{name}: the window is told at once");
    }
}
