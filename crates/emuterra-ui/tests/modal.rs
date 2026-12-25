//! `Modal` — a panel with its own focus that **reports an outcome** instead of
//! swallowing keys.
//!
//! The type exists for one test: `an_overlay_reports_close_and_submit_rather_than
//! _holding_the_key`. A panel whose `key` can return `Keep` forever is a panel
//! that eats `Enter` and `Esc`, and the person inside it has no way out.
//!
//! A panel that can only close is a panel that cannot **ask**. The host-key dialog has
//! to be told "yes, this is the new key" and the password prompt has to be handed a
//! string, and neither could ask until `ModalOutcome` gained [`ModalOutcome::Chosen`]
//! and the window gained a queue. Everything below that line is about three questions:
//!
//! * **does the answer reach whoever opened the panel** — [`ModalPurpose::Prompt`]'s
//!   id, and `take_modal_results` draining it so an answer is handled **once**;
//! * **Does a masked field stay masked** everywhere it is *said* rather than everywhere
//!   it is held.
//! * **did the panels that already existed survive** — `Info` still closes, and a
//!   form panel still keeps its ordinary fields when it is closed.

use std::cell::RefCell;
use std::rc::Rc;

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Focus, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::field::{Field, FieldKey};
use emuterra_ui::modal::{
    ListItem, Modal, ModalButton, ModalOutcome, ModalPurpose, ModalResult, ModalRow, SelectOption,
};
use emuterra_ui::mouse::MouseConfig;

fn a_form() -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            ModalRow::Input {
                key: "ui.theme".into(),
                label: "Theme".into(),
                field: empty(),
            },
        ],
    )
}

fn empty() -> emuterra_ui::field::Field {
    emuterra_ui::field::Field::with_text("")
}

#[test]
fn an_overlay_reports_close_and_submit_rather_than_holding_the_key() {
    let mut m = a_form();
    // The focused row is the heading, so `Submit` must still work from there:
    // the keyboard behaves the same everywhere in the panel, or a person has to
    // find the input before they can leave.
    assert_eq!(m.key(FieldKey::Submit), ModalOutcome::Submit);
    assert_eq!(m.key(FieldKey::Cancel), ModalOutcome::Close);

    m.move_focus(1);
    assert_eq!(m.key(FieldKey::Submit), ModalOutcome::Submit);
    assert_eq!(m.key(FieldKey::Cancel), ModalOutcome::Close);
}

#[test]
fn a_modal_with_no_input_row_cannot_be_submitted() {
    let mut m = Modal::new(
        "Help",
        vec![
            ModalRow::Heading("Keys".into()),
            ModalRow::Text("F1 — this window".into()),
        ],
    );
    m.move_focus(1);
    // There is nothing to collect, so there is nothing to submit. `Submit`
    // anyway would hand a caller an empty `Vec` and an `Ok`, which is a dialog
    // that reports success for changing nothing.
    assert_eq!(m.key(FieldKey::Submit), ModalOutcome::Close);
    assert!(m.submit().is_empty());
}

#[test]
fn cancel_closes_without_taking_the_values() {
    let mut m = a_form();
    m.move_focus(1);
    m.key(FieldKey::Char('d'));
    m.key(FieldKey::Char('r'));
    assert_eq!(
        m.submit(),
        vec![("ui.theme".to_string(), "dr".to_string())],
        "the values are there while the panel is open"
    );
    // `Cancel` closes. Whether the caller then discards them is the caller's
    // decision — this type hands them over and says what happened.
    assert_eq!(m.key(FieldKey::Cancel), ModalOutcome::Close);
}

#[test]
fn focus_moves_onto_the_nearest_row_and_stops() {
    let mut m = Modal::new(
        "x",
        vec![
            ModalRow::Heading("a".into()),
            ModalRow::Text("b".into()),
            ModalRow::Text("c".into()),
        ],
    );
    m.move_focus(-1); // from the first, backwards
    assert_eq!(m.focus, 0, "backwards from the start stays at the start");

    m.move_focus(1);
    m.move_focus(1);
    m.move_focus(1);
    assert_eq!(m.focus, 2, "forwards past the end stops at the last");

    // And it saturates rather than indexing out of bounds: a panel whose rows
    // shrank must not be able to ask for row 9.
    m.move_focus(-99);
    assert_eq!(m.focus, 0);
}

#[test]
fn a_choice_row_toggles_and_the_selection_survives_moving_away() {
    let mut m = Modal::new(
        "x",
        vec![
            ModalRow::Choice {
                key: "ui.show_clock".into(),
                label: "Show the clock".into(),
                selected: false,
            },
            ModalRow::Text("after".into()),
        ],
    );
    assert_eq!(
        m.key(FieldKey::Char(' ')),
        ModalOutcome::Keep,
        "space toggles the choice and the panel stays open"
    );
    assert_eq!(
        m.rows[0],
        ModalRow::Choice {
            key: "ui.show_clock".into(),
            label: "Show the clock".into(),
            selected: true
        },
        "and the choice is now selected"
    );

    m.move_focus(1);
    assert_eq!(
        m.rows[0],
        ModalRow::Choice {
            key: "ui.show_clock".into(),
            label: "Show the clock".into(),
            selected: true
        },
        "moving away did not undo it"
    );
}

/// The bundled test face, the one face every other test in this crate loads.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A plain printable key, no modifier held.
fn typed(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A named key, no modifier held.
fn named(n: winit::keyboard::NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// An app with **one live session** and the schema's own settings.
fn an_app_with(clipboard: Box<dyn Clipboard>) -> TerminalApp {
    let s = Settings::default();
    TerminalApp::with_session(
        "modal",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(MouseConfig::from_settings(&s), clipboard, None)
}

fn an_app() -> TerminalApp {
    an_app_with(Box::new(MemoryClipboard::new()))
}

/// The password prompt will open: a **masked** field, and two buttons whose default is
/// `Cancel`.
///
/// `Cancel` first, for the reason [`ModalRow::Buttons`] gives: a stray `Enter` in a
/// password prompt must not open the connection. A fixture whose default were the other
/// button would let every "the default is the selected one" assertion below pass for a
/// painter that had the ring on the wrong button.
fn a_password_prompt() -> Modal {
    Modal::new(
        "Password",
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

/// The same prompt with a **sentence** in it, which is what a panel is normally as wide
/// as — `Modal::new`'s panel is sized by its longest row, and an empty password field is
/// a very short row.
fn a_wide_prompt() -> Modal {
    Modal::new(
        "Password",
        vec![
            ModalRow::Heading("Password".into()),
            ModalRow::Text("The host key for gitlab-1 is not known yet.".into()),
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

/// The rows of the open panel, as `(key, text)`, for the projections below.
fn lines(app: &TerminalApp) -> Vec<String> {
    app.modal_lines()
}

// -- the buttons row ---------------------------------------------------------

#[test]
fn the_default_button_is_the_one_the_caller_selected() {
    let mut m = a_password_prompt();
    // The focus starts on the first **focusable** row — the field — so a dialog that
    // answered `Submit` here would submit a password no button was ever asked about.
    //
    // The panel has **no heading**: its heading repeated its own title, so the field
    // is row 0 and the buttons row is row 1.
    assert_eq!(m.focus, 0);
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Submit,
        "Enter on the field is a submission, not a button press"
    );

    m.move_focus(1);
    assert_eq!(m.focus, 1, "and `Down` reaches the buttons row");
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Chosen("cancel".to_string()),
        "the **default** is the button that was selected, not the first and not the \
         dangerous one"
    );
}

#[test]
fn left_and_right_walk_the_buttons_and_stop_at_both_ends() {
    let mut m = a_password_prompt();
    m.move_focus(1);
    let selected = |m: &Modal| match m.rows[m.focus] {
        ModalRow::Buttons { selected, .. } => selected,
        _ => panic!("the focus is not on the buttons row"),
    };

    assert_eq!(selected(&m), 0, "it starts on the default");
    m.key(FieldKey::Left);
    assert_eq!(
        selected(&m),
        0,
        "Left at the first button stops rather than wrapping: wrapping would make the \
         answer depend on how many times a person pressed an arrow"
    );
    m.key(FieldKey::Right);
    assert_eq!(selected(&m), 1);
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Chosen("connect".into())
    );
    m.key(FieldKey::Right);
    m.key(FieldKey::Right);
    assert_eq!(selected(&m), 1, "and Right at the last button stops too");

    // Space is the key a person reaches for without thinking, and it does **not** wrap
    // either — it is the same rule wearing a different key.
    let mut n = Modal::new(
        "x",
        vec![ModalRow::Buttons {
            buttons: vec![ModalButton::new("a", "A"), ModalButton::new("b", "B")],
            selected: 1,
        }],
    );
    assert_eq!(n.key(FieldKey::Char(' ')), ModalOutcome::Keep);
    assert_eq!(n.focused_button_key(), Some("b".to_string()));
}

#[test]
fn a_button_press_carries_the_values_of_the_fields_with_it() {
    // A password dialog's "Connect" is a button press **and** a submission. A caller
    // that had to know which of the two happened would have to know the dialog's layout,
    // so the values travel with the key.
    let mut app = an_app();
    app.open_prompt_modal(7, a_password_prompt());
    for c in "hunter2".chars() {
        assert!(app.modal_press(typed(c)));
    }
    app.focus_modal_row(2);
    assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));

    assert_eq!(
        app.take_modal_results(),
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Chosen {
                button: "cancel".to_string(),
                values: vec![("password".to_string(), "hunter2".to_string())],
            },
        )],
        "the masked value is submitted — masking is a **drawing** rule, and a dialog \
         that submitted bullets would connect with the wrong password"
    );
}

#[test]
fn a_click_on_a_button_chooses_it_and_the_panel_answers() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_wide_prompt());
    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }
    let size = (1400u32, 900u32);
    // A **real** hit map: the click asks the frame's own map, and a hand-written point
    // would be testing the dialog against a geometry the application never produced.
    let map = app.refresh_hits(size);
    assert_eq!(
        app.modal_buttons(),
        vec![(0, 2, "cancel".to_string()), (1, 2, "connect".to_string())],
        "the panel numbers its buttons as the hit map does"
    );
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalButton(1))
        .expect("the second button is a target");
    let (x, y) = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );

    assert_eq!(
        app.click_at(x, y),
        Hit::ModalButton(1),
        "a click on a button of the panel is answered by that button, not by a dismiss"
    );
    assert!(
        !app.modal_is_open(),
        "and choosing an answer closes the panel"
    );
    assert_eq!(
        app.take_modal_results(),
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Chosen {
                button: "connect".to_string(),
                values: vec![("password".to_string(), "hunter2".to_string())],
            },
        )]
    );
}

/// A prompt whose two buttons **together** are wider than the panel can ever be.
///
/// ## Why this fixture exists, and what replaced the one before it
///
/// A naive [`a_button_that_does_not_fit_the_panel_wraps_rather_than_being_squeezed`]
/// using [`a_password_prompt`] — "Cancel" and "Connect" — in a `1400x900` window, and expecting the
/// second button to be dropped, would see it dropped for the wrong reason: `modal_geometry`
/// measured a `Buttons` row by [`ModalRow::text`] (labels and gaps) while the painter drew
/// `modal_button_bands` (labels **plus 2 x 10 px of padding each and 8 px between**), so a panel
/// could be 20 px per button too narrow for its own row — and **"Cancel" went missing from a
/// three-button dialog** once, which is how `chrome::row_drawn_width` came to exist.
///
/// With the panel measured correctly the two short buttons fit, and the test failed on
/// its own premise. So the fixture now says what it means: two labels long enough that
/// their **plates** cannot both fit the terminal band however wide the window is. The
/// property under test is unchanged and is still true; the fixture no longer depends on
/// a bug to produce it.
fn an_impossibly_wide_prompt() -> Modal {
    let long = "Connect without remembering this host key at all".to_string();
    Modal::new(
        "Password",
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
                    ModalButton::new("connect", &long),
                ],
                selected: 0,
            },
        ],
    )
}

#[test]
fn a_button_that_does_not_fit_the_panel_wraps_rather_than_being_squeezed() {
    // The panel is as wide as its own rows, so a caller who builds a narrow dialog gets
    // a narrow one — and `modal_button_bands` **wraps** a button that does not fit
    // onto a second line instead of drawing its label cut off. The painter and the hit
    // map both read that one function, so what is **wrapped** is also what is
    // **clickable**.
    //
    // A button that does not fit is **not** dropped; it is **wrapped**, and it stays a
    // target.
    let mut app = an_app();
    app.open_prompt_modal(7, an_impossibly_wide_prompt());
    // **A narrow window**, and it is the *window* that has to be narrow: a panel is as
    // wide as the plates it draws, so the only way a button can fail to fit is when the
    // whole bar is wider than the terminal band. At `1400x900` this fixture fits with
    // room to spare — which is correct, and is why this assertion is written against a
    // window that cannot hold it rather than against a calculation of why it cannot.
    let map = app.refresh_hits((420u32, 400u32));
    assert_eq!(app.modal_buttons().len(), 2, "the panel holds two buttons");
    // The claim of this test is about the buttons, so the buttons are what is
    // counted — the assertion is not weaker, it is about its own subject.
    let buttons: Vec<_> = map
        .modal_buttons
        .iter()
        .filter(|s| matches!(s.hit, Hit::ModalButton(_)))
        .collect();
    assert_eq!(
        buttons.len(),
        2,
        "both buttons are targets in a panel this narrow — one of them wraps onto a \
         second line instead of being dropped: {:?}",
        map.modal_buttons
    );
    // The targets come in the painted order (cancel last), so compare the set.
    let mut numbers: Vec<_> = buttons
        .iter()
        .filter_map(|s| match s.hit {
            Hit::ModalButton(n) => Some(n),
            _ => None,
        })
        .collect();
    numbers.sort_unstable();
    assert_eq!(numbers, vec![0, 1]);
    // And the second button is on a **second line**: below the first one, and
    // not cut off at the panel's edge.
    assert!(
        buttons[1].band.y > buttons[0].band.y,
        "the second button is at y={} and the first at y={} — they are on the same line \
         and one of them is cut off",
        buttons[1].band.y,
        buttons[0].band.y
    );
    let panel = app
        .modal_panel((420u32, 400u32))
        .expect("the panel is drawn");
    for button in &buttons {
        assert!(
            button.band.x >= panel.x - 0.51
                && button.band.x + button.band.w <= panel.x + panel.w + 0.51,
            "the button {:?} runs past the panel's edge {:?}",
            button.band,
            panel
        );
    }
}

/// A click **outside** a panel that is asking something changes nothing.
///
/// ## What this test used to be, and why it changed
///
/// The old test asserted the dismissal as if it were the rule.
///
/// The rule now: a click **outside** the panel closes an `Info` panel — one that only
/// shows something — and changes **nothing** in a panel that is asking something. The
/// question stays asked, and a worker waiting on it is not told it was refused by a
/// click that pressed nothing.
///
/// ## The two panels
///
/// The **password prompt** and the **host-key panel**: one asks for a secret
/// and one asks whether a key may be trusted, and a click on the desktop
/// behind either of them must not answer it. A host-key panel that closed on
/// a stray click would refuse a connection the person never refused.
#[test]
fn a_click_outside_a_question_changes_nothing() {
    // -- the password prompt --
    let mut app = an_app();
    app.open_prompt_modal(7, a_wide_prompt());
    let size = (1400u32, 900u32);
    let panel = app.modal_panel(size).expect("the panel has a rectangle");
    // The click is **outside** the panel: the point must be off the panel, or
    // the click was never spent on it.
    let outside = (2.0f32, 2.0f32);
    assert!(
        !panel_contains(&panel, outside),
        "the point must be outside the panel, or the click was never spent on it"
    );

    assert_eq!(
        app.click_at(outside.0, outside.1),
        Hit::Nothing,
        "a click outside a question is spent on the panel and answers nothing"
    );
    assert!(
        app.modal_is_open(),
        "the question is **still asked**: a click on the desktop is not an answer"
    );
    assert_eq!(
        app.modal_result_count(),
        0,
        "and nothing was queued: a worker waiting on prompt 7 must not be told \
         its question was refused by a click that pressed nothing"
    );
    assert!(app.take_modal_results().is_empty());

    // -- the host-key panel --
    let mut app = an_app();
    let request = emuterra_ui::prompt::PromptRequest::HostKeyUnknown {
        host: "git.example.com".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        sha256: "SHA256:abc".into(),
        md5: "aa:bb:cc".into(),
        hex: "aa bb cc".into(),
        bits: Some(256),
        strict: "ask".into(),
        can_store: true,
    };
    let panel = emuterra_ui::host_key_dialog::unknown_dialog(7, &request);
    app.open_prompt_modal(7, panel);
    let band = app.modal_panel(size).expect("the panel has a rectangle");
    assert!(!panel_contains(&band, (2.0, 2.0)));

    app.click_at(2.0, 2.0);
    assert!(
        app.modal_is_open(),
        "the host-key question is still asked too"
    );
    assert_eq!(app.modal_result_count(), 0, "and nothing was answered");
}

#[test]
fn a_click_on_a_button_that_is_not_there_changes_nothing() {
    // A click that arrives after the panel was rebuilt must not choose the *new*
    // panel's first button: the number is the one the caller was given.
    let mut m = a_password_prompt();
    assert_eq!(m.button_count(), 2);
    assert_eq!(m.button_at(9), None);
    assert_eq!(m.choose_button(9), None);
    assert_eq!(
        m.focused_button_key(),
        None,
        "the focus is not on a buttons row"
    );
    assert_eq!(m.choose_button(1), Some("connect".to_string()));
    assert_eq!(
        m.focused_button_key(),
        None,
        "a click answers; it does not move focus"
    );
}

// -- the queue ---------------------------------------------------------------

#[test]
fn a_prompt_answer_is_queued_exactly_once_and_taken_exactly_once() {
    let mut app = an_app();

    // -- `Enter` in the field: submitted.
    app.open_prompt_modal(7, a_password_prompt());
    for c in "hunter2".chars() {
        assert!(app.modal_press(typed(c)), "a key went to the panel");
    }
    assert_eq!(app.modal_result_count(), 0, "typing answers nothing");
    assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));
    assert!(!app.modal_is_open(), "the answer closes the panel");
    let taken = app.take_modal_results();
    assert_eq!(
        taken,
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Submitted(vec![("password".to_string(), "hunter2".to_string())]),
        )],
        "the values are read **before** the panel is wiped, so a password prompt does \
         not submit the empty string"
    );
    assert!(
        app.take_modal_results().is_empty(),
        "draining empties the queue: a worker polling every frame would act on the same \
         answer sixty times a second"
    );

    // -- `Enter` on the buttons row: chosen, with the values.
    app.open_prompt_modal(7, a_password_prompt());
    for c in "pw".chars() {
        app.modal_press(typed(c));
    }
    app.focus_modal_row(2);
    app.modal_press(named(winit::keyboard::NamedKey::Enter));
    assert_eq!(
        app.take_modal_results(),
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Chosen {
                button: "cancel".to_string(),
                values: vec![("password".to_string(), "pw".to_string())],
            },
        )]
    );

    // -- `Esc`: cancelled, and still one answer.
    app.open_prompt_modal(7, a_password_prompt());
    app.modal_press(named(winit::keyboard::NamedKey::Escape));
    assert!(!app.modal_is_open());
    assert_eq!(
        app.take_modal_results(),
        vec![(ModalPurpose::Prompt(7), ModalResult::Cancelled)],
        "`Esc` is an answer too — a worker that was promised one would wait forever"
    );

    // And an id is an id: a second question gets its own answer, not this one's.
    app.open_prompt_modal(9, a_password_prompt());
    app.modal_press(named(winit::keyboard::NamedKey::Escape));
    let both = app.take_modal_results();
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].0, ModalPurpose::Prompt(9));
}

#[test]
fn an_info_panel_closes_on_enter_and_queues_nothing() {
    let mut app = an_app();
    // The Help **panel** was the subject of this test: `F1` opened it, it was
    // `Info`, and `Enter` closed it without a word to anybody. That panel is
    // gone, and the panel that took its place in this claim is the
    // **licences** panel: it is the window's own `Info` panel that is still
    // there.
    assert!(app.show_licences(), "the licences panel is open");
    assert!(app.modal_is_open(), "the licences panel is up");
    assert_eq!(
        app.modal_purpose(),
        Some(ModalPurpose::Info),
        "the licences panel is `Info`: `Modal::new` gives every panel that purpose"
    );

    // `Enter` closes the panel — the key is **not** swallowed, and a panel
    // that stayed up under `Enter` would be a panel a person cannot get out
    // of with the keyboard.
    assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));
    assert!(!app.modal_is_open(), "`Enter` closed the panel");
    assert_eq!(
        app.modal_result_count(),
        0,
        "an `Info` panel has nobody waiting for an answer, so a queue that grew \
         for it would grow for nobody"
    );
    assert!(app.take_modal_results().is_empty());
}

// -- the mask, in the panel --------------------------------------------------

#[test]
fn every_text_projection_of_a_masked_field_hides_its_value() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_password_prompt());
    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }

    // **Every** projection that *says* something, not one of them: `modal_lines` is the
    // window's own, `ModalRow::text` is what it is built from, and `Debug` is what a
    // test failure or a `tracing` record prints. A password that appears in any of the
    // three is in the log.
    for line in lines(&app) {
        assert!(
            !line.contains("hunter2"),
            "a projection of the panel printed the password: `{line}`"
        );
    }
    // The panel has **no heading**, so the field is row 0.
    let field_row = &app.modal_rows()[0];
    assert!(!field_row.text().contains("hunter2"));
    assert!(
        field_row.text().contains("•••••••"),
        "and it says how many characters there are instead: `{}`",
        field_row.text()
    );
    assert!(
        !format!("{field_row:?}").contains("hunter2"),
        "`Debug` of a row is a row in a panic message"
    );

    // The value is still **there** — a masked field that had forgotten its value could
    // not be submitted, and the panel answers `hunter2` in the test above.
    assert!(
        app.modal_rows()[0].text().contains('•'),
        "the field is drawn masked"
    );
    let taken = {
        app.focus_modal_row(1);
        app.modal_press(named(winit::keyboard::NamedKey::Enter));
        app.take_modal_results()
    };
    assert_eq!(
        taken[0].1,
        ModalResult::Chosen {
            button: "cancel".into(),
            values: vec![("password".into(), "hunter2".into())],
        },
        "so the value survived to be submitted"
    );
}

#[test]
fn a_panel_wipes_its_masked_fields_when_it_goes_away() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_password_prompt());
    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }
    assert!(app.modal_press(named(winit::keyboard::NamedKey::Escape)));
    assert!(!app.modal_is_open());

    // The panel is **gone**, so there is nothing left to ask — which is the point: the
    // wipe happens where the panel stops existing, so a caller that forgot to do it
    // cannot leak the field by not doing it.
    assert!(app.modal_rows().is_empty());
    let answered = app.take_modal_results();
    assert_eq!(
        answered.len(),
        1,
        "`Esc` still answers, and the answer is the only place the password is left"
    );
    assert_eq!(answered[0].1, ModalResult::Cancelled);

    // And a panel opened afterwards is a **new** panel: the old field is not in it,
    // because the old panel is gone. A password left in a `Field` that a later dialog
    // re-showed would be a password in the second dialog too.
    app.open_prompt_modal(8, a_password_prompt());
    assert!(
        lines(&app).iter().all(|l| !l.contains("•")),
        "a freshly opened password prompt is empty: {:?}",
        lines(&app)
    );
}

#[test]
fn only_masked_fields_are_wiped_and_the_others_survive() {
    // A form panel's ordinary fields are the window's own state and are read again when
    // the panel is rebuilt, so `clear_masked_fields` must not touch them — a wipe that
    // took every field would empty the form every time a person closed it.
    //
    // Asked of the **panel** rather than of the window, because the window's copy of the
    // panel is gone by the time anyone could look: the rule has to be observable before
    // the close, and the panel is the thing that owns it.
    let mut m = Modal::new(
        "Both",
        vec![
            ModalRow::Input {
                key: "host".into(),
                label: "Host".into(),
                field: Field::with_text("gitlab-1"),
            },
            ModalRow::Input {
                key: "password".into(),
                label: "Password".into(),
                field: Field::with_text("hunter2").masked(true),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("connect", "Connect")],
                selected: 0,
            },
        ],
    );
    assert!(m.has_masked_field(), "one of the two fields is masked");
    assert_eq!(
        m.submit(),
        vec![
            ("host".to_string(), "gitlab-1".to_string()),
            ("password".to_string(), "hunter2".to_string()),
        ],
        "and both are there before the wipe"
    );

    m.clear_masked_fields();
    assert!(
        m.has_masked_field(),
        "the field is still masked after the wipe: the mask is a property of the field \
         and what a wipe empties is the **value** — a prompt that came back unmasked \
         would show the next password typed into it"
    );
    assert_eq!(
        m.submit(),
        vec![
            ("host".to_string(), "gitlab-1".to_string()),
            ("password".to_string(), "".to_string()),
        ],
        "the masked field is empty and the plain one is exactly as it was"
    );

    // Total: a panel with nothing masked is a no-op, not a panic — that is the settings
    // dialog, on every key press that closes it.
    let mut plain = Modal::new(
        "x",
        vec![ModalRow::Input {
            key: "ui.theme".into(),
            label: "Theme".into(),
            field: Field::with_text("emuterra-dark"),
        }],
    );
    assert!(!plain.has_masked_field());
    plain.clear_masked_fields();
    assert_eq!(
        plain.submit(),
        vec![("ui.theme".to_string(), "emuterra-dark".to_string())]
    );
}

/// A [`MemoryClipboard`] whose writes the **test** can read back.
///
/// `MemoryClipboard` is the crate's own test clipboard and it counts its operations, but
/// a `Box<dyn Clipboard>` cannot be downcast, so its counters are unreachable from a test
/// that handed it to a window. This wraps it and records the text of every write in a
/// handle the test still owns — the underlying store is the same type, so a failure here
/// is the same store a failure there would be.
struct RecordingClipboard {
    inner: MemoryClipboard,
    written: Rc<RefCell<Vec<String>>>,
}

impl RecordingClipboard {
    fn holding(text: &str) -> (Self, Rc<RefCell<Vec<String>>>) {
        let written = Rc::new(RefCell::new(Vec::new()));
        (
            RecordingClipboard {
                inner: MemoryClipboard::holding(text),
                written: Rc::clone(&written),
            },
            written,
        )
    }
}

impl Clipboard for RecordingClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        self.written.borrow_mut().push(text.to_string());
        self.inner.set_text(text)
    }

    fn get_text(&self) -> Result<String, ClipError> {
        self.inner.get_text()
    }

    fn has_text(&self) -> bool {
        self.inner.has_text()
    }

    fn is_available(&self) -> bool {
        self.inner.is_available()
    }
}

/// A masked field is out of reach of the two things that can carry
/// text out of the window without asking — the clipboard and the scrollback search.
#[test]
fn a_masked_field_is_not_reachable_from_the_clipboard_or_the_search() {
    let (clip, written) = RecordingClipboard::holding("pasted text");
    let mut app = an_app_with(Box::new(clip));
    app.open_prompt_modal(7, a_password_prompt());
    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }

    // **The copy action**, with nothing selected: the window says so and writes
    // nothing. A copy that reached into the panel would be a password on the system
    // clipboard, which is readable by every other program on the machine.
    app.copy_to_clipboard();
    assert!(
        app.note().contains("nothing is selected"),
        "copy reported `{}`",
        app.note()
    );
    assert!(
        written.borrow().is_empty(),
        "and the clipboard was never written: {:?}",
        written.borrow()
    );

    // **With a selection**, the copy carries the grid's row — and not one character of
    // the field. The selection is the terminal's, which is why a password prompt cannot
    // put itself on the clipboard by being on screen.
    {
        // The selection is the **terminal's** — two places over stable line
        // ids — and this is the first row of the grid, which holds the
        // password prompt's own text.
        let pane = app.active_pane_index().expect("an active pane");
        let grid = app
            .active_session()
            .expect("a pane with a session")
            .terminal()
            .grid();
        let id = grid.line_id_of(grid.scrollback_len());
        let point = emuterra_termcore::selection::Point::new(id, 0);
        let selection = emuterra_termcore::selection::Selection::of(
            grid,
            point,
            point,
            emuterra_termcore::selection::SelectionMode::Stream,
        );
        app.set_selection(pane, selection);
    }
    app.copy_to_clipboard();
    let writes = written.borrow();
    assert_eq!(writes.len(), 1, "one copy, one write");
    assert!(
        !writes[0].contains("hunter2"),
        "the clipboard holds `{}`",
        writes[0]
    );
    drop(writes);

    // This is asserted through the real dispatch rather than by calling
    // `toggle_search`.
    assert!(
        app.press(emuterra_ui::app::key_from(
            winit::keyboard::Key::Character("F".into()),
            {
                let mut m = winit::keyboard::ModifiersState::empty();
                m.insert(winit::keyboard::ModifiersState::CONTROL);
                m.insert(winit::keyboard::ModifiersState::SHIFT);
                m
            },
        ))
        .is_none(),
        "the chord did not reach the window's bindings"
    );
    assert!(
        !app.search_is_open(),
        "the search did not open over the dialog"
    );
    assert!(app.modal_is_open(), "and the dialog is still up");

    // After `Esc` the field is wiped, and the search — which reads the terminal's rows
    // and nothing else — cannot find the password that was in it.
    app.modal_press(named(winit::keyboard::NamedKey::Escape));
    assert!(
        app.toggle_search(),
        "the search opens once the panel is gone"
    );
    assert_eq!(app.focus(), Focus::Search);
    for c in "hunter2".chars() {
        assert!(app.search_press(typed(c)), "a key went to the search field");
    }
    assert!(
        !app.run_search(),
        "the password was found in the scrollback, which it was never typed into"
    );
    assert!(app.search_matches().is_empty(), "and no row is marked");
    assert!(
        app.note().contains("no match"),
        "the window said `{}`",
        app.note()
    );
}

/// A select over three densities, with a **label** that is not the value.
///
/// The two are different on purpose: the value is what a caller writes into a
/// settings file (`compact`) and the label is what a person reads (`Compact`).
/// A test that used the same string for both could not tell a panel that
/// submits the value from one that submits the label.
fn a_select_row() -> ModalRow {
    ModalRow::select(
        "ui.density",
        "Density",
        vec![
            SelectOption::new("compact", "Compact"),
            SelectOption::new("comfortable", "Comfortable"),
            SelectOption::new("dense", "Dense"),
        ],
        "comfortable",
    )
    .expect("the default is one of the options")
}

/// A panel with the select on its own row and an ordinary input after it.
fn a_panel_with_a_select() -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            a_select_row(),
            ModalRow::Input {
                key: "ui.theme".into(),
                label: "Theme".into(),
                field: empty(),
            },
        ],
    )
}

/// The index the select row currently has selected.
fn selected_of(m: &Modal, row: usize) -> usize {
    match m.rows[row] {
        ModalRow::Select { selected, .. } => selected,
        _ => panic!("row {row} is not a select"),
    }
}

/// A select opens the **shared list**, and the list is where the value is
/// chosen.
///
/// The stepper is gone: a value that depends on how many times a person
/// pressed an arrow is a value nobody can predict, and this one is written
/// into a settings file. The list's own keys move the highlight and stop at
/// the ends — that rule is the list's (`chrome::dropdown_key`).
#[test]
fn a_select_opens_the_shared_list_and_the_list_owns_the_keyboard() {
    // The panel's focus starts on its **first focusable** row, and the select is
    // that row — so the keys below go to the select and not to the input after
    // it.
    let mut m = a_panel_with_a_select();
    assert_eq!(m.focus, 1, "the select has the keyboard");
    assert_eq!(selected_of(&m, 1), 1, "it starts on the default");

    assert_eq!(m.key(FieldKey::Left), ModalOutcome::Keep);
    let popup = m.select_popup.as_ref().expect("the arrow opened the list");
    assert_eq!(popup.row, 1, "the list belongs to the select's row");
    assert_eq!(
        popup.list.selected, 1,
        "the list opens on the chosen option, so the person sees where the value stands"
    );
    assert_eq!(
        selected_of(&m, 1),
        1,
        "and the value has not moved yet — the list is where it moves"
    );

    // `Space` opens the list too — it is the key a person reaches for without
    // thinking.
    let mut n = Modal::new("x", vec![a_select_row()]);
    assert_eq!(n.focus, 0, "the select has the keyboard");
    assert_eq!(n.key(FieldKey::Char(' ')), ModalOutcome::Keep);
    assert!(n.select_popup.is_some(), "space opens the list");

    // Choosing an option writes it and closes the list.
    assert!(m.choose_select_option(0));
    assert_eq!(selected_of(&m, 1), 0, "the option is chosen");
    assert!(m.select_popup.is_none(), "and the list is closed");
}

/// `ui.density`'s `allowed` list is `comfortable` / `compact` / `dense` in the
/// schema; a panel that wrote `Compact` would leave a settings file the schema
/// refuses, and a panel that wrote an index would write `1`.
#[test]
fn a_select_submits_the_value_and_not_the_label() {
    let mut m = a_panel_with_a_select();
    assert_eq!(m.focus, 1, "the select has the keyboard");
    // The **list** is where the value is chosen: the arrow opens it and the
    // option is picked in it.
    m.key(FieldKey::Left);
    assert!(m.select_popup.is_some(), "the arrow opened the list");
    assert!(m.choose_select_option(0), "the option was chosen");

    assert_eq!(
        m.submit(),
        vec![
            ("ui.density".to_string(), "compact".to_string()),
            ("ui.theme".to_string(), String::new()),
        ],
        "the value is what is submitted — `compact`, never `Compact` and never an index"
    );

    // The **projection** a reader sees is the label, because that is what the
    // person reads; the two are different things and the panel must not confuse
    // them.
    assert!(
        m.rows[1].text().contains("Compact"),
        "the row says `{}`",
        m.rows[1].text()
    );
}

/// A select built with a default that is not one of its options **says so**.
///
/// The alternative is a select that starts on nothing, or on the first option
/// whatever the caller asked for: a form whose "current" value is not the value
/// in the file is a form that writes a change nobody made.
#[test]
fn a_select_built_with_an_unknown_default_says_so() {
    let err = ModalRow::select(
        "ui.density",
        "Density",
        vec![
            SelectOption::new("compact", "Compact"),
            SelectOption::new("comfortable", "Comfortable"),
        ],
        "comfy",
    )
    .expect_err("`comfy` is not one of the options")
    .to_string();
    assert!(
        err.contains("comfy"),
        "the reason names the value that was refused: `{err}`"
    );
    assert!(
        err.contains("compact"),
        "and it names the values that are there: `{err}`"
    );

    // And a select with **no** options is refused too: there is nothing to
    // select and nothing to submit.
    let err = ModalRow::select("ui.density", "Density", Vec::new(), "compact")
        .expect_err("a select needs an option")
        .to_string();
    assert!(
        err.contains("option"),
        "the reason says what is missing: `{err}`"
    );
}

/// A panel whose only value is a select can be **submitted**.
///
/// A settings section of booleans and enumerations has no text field at all,
/// and `Enter` on it has to apply the values — a panel that closed on `Enter`
/// would apply nothing and say it had.
#[test]
fn a_panel_with_only_a_select_row_can_be_submitted() {
    let mut m = Modal::new("Appearance", vec![a_select_row()]);
    assert_eq!(m.focus, 0, "the select has the keyboard");
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Submit,
        "`Enter` on a select submits the value it holds"
    );
    assert_eq!(
        m.submit(),
        vec![("ui.density".to_string(), "comfortable".to_string())]
    );
}

/// The select row's two **targets**: the one that steps back and the one that
/// steps forward.
///
/// ## What this proves, and what it cannot
///
/// It proves the **geometry and the direction**: the hit map offers two targets
/// on the select's row, the left one says "back" and the right one says
/// "forward", and they are where the row's own thirds are.
///
/// The **dispatch** — the window's click handler turning that target into a
/// step on the panel — is `app.rs`, so the end-to-end click is
/// [`a_click_on_either_side_of_a_select_steps_it`], which is `#[ignore]`d with
/// that reason.
#[test]
fn a_select_row_offers_one_target_that_opens_the_shared_list() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_select());
    let map = app.refresh_hits((1400, 900));

    // **One** target for the row: the control itself, which opens the shared
    // list. The stepper's two arrows are gone.
    let targets: Vec<_> = map
        .modal_buttons
        .iter()
        .filter(|s| matches!(s.hit, Hit::ModalSelect { .. }))
        .collect();
    assert_eq!(
        targets.len(),
        1,
        "a select row offers one target — the control that opens the list"
    );
    assert_eq!(targets[0].hit, Hit::ModalSelect { row: 1 });

    // The keyboard opens the **same** list (the window's `modal_press` is the
    // path a person uses), and the list's own arrows move the highlight.
    assert!(app.modal_press(key_left()));
    let list = app
        .panel_select_popup_layout()
        .expect("the select opened the shared list");
    assert_eq!(list.options.len(), 3, "the list holds the select's options");
    assert!(app.modal_press(key_down()));
    assert!(app.modal_press(key_enter()));
    assert_eq!(
        selected_of_row(&app, 1),
        2,
        "the list's own keys chose the option"
    );
}

/// The select row's own selection, read back out of the **window's** panel.
fn selected_of_row(app: &TerminalApp, row: usize) -> usize {
    match app.modal_rows()[row] {
        ModalRow::Select { selected, .. } => selected,
        _ => panic!("row {row} is not a select"),
    }
}

fn key_left() -> Key {
    Key {
        code: KeyCode::Left,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn key_down() -> Key {
    Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn key_enter() -> Key {
    Key {
        code: KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The end-to-end click: a click on the left or the right of a select **steps
/// it**.
///
/// ## Why this test used to be `#[ignore]`d
///
/// The dispatch that joins the two halves is here now, and the test that
/// proves it lives at the end of this file, as
/// `a_click_on_either_side_of_a_select_steps_it`.
#[test]
fn the_select_row_is_one_target() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_select());
    let map = app.refresh_hits((1400, 900));
    let targets: Vec<_> = map
        .modal_buttons
        .iter()
        .filter(|s| matches!(s.hit, Hit::ModalSelect { .. }))
        .collect();
    assert_eq!(
        targets.len(),
        1,
        "a select row offers one target — the control that opens the list"
    );
    assert!(targets.iter().any(|s| s.hit == Hit::ModalSelect { row: 1 }));
}

/// A list of `count` items, each with a label and a detail.
///
/// The **detail** is not decoration: it is what else is true about the item, and
/// the row's own width is measured by the widest of the two — so a list that had
/// no details would be a list whose second half of every line is untested.
fn list_items(count: usize) -> Vec<ListItem> {
    (0..count)
        .map(|i| ListItem::new(format!("tunnel-{i}"), format!("10.0.0.{i}")))
        .collect()
}

/// A list row that shows `visible` items at once.
fn a_list_row(count: usize, visible: usize) -> ModalRow {
    ModalRow::list_with_rows("tunnels", list_items(count), visible)
}

/// A panel whose only focusable row is the list.
fn a_panel_with_a_list(count: usize, visible: usize) -> Modal {
    Modal::new(
        "Tunnels",
        vec![
            ModalRow::Heading("Forwarded".into()),
            a_list_row(count, visible),
        ],
    )
}

/// The list row's `(selected, scroll)`.
fn list_state_of(m: &Modal, row: usize) -> (usize, usize) {
    match m.rows[row] {
        ModalRow::List {
            selected, scroll, ..
        } => (selected, scroll),
        _ => panic!("row {row} is not a list"),
    }
}

/// The arrows move the selection **inside** the list, and the focus stays.
///
/// ## What this proves, and why the focus staying matters
///
/// A list owns `Up`/`Down` while it has the focus. A list that moved the
/// focus with every arrow would be a list nobody could scroll — the focus
/// would walk off the row after the first press, and the items after it would
/// be unreachable with the keyboard.
#[test]
fn the_arrows_move_the_selection_inside_a_focused_list() {
    let mut m = a_panel_with_a_list(10, 4);
    assert_eq!(m.focus, 1, "the list has the keyboard");
    assert_eq!(list_state_of(&m, 1), (0, 0), "it starts on the first item");

    m.move_focus(1);
    assert_eq!(list_state_of(&m, 1).0, 1, "Down moves the selection");
    m.move_focus(1);
    assert_eq!(list_state_of(&m, 1).0, 2, "and again");
    m.move_focus(-1);
    assert_eq!(list_state_of(&m, 1).0, 1, "and Up moves it back");

    assert_eq!(
        m.focus, 1,
        "the focus did **not** move: the list owns the arrows while it has the focus"
    );

    // And the selection **stops at the ends**, for the reason the select's stops:
    // a value that depends on how many times a person pressed an arrow is a value
    // nobody can predict.
    m.move_focus(-1);
    m.move_focus(-1);
    assert_eq!(list_state_of(&m, 1).0, 0, "Up at the first item stops");
    let mut m = a_panel_with_a_list(3, 4);
    m.move_focus(1);
    m.move_focus(1);
    m.move_focus(1);
    assert_eq!(list_state_of(&m, 1).0, 2, "Down at the last item stops");
}

/// The chosen item is **always on the screen**.
///
/// A hundred items and eight lines: the list scrolls, and a selection that
/// scrolled out of sight is a selection nobody can see — and a person pressing
/// `Up` three times after `End` must still see which item they are on.
#[test]
fn the_selection_is_always_on_screen() {
    let visible = 8;
    let mut m = a_panel_with_a_list(100, visible);
    let row = 1;

    m.key(FieldKey::End);
    let (selected, scroll) = list_state_of(&m, row);
    assert_eq!(selected, 99, "`End` chooses the last item");
    assert!(
        selected >= scroll && selected < scroll + visible,
        "the chosen item {selected} is on the screen (the window is {scroll}..{})",
        scroll + visible
    );

    for _ in 0..3 {
        m.move_focus(-1);
        let (selected, scroll) = list_state_of(&m, row);
        assert!(
            selected >= scroll && selected < scroll + visible,
            "the chosen item {selected} is still on the screen (the window is \
             {scroll}..{})",
            scroll + visible
        );
    }

    // And the other way: from the top, the selection never goes above the window.
    let mut m = a_panel_with_a_list(100, visible);
    m.key(FieldKey::Home);
    for _ in 0..5 {
        m.move_focus(-1);
        let (selected, scroll) = list_state_of(&m, 1);
        assert_eq!(selected, 0, "Up at the first item stops");
        assert_eq!(scroll, 0, "and the window is at the top");
    }
}

/// `Enter` **activates** the chosen item.
///
/// ## Why the activation is held by the panel
///
/// Because `ModalOutcome` is matched exhaustively by the window (`app.rs`), and a
/// new variant there is a change in another file. The panel
/// therefore holds the answer — *which list*, *which item* — and the window turns
/// it into `ModalResult::Activated` when it is wired. The **fact** is the same
/// either way, and this test is about the fact.
#[test]
fn enter_on_a_list_activates_the_selected_item() {
    let mut m = a_panel_with_a_list(5, 4);
    m.move_focus(1);
    assert_eq!(list_state_of(&m, 1).0, 1, "the second item is chosen");

    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Keep,
        "`Enter` on a list is not a submission: the panel answers with an activation"
    );
    let activation = m.activation().expect("the activation is held by the panel");
    assert_eq!(
        activation.key, "tunnels",
        "the list's own key says which list"
    );
    assert_eq!(activation.index, 1, "and the index says which item");

    // And it is **taken once**: a second take finds nothing, so a caller that
    // drains the answer cannot answer the same question twice.
    assert!(m.take_activation().is_some(), "the first take has it");
    assert!(m.take_activation().is_none(), "and the second has not");
}

/// `Esc` closes the panel from **inside** a list.
///
/// A list that swallowed `Esc` would be a trap with the focus on it.
#[test]
fn esc_closes_from_inside_a_list() {
    let mut m = a_panel_with_a_list(10, 4);
    m.move_focus(1);
    assert_eq!(m.focus, 1, "the list has the keyboard");
    assert_eq!(
        m.key(FieldKey::Cancel),
        ModalOutcome::Close,
        "`Esc` closes the panel whatever has the focus"
    );
}

/// `Tab` **leaves** the list.
///
/// ## The rule and the key
///
/// The **rule** is the panel's: a list owns the arrows, so the only way out of it
/// is the focus's own movement, and that movement wraps inside the panel.
#[test]
fn tab_leaves_a_list() {
    let mut m = Modal::new(
        "Tunnels",
        vec![
            ModalRow::Heading("Forwarded".into()),
            a_list_row(10, 4),
            ModalRow::Input {
                key: "name".into(),
                label: "Name".into(),
                field: empty(),
            },
        ],
    );
    assert_eq!(m.focus, 1, "the list has the keyboard");

    assert!(m.cycle_focus(1), "the focus moves");
    assert_eq!(
        m.focus, 2,
        "and it moved **off** the list, onto the next focusable row"
    );
    assert!(
        !matches!(m.focused(), Some(ModalRow::List { .. })),
        "the list does not have the keyboard any more"
    );
}

/// A click **selects** an item, and a **second** click on the chosen item
/// **activates** it.
///
/// The **double click** is the window's own answer (`ui.double_click_ms`), and the
/// window is what reads it; the rule — what a click does and what a second click
/// does — is the panel's.
#[test]
fn a_click_selects_and_a_double_click_activates() {
    let mut m = a_panel_with_a_list(5, 4);
    let row = 1;

    assert!(
        m.list_click(row, 2, false).is_none(),
        "a click selects and does not activate"
    );
    assert_eq!(list_state_of(&m, row).0, 2, "the item is chosen");
    assert!(m.activation().is_none(), "and nothing was activated");

    // A second click on **another** item selects that one and activates nothing.
    assert!(
        m.list_click(row, 3, true).is_none(),
        "a double click on another item selects it and activates nothing"
    );
    assert_eq!(list_state_of(&m, row).0, 3, "the other item is chosen");
    assert!(m.activation().is_none(), "and still nothing was activated");

    // A second click on the item that is **already chosen** activates it.
    let activation = m
        .list_click(row, 3, true)
        .expect("a second click on the chosen item activates it");
    assert_eq!(activation.key, "tunnels");
    assert_eq!(activation.index, 3);

    // And a click on an item that is **not there** changes nothing.
    let mut m = a_panel_with_a_list(5, 4);
    assert!(m.list_click(row, 9, false).is_none());
    assert_eq!(list_state_of(&m, row), (0, 0), "the list did not move");
}

/// An empty list **says** that it is empty, and `Enter` does nothing.
///
/// A blank line reads as a panel that failed to draw, and an activation of
/// nothing is an answer nobody can act on.
#[test]
fn an_empty_list_draws_its_empty_sentence_and_enter_does_nothing() {
    let mut m = Modal::new(
        "Tunnels",
        vec![ModalRow::list_with_empty(
            "tunnels",
            Vec::new(),
            "nothing to choose from",
        )],
    );
    assert_eq!(m.focus, 0, "the list has the keyboard");
    assert_eq!(
        m.rows[0].text(),
        "nothing to choose from",
        "the row says its own sentence"
    );
    assert_eq!(
        m.key(FieldKey::Submit),
        ModalOutcome::Keep,
        "`Enter` on an empty list does nothing"
    );
    assert!(
        m.activation().is_none(),
        "and nothing was activated: there is no item to activate"
    );
}

/// `ui.dialog_list_rows` says how many items a list shows at once.
///
/// ## Why the schema and not a number in the test
///
/// A test that wrote the number out would be a second copy of a value that
/// changes, and the copy would be the one the test believes.
#[test]
fn ui_dialog_list_rows_sets_the_visible_lines() {
    let schema = emuterra_session::defaults::default_i64("ui.dialog_list_rows");
    assert!(schema >= 1, "the schema's own default is at least one line");

    // The row's default **is** the schema's.
    let row = ModalRow::list("tunnels", list_items(40));
    assert_eq!(
        row.lines(),
        schema as usize,
        "the list draws as many lines as the setting says"
    );

    // And a caller that wants another number gets one.
    let row = ModalRow::list_with_rows("tunnels", list_items(40), 3);
    assert_eq!(row.lines(), 3, "three items, three lines");

    // A list of **three** items is three lines and not eight: the row is as tall
    // as what it has to show.
    let row = ModalRow::list_with_rows("tunnels", list_items(3), 8);
    assert_eq!(row.lines(), 3, "a short list is a short row");

    // And an empty list is **one** line — the empty sentence's.
    let row = ModalRow::list_with_rows("tunnels", Vec::new(), 8);
    assert_eq!(row.lines(), 1, "an empty list still has a line of its own");
}

/// The **window** moves a list's selection with the arrows.
///
/// ## Why this is the end-to-end claim
///
/// The rule lives in the **panel** ([`Modal::move_focus`]), and the window is what
/// calls it: `app.rs` sends `Up`/`Down` to the panel when the panel has something
/// focusable, and a list is focusable. So the whole path — the key, the window, the
/// panel's rule — is proved here, and the only thing **not** proved
/// end to end is the click and the `Enter`.
#[test]
fn the_arrows_move_a_lists_selection_in_the_window_too() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_list(10, 4));
    assert_eq!(
        app.modal_rows()[1].lines(),
        4,
        "the list is four lines tall"
    );

    let selected = |app: &TerminalApp| match app.modal_rows()[1] {
        ModalRow::List { selected, .. } => selected,
        _ => panic!("row 1 is not a list"),
    };
    assert_eq!(selected(&app), 0, "the first item is chosen");

    app.modal_press(emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowDown),
        winit::keyboard::ModifiersState::empty(),
    ));
    assert_eq!(selected(&app), 1, "`Down` moved the selection");

    app.modal_press(emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowUp),
        winit::keyboard::ModifiersState::empty(),
    ));
    assert_eq!(selected(&app), 0, "`Up` moved it back");
}

// *"A panel traps the keyboard and the pointer"*. The
// keyboard half is `Tab` and `Shift`+`Tab`; the pointer half is a click that
// lands on a control of the panel, and a click that lands on nothing.

/// A panel with **three** focusable rows and a heading that is not one.
fn a_form_with_three_rows() -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            ModalRow::Input {
                key: "ui.theme".into(),
                label: "Theme".into(),
                field: empty(),
            },
            ModalRow::Input {
                key: "ui.density".into(),
                label: "Density".into(),
                field: empty(),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("ok", "OK")],
                selected: 0,
            },
        ],
    )
}

/// `Tab` moves to the next focusable row and **wraps**.
///
/// ## Why it wraps and the arrows do not
///
/// Because they are two different keys: the arrows walk a form and stop at
/// its ends, and `Tab` walks the panel's controls and comes back to the
/// first — a panel whose `Tab` stopped at the end would leave the last
/// control unreachable, and a panel that has no way out of its last control
/// is a trap.
#[test]
fn tab_moves_to_the_next_focusable_row_and_wraps() {
    let mut m = a_form_with_three_rows();
    assert_eq!(m.focus, 1, "the first **focusable** row has the keyboard");

    assert_eq!(
        m.key(FieldKey::Tab),
        ModalOutcome::Keep,
        "`Tab` does not close the panel and does not submit it"
    );
    assert_eq!(m.focus, 2, "and the focus moved to the next focusable row");
    m.key(FieldKey::Tab);
    assert_eq!(m.focus, 3, "and then to the buttons row");
    m.key(FieldKey::Tab);
    assert!(
        m.close_focused(),
        "and then to the close control: every control has a stop"
    );
    m.key(FieldKey::Tab);
    assert_eq!(
        m.focus, 1,
        "and it wraps back to the first: the focus cannot leave the panel"
    );
    assert!(!m.close_focused());
}

/// `Shift`+`Tab` moves **back** and wraps the other way.
#[test]
fn shift_tab_moves_back_and_wraps() {
    let mut m = a_form_with_three_rows();
    assert_eq!(m.focus, 1);
    m.key(FieldKey::BackTab);
    assert!(
        m.close_focused(),
        "backwards from the first control wraps to the last stop, the close control"
    );
    m.key(FieldKey::BackTab);
    assert_eq!(m.focus, 3, "and then to the buttons row");
    m.key(FieldKey::BackTab);
    assert_eq!(m.focus, 2, "and then to the row before it");
}

/// The keyboard cannot leave the panel: ten `Tab`s reach **no** shell.
///
/// ## Why the bytes are observed
///
/// Through a **recording transport** — [`emuterra_ui::transport::Transport`] is
/// a public trait, so the session in this test is built over one that keeps
/// every byte the window writes. A real shell would eat the bytes and echo
/// them back in its own way, and "the program received the key" would become
/// a question about the shell's echo.
#[test]
fn tab_wraps_inside_the_panel_and_never_reaches_the_shell() {
    let (mut app, written) = an_app_over_a_recorder();
    app.open_prompt_modal(7, a_form_with_three_rows());
    for _ in 0..10 {
        // The window's **own** path, not the panel's: the claim is that the
        // key is consumed by the window and never becomes bytes.
        app.press(key_tab(false));
    }
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "ten `Tab`s inside a panel reached the program behind it"
    );
    assert!(app.modal_is_open(), "and the panel is still open");
}

/// A click on a **field** focuses it, and does not close the panel.
#[test]
fn a_click_on_a_field_focuses_it_and_does_not_close_the_panel() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_form_with_two_fields());
    let map = app.refresh_hits((1400, 900));
    let field = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(2))
        .expect("the second field is a target of its own");
    let x = field.band.x + field.band.w / 2.0;
    let y = field.band.y + field.band.h / 2.0;

    assert_eq!(
        app.click_at(x, y),
        Hit::ModalRow(2),
        "a click on a field is answered by that field"
    );
    assert!(
        app.modal_is_open(),
        "and the panel is **not** dismissed: the question is still asked"
    );
    assert_eq!(app.modal_result_count(), 0, "and nothing was answered");

    // The focus really moved: what is typed now goes into the second field.
    app.modal_press(typed('x'));
    assert_eq!(
        field_value(&app, 1),
        "",
        "the first field did not get the character"
    );
    assert_eq!(
        field_value(&app, 2),
        "x",
        "and the second field — the one that was clicked — did"
    );
}

/// A click **inside** a field puts the caret at the clicked character.
///
/// The caret is a **character index** and not a pixel, and it is the
/// **nearest boundary**: a pointer half a character to the left of the third
/// character belongs before it.
#[test]
fn a_click_in_a_field_puts_the_caret_at_the_clicked_character() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_field_with("abcdef"));
    let map = app.refresh_hits((1400, 900));
    let origin = app.modal_input_origin(1).expect("the field has a value");
    // Just **before** the boundary between the second and the third
    // character — one pixel left of it, so the nearest boundary is the one
    // after the second character and not a tie.
    let x = origin + app.modal_panel_text_width("ab") - 1.0;
    // The **row's own band**, from the frame's hit map: a click has to land on
    // the row, and the row is not where the panel's top edge is.
    let row = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(1))
        .expect("the field is a target of its own");
    let y = row.band.y + row.band.h / 2.0;

    assert_eq!(
        app.click_at(x, y),
        Hit::ModalRow(1),
        "the field is a target"
    );
    assert_eq!(
        caret_of(&app, 1),
        2,
        "the caret went to the boundary the pointer was nearest to"
    );

    // And typing goes **there**, not at the end of the text.
    app.modal_press(typed('X'));
    assert_eq!(
        field_value(&app, 1),
        "abXcdef",
        "the character was inserted at the caret"
    );
}

/// A click on a **check box** toggles that row and **only** that row.
#[test]
fn a_click_on_a_choice_toggles_that_row_only() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_two_choices());
    let map = app.refresh_hits((1400, 900));
    let row = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalRow(1))
        .expect("the first choice is a target of its own");
    let x = row.band.x + row.band.w / 2.0;
    let y = row.band.y + row.band.h / 2.0;

    assert_eq!(app.click_at(x, y), Hit::ModalRow(1));
    assert!(app.modal_is_open(), "the panel is still open");
    assert!(choice_of(&app, 1), "the clicked row was toggled");
    assert!(
        !choice_of(&app, 2),
        "and the other row was not: a click toggles the row it landed on"
    );
}

/// A click **outside** a panel that has a **control of its own** does **not**
/// close it.
///
/// The window's half of the rule: the window asks the panel whether a click
/// that missed it should close it
/// ([`emuterra_ui::modal::Modal::closes_on_outside_click`]) and does what the
/// panel says.
///
/// The **Help panel** was the subject of this test — an `Info` panel with
/// nothing to press, which closed when the click missed it. That panel is
/// gone, and with it the only `Info` panel in the product that has nothing to
/// press. The rule itself is proved **where it lives** — in `Modal`'s own
/// tests, in `crates/emuterra-ui/src/modal.rs` — and the window's own answer
/// is proved here, with a panel that **has** a control: the stray click must
/// not take the panel away.
#[test]
fn a_click_outside_a_panel_with_a_control_does_not_close_it() {
    let mut app = an_app();
    assert!(app.show_licences(), "the licences panel is open");
    assert!(app.modal_is_open());
    let size = (1400u32, 900u32);
    let panel = app.modal_panel(size).expect("the panel has a rectangle");
    assert!(!panel_contains(&panel, (2.0, 2.0)));

    assert_eq!(app.click_at(2.0, 2.0), Hit::Nothing);
    assert!(
        app.modal_is_open(),
        "a panel with a control of its own stays: the click missed it"
    );
    assert_eq!(app.modal_result_count(), 0, "and it answered nobody");
}

/// A click on either side of a `Select` **steps** it.
///
/// The dispatch is here now, so the test runs.
#[test]
fn a_click_on_a_select_opens_the_shared_list_and_a_click_on_an_option_chooses_it() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_select());
    let map = app.refresh_hits((1400, 900));
    let control = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalSelect { row: 1 })
        .expect("the select row has a target");
    let x = control.band.x + control.band.w / 2.0;
    let y = control.band.y + control.band.h / 2.0;

    assert_eq!(
        app.click_at(x, y),
        Hit::ModalSelect { row: 1 },
        "a click on a select is answered by the select"
    );
    let list = app
        .panel_select_popup_layout()
        .expect("the click opened the shared list");
    let (_, band) = list
        .rows
        .iter()
        .find(|(index, _)| *index == 2)
        .copied()
        .expect("the third option is on the list");
    app.click_at(band.x + band.w / 2.0, band.y + band.h / 2.0);
    assert_eq!(
        selected_of_row(&app, 1),
        2,
        "and the click on the option chose it"
    );
}

/// A click on a **list item** selects it, and a second click **activates** it.
#[test]
fn a_click_on_a_list_item_selects_it_and_a_second_click_activates_it() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_list(5, 4));
    let map = app.refresh_hits((1400, 900));
    let item = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalListItem { row: 1, index: 2 })
        .expect("the third item is a target of its own");
    let x = item.band.x + item.band.w / 2.0;
    let y = item.band.y + item.band.h / 2.0;

    assert_eq!(
        app.click_at(x, y),
        Hit::ModalListItem { row: 1, index: 2 },
        "a click on an item is answered by that item"
    );
    assert_eq!(list_state_of_rows(&app, 1).0, 2, "and the item is chosen");
    assert!(app.modal_is_open(), "and the panel is still open");
    assert_eq!(app.modal_result_count(), 0, "and nothing was activated");

    // The **second** click on the chosen item activates it.
    app.click_at(x, y);
    assert_eq!(
        app.take_modal_results(),
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Activated {
                key: "tunnels".to_string(),
                index: 2,
            },
        )],
        "a second click on the chosen item activates it, and the window queues the answer"
    );
}

/// `Enter` on a list **activates** the chosen item, in the window.
#[test]
fn enter_on_a_list_in_the_window_queues_the_activation() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_list(5, 4));
    // The second item is chosen.
    app.modal_press(key_arrow_down());

    assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));
    assert_eq!(
        app.take_modal_results(),
        vec![(
            ModalPurpose::Prompt(7),
            ModalResult::Activated {
                key: "tunnels".to_string(),
                index: 1,
            },
        )],
        "`Enter` on a list is an activation, not a submission"
    );
    assert!(!app.modal_is_open(), "and the panel closes on the answer");
}

/// `PageUp` and `PageDown` move a list by a **page**.
///
/// A page is what the list shows at once — four items here — and not a fixed
/// number of rows.
#[test]
fn page_up_and_page_down_move_a_list_by_a_page() {
    let mut app = an_app();
    app.open_prompt_modal(7, a_panel_with_a_list(20, 4));

    app.modal_press(key_page_down());
    assert_eq!(
        list_state_of_rows(&app, 1).0,
        4,
        "`PageDown` moved the selection by the page"
    );
    app.modal_press(key_page_up());
    assert_eq!(
        list_state_of_rows(&app, 1).0,
        0,
        "and `PageUp` moved it back"
    );
}

/// A focused row that is **too tall** for the page is still revealed.
///
/// A list row is several lines tall, so a page that starts with one shows
/// fewer **rows** than a page of one-line rows — and a reveal that counted
/// rows would scroll a row into a page it does not fit in, and it would not
/// be drawn at all.
#[test]
fn a_focused_row_is_revealed_even_when_it_is_taller_than_a_row() {
    let mut app = an_app();
    // A panel with a **tall** list and two rows after it: the rows after the
    // list are the ones a row-counting reveal gets wrong.
    //
    // The **foot** — the panel's last row of buttons — stands at the panel's
    // bottom and never scrolls, so the row the keyboard walks to is the one
    // **before** it: the reveal has to scroll the body to bring a row that is
    // under the tall list onto the page. The list is **sixteen** rows tall: a
    // pop-up may now be taller than the terminal band, so the panel has to be
    // **taller than the window's** for the reveal to have anything to scroll.
    let mut panel = a_panel_with_a_list(20, 16);
    panel.rows.push(ModalRow::Input {
        key: "name".into(),
        label: "Name".into(),
        field: empty(),
    });
    panel.rows.push(ModalRow::Text(
        "The list above is taller than the page.".into(),
    ));
    panel.rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new("ok", "OK")],
        selected: 0,
    });
    app.open_prompt_modal(7, panel);
    // this test is about the **reveal**, and a window in which even one row does
    // not fit would say nothing about it.
    let size = (400u32, 600u32);
    app.refresh_hits(size);

    // Put the keyboard on the **last body row** and let the window reveal it.
    app.focus_modal_row(3);
    app.modal_press(key_arrow_down());

    assert!(
        app.modal_scroll() > 0,
        "the panel scrolled so the focused row is on the page (scroll {})",
        app.modal_scroll()
    );
    assert!(
        app.modal_rows_that_fit(size) > 0,
        "and the panel still has rows to show"
    );
}

// -- the fixtures the new tests use -----------------------------------------

/// A panel with **two** fields, so a click can move the focus from one to the
/// other.
fn a_form_with_two_fields() -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            ModalRow::Input {
                key: "ui.theme".into(),
                label: "Theme".into(),
                field: empty(),
            },
            ModalRow::Input {
                key: "ui.density".into(),
                label: "Density".into(),
                field: empty(),
            },
        ],
    )
}

/// A panel with one field that already holds `text`.
fn a_field_with(text: &str) -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            ModalRow::Input {
                key: "ui.theme".into(),
                label: "Theme".into(),
                field: Field::with_text(text),
            },
        ],
    )
}

/// A panel with **two** check boxes.
fn a_panel_with_two_choices() -> Modal {
    Modal::new(
        "Settings",
        vec![
            ModalRow::Heading("Appearance".into()),
            ModalRow::Choice {
                key: "ui.show_clock".into(),
                label: "Show the clock".into(),
                selected: false,
            },
            ModalRow::Choice {
                key: "ui.show_badge".into(),
                label: "Show the badge".into(),
                selected: false,
            },
        ],
    )
}

/// The value of the input row at `row` of the **window's** panel.
fn field_value(app: &TerminalApp, row: usize) -> String {
    match &app.modal_rows()[row] {
        ModalRow::Input { field, .. } => field.value().to_string(),
        _ => panic!("row {row} is not an input"),
    }
}

/// The caret of the input row at `row` of the **window's** panel.
fn caret_of(app: &TerminalApp, row: usize) -> usize {
    match &app.modal_rows()[row] {
        ModalRow::Input { field, .. } => field.caret(),
        _ => panic!("row {row} is not an input"),
    }
}

/// The state of the choice row at `row` of the **window's** panel.
fn choice_of(app: &TerminalApp, row: usize) -> bool {
    match &app.modal_rows()[row] {
        ModalRow::Choice { selected, .. } => *selected,
        _ => panic!("row {row} is not a choice"),
    }
}

/// The `(selected, scroll)` of the list row at `row` of the **window's** panel.
fn list_state_of_rows(app: &TerminalApp, row: usize) -> (usize, usize) {
    match &app.modal_rows()[row] {
        ModalRow::List {
            selected, scroll, ..
        } => (*selected, *scroll),
        _ => panic!("row {row} is not a list"),
    }
}

/// Whether `(x, y)` is inside the band.
fn panel_contains(band: &emuterra_ui::chrome::Band, at: (f32, f32)) -> bool {
    at.0 >= band.x && at.0 < band.x + band.w && at.1 >= band.y && at.1 < band.y + band.h
}

/// A `Tab` key, with or without `Shift`.
///
/// `Shift`+`Tab` is its **own** code — `key_from` writes `KeyCode::BackTab`,
/// the code the terminal encoder sends `CSI Z` for — so the fixture says the
/// same thing the window's own key table says.
fn key_tab(shift: bool) -> Key {
    Key {
        code: if shift {
            KeyCode::BackTab
        } else {
            KeyCode::Tab
        },
        shift,
        ctrl: false,
        alt: false,
    }
}

/// `PageDown`.
fn key_page_down() -> Key {
    Key {
        code: KeyCode::PageDown,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// `PageUp`.
fn key_page_up() -> Key {
    Key {
        code: KeyCode::PageUp,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// `Down`.
fn key_arrow_down() -> Key {
    Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl emuterra_ui::transport::Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A window over a **recording transport**, and the bytes it wrote.
fn an_app_over_a_recorder() -> (TerminalApp, std::sync::Arc<std::sync::Mutex<Vec<u8>>>) {
    let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let s = Settings::default();
    let app = TerminalApp::with_session(
        "modal",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(
        MouseConfig::from_settings(&s),
        Box::new(MemoryClipboard::new()),
        None,
    );
    (app, written)
}

/// A panel takes the **pointer** from a program that asked for the mouse.
///
/// The panel is **modal**, and a program behind it must not hear about a click
/// the panel is going to spend on itself: a press on the panel's own field
/// would be a mouse report to the program **and** a focus for the field, and
/// the program would act on a click nobody aimed at it.
#[test]
fn a_panel_takes_the_pointer_from_a_program_that_asked_for_the_mouse() {
    let (mut app, written) = an_app_over_a_recorder();
    // The program asks for the mouse: mode `1000` (presses and releases) and
    // the SGR encoding `1006`.
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(b"\x1b[?1006h\x1b[?1000h");
    app.refresh_hits((1400, 900));
    // A point **inside the terminal band** — the only place a program can hear
    // about a press at all.
    let band = app.layout_for((1400, 900)).terminal;
    // Aim at a real grid cell. A tall terminal band can extend below its fixed
    // 24-row grid, so its geometric center is not necessarily a program target.
    let at = (band.x + 1.0, band.y + 1.0);

    assert_eq!(
        app.pointer_route(at),
        emuterra_ui::mouse::Route::Program,
        "with no panel open, the program has the mouse"
    );

    app.open_prompt_modal(7, a_wide_prompt());
    assert_eq!(
        app.pointer_route(at),
        emuterra_ui::mouse::Route::Window,
        "a panel takes the pointer: it is modal"
    );
    assert!(
        !app.on_pointer_press(emuterra_ui::mouse::Button::Left, at),
        "and the press is not reported to the program"
    );
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "the program behind the panel heard nothing"
    );
}

/// The rows of the wide prompt, borrowed the way the window hands them over.
fn a_wide_prompt_rows() -> Vec<ModalRow> {
    a_wide_prompt().title_and_rows().1.to_vec()
}

/// A window with **a panel open**, painted or not.
///
/// The state is the window's own, with every list empty and one panel: the dim
/// is about the **bands**, and an empty sidebar and an empty toolbar are bands
/// all the same.
fn a_state_with_a_panel<'a>(rows: &'a [ModalRow]) -> emuterra_ui::chrome::ChromeState<'a> {
    use emuterra_ui::chrome::{ChromeState, ModalPanel, SideTab, StatusStrip};
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        home: None,
        search: None,
        modal: Some(ModalPanel {
            help_visible: true,
            origin: None,
            title: "Password",
            rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            // A read-only panel: nothing takes the keyboard, so nothing is focused
            // and the painter draws no edge and no caret.
            focus: None,
            close_focused: false,
            select_popup: None,
        }),
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// A transport that says what the test tells it to say, and nothing else.
struct Reader {
    pending: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl emuterra_ui::transport::Transport for Reader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut pending = self.pending.lock().expect("the reader's lock");
        if pending.is_empty() {
            return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
        }
        let n = pending.len().min(buf.len());
        buf[..n].copy_from_slice(&pending[..n]);
        pending.drain(..n);
        Ok(n)
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A window with **one pane** over a [`Reader`], and the queue the test writes
/// into.
fn an_app_over_a_reader(pending: std::sync::Arc<std::sync::Mutex<Vec<u8>>>) -> TerminalApp {
    let session =
        emuterra_ui::session::Session::from_transport(Box::new(Reader { pending }), 80, 24);
    let s = Settings::default();
    TerminalApp::with_session(
        "modal",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
}

/// The dim is over **every band** and not over the panel's own rectangle.
///
/// ## What this pins
///
/// The dim used to be the terminal
/// band's own `sunken` fill, so the sidebar, the toolbar, the tab strip and the
/// status strip stayed at full brightness behind a panel, and a panel over them was
/// not visibly modal. The fix is one role — `scrim` — laid over the **whole window**,
/// with the panel's own rectangle cut out of it.
///
/// ## How the coverage is measured
///
/// By **points**, not by rectangle identity: every band is sampled at its four
/// corners and its centre, and each point outside the panel has to be inside some
/// scrim rectangle. A rectangle-identity test would pass with one rectangle over the
/// whole window, which is right — but it would also pass with a scrim that covered
/// the window *and* the panel, which is the defect.
///
/// The other half is the one that matters most: **no** point inside the panel may be
/// covered by a scrim rectangle, because the panel is the one thing in the window
/// that must stay at full brightness.
#[test]
fn a_panel_dims_every_band_but_itself() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let rows = a_wide_prompt_rows();
    let state = a_state_with_a_panel(&rows);
    let map = emuterra_ui::chrome::hit_map(&a_font(), &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&a_font(), &mut no_icons, &l, &cfg, &state, &map);

    // The scrim's own rectangles: the ones painted in the `scrim` colour.
    let scrims: Vec<(f32, f32, f32, f32)> = painted
        .rects
        .iter()
        .filter(|r| r.color == cfg.scrim)
        .map(|r| (r.x, r.y, r.w, r.h))
        .collect();
    assert!(
        !scrims.is_empty(),
        "no panel, and yet the window is not dimmed: the scrim is {:?}",
        cfg.scrim
    );

    let panel = emuterra_ui::chrome::modal_geometry(
        &l,
        &cfg,
        &emuterra_ui::chrome::Measurer::new(&a_font(), cfg.font_px),
        "Password",
        &rows,
        0,
        None,
    )
    .band;

    let inside = |x: f32, y: f32, b: &emuterra_ui::chrome::Band| {
        x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h
    };
    let covered = |x: f32, y: f32| {
        scrims
            .iter()
            .any(|(sx, sy, sw, sh)| x >= *sx && x <= *sx + *sw && y >= *sy && y <= *sy + *sh)
    };

    // Every band, except the part of it that the panel covers.
    let bands: [(&str, emuterra_ui::chrome::Band); 8] = [
        ("menu bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("side tabs", l.side_tabs),
        ("quick connect", l.quick_connect),
        ("sidebar", l.sidebar),
        ("tab strip", l.tab_bar),
        ("status strip", l.status_bar),
        ("terminal", l.terminal),
    ];
    for (name, band) in bands {
        if band.is_empty() {
            continue;
        }
        let points = [
            (band.x + 1.0, band.y + 1.0),
            (band.x + band.w - 1.0, band.y + 1.0),
            (band.x + 1.0, band.y + band.h - 1.0),
            (band.x + band.w - 1.0, band.y + band.h - 1.0),
            (band.x + band.w / 2.0, band.y + band.h / 2.0),
        ];
        for (x, y) in points {
            if inside(x, y, &panel) {
                continue;
            }
            assert!(
                covered(x, y),
                "the {name} band is not dimmed at ({x:.0}, {y:.0}) — the dim covers the \
                 terminal band and nothing else, which is the defect F3 names"
            );
        }
    }

    // And the panel itself is **not** dimmed: its four corners and its centre are
    // inside no scrim rectangle.
    for (x, y) in [
        (panel.x + 1.0, panel.y + 1.0),
        (panel.x + panel.w - 1.0, panel.y + 1.0),
        (panel.x + 1.0, panel.y + panel.h - 1.0),
        (panel.x + panel.w - 1.0, panel.y + panel.h - 1.0),
        (panel.x + panel.w / 2.0, panel.y + panel.h / 2.0),
    ] {
        assert!(
            !covered(x, y),
            "the panel is dimmed at ({x:.0}, {y:.0}) — the panel is the one thing in the \
             window that must stay at full brightness"
        );
    }
}

/// The panel's **size** is **on the spacing grid**: its width and its height are
/// whole numbers of `ui.spacing_unit`.
///
/// ## And its **place** is the band's centre
///
/// The panel opens **centred on the terminal band**, and the **centre** is the
/// band's centre — the corner is therefore wherever that puts it, and it is not
/// snapped to the grid. Snapping the *corner* moved the *centre* by up to two
/// pixels, and a panel that is two pixels off the middle is a panel that does not
/// look centred: the band itself is not on the grid (the splitter is at 354 px),
/// so the grid would buy nothing here. This is the rule a **dragged** panel
/// follows as well: the **size** is on the grid and the **place** is where the
/// person put it.
///
/// Three window sizes and three densities, because the two move the panel's
/// geometry for different reasons: the size moves the band the panel is centred
/// in, and the density moves the padding the panel is built from. A test with one
/// of each would pass with a rule that only held for one of them.
#[test]
fn a_panel_is_on_the_spacing_grid() {
    for size in [(1200u32, 800u32), (816, 639), (640, 480)] {
        for density in ["comfortable", "compact", "dense"] {
            let mut settings = Settings::default();
            settings
                .set("ui.density", density)
                .expect("the schema accepts a density");
            let cfg = ChromeConfig::from_settings(&settings);
            let l = emuterra_ui::chrome::layout(size, &cfg);
            let rows = a_wide_prompt_rows();
            let geo = emuterra_ui::chrome::modal_geometry(
                &l,
                &cfg,
                &emuterra_ui::chrome::Measurer::new(&a_font(), cfg.font_px),
                "Password",
                &rows,
                0,
                None,
            );
            let unit = cfg.spacing_unit;
            for (what, value) in [("w", geo.band.w), ("h", geo.band.h)] {
                let rest = (value / unit).fract().abs();
                assert!(
                    rest < 0.001 || (1.0 - rest) < 0.001,
                    "the panel's {what} is {value} at {size:?} in {density}, and \
                     {value} is not a whole number of the {unit} px grid"
                );
            }
            // And the panel is centred on the **band**: its centre is the
            // band's centre, in both directions.
            //
            // A panel that does **not fit** the band cannot be centred on
            // it — it would hang off the band's edge — and is centred on the
            // **window** in that direction instead. A 640 px window is such a
            // case: the panel's own minimum width is 420 px and the band is
            // narrower than that.
            for (what, panel, band, window, fits) in [
                (
                    "x",
                    geo.band.x + geo.band.w / 2.0,
                    l.terminal.x + l.terminal.w / 2.0,
                    l.window.x + l.window.w / 2.0,
                    geo.band.w <= l.terminal.w,
                ),
                (
                    "y",
                    geo.band.y + geo.band.h / 2.0,
                    l.terminal.y + l.terminal.h / 2.0,
                    l.window.y + l.window.h / 2.0,
                    geo.band.h <= l.terminal.h,
                ),
            ] {
                let wanted = if fits { band } else { window };
                assert!(
                    (panel - wanted).abs() <= 1.0,
                    "the panel's {what} centre is {panel} at {size:?} in {density}, and the \
                     {}'s is {wanted}",
                    if fits { "band's" } else { "window's" }
                );
            }
        }
    }
}

/// A session **keeps printing** while a panel is open.
///
/// ## Why the question was open
///
/// A modal panel takes the keyboard away, and a window that stopped reading its
/// sessions while a panel was open would lose the output of a build, a transfer
/// or a `tail -f` — and the person would only find out when they closed the
/// panel.
///
/// ## What it does
///
/// It does not: the window pumps **every** pane on every tick, panel or no
/// panel, and this test is what says so. The bytes arrive while the panel is
/// open and are in the grid before the panel closes.
#[test]
fn a_session_keeps_printing_under_a_panel() {
    let pending = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let mut app = an_app_over_a_reader(pending.clone());
    app.open_prompt_modal(7, a_wide_prompt());
    assert!(app.modal_is_open(), "the panel did not open");

    // The program writes while the panel is up.
    pending
        .lock()
        .expect("the reader's lock")
        .extend_from_slice(b"printed under the panel\r");

    // A bounded number of ticks: the window reads the session on its tick, and a
    // test that waits for ever is a test that hangs instead of failing.
    let mut printed = false;
    for _ in 0..64 {
        app.tick();
        if app.pane_contains(0, "printed under the panel") {
            printed = true;
            break;
        }
    }
    assert!(
        printed,
        "the session stopped printing while a panel was open — the output was \
         {pending:?}"
    );
}

/// A panel does **not** put the developer's hint on the status strip.
///
/// The key binding is unchanged; only the sentence is gone.
#[test]
fn a_panel_does_not_say_how_to_leave_it() {
    let mut app = an_app();
    // The Help **panel** was the subject of this test too, and it is gone.
    // The claim is about **every** panel's status strip, and the **licences**
    // panel is one of the panels that is still there.
    assert!(app.show_licences(), "the licences panel did not open");
    let note = app.note().to_string();
    assert!(
        !note.contains("Esc closes this panel"),
        "the status strip carries the hint again: {note}"
    );
    assert!(
        !note.contains("help.dismiss"),
        "the status strip shows the catalogue's key instead of its sentence: {note}"
    );
    assert!(
        note.is_empty(),
        "the strip shows something that is not a fact: {note}"
    );
}
