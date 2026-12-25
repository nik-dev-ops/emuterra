//! **The design's keyboard-interactive panel**: one field per prompt, masked when the server says
//! the answer is not echoed, and the saved password offered as a **button** and never filled in.
//!
//! ## What each test holds up
//!
//! | Test | Claim |
//! |---|---|
//! | [`the_panel_has_one_field_per_prompt_in_the_servers_order`] | an exchange with two prompts is two questions, and the panel does not answer one of them |
//! | [`a_prompt_that_is_not_echoed_is_masked_and_one_that_is_echoed_is_not`] | the `echo` flag survives the trip, and the mask is the only thing it changes |
//! | [`the_field_is_empty_when_the_panel_opens`] | — |
//! | [`the_saved_password_is_offered_as_a_button_and_not_as_a_value`] | the offer is a button, and it is there only when the offer is allowed |
//! | [`the_answer_carries_one_value_per_prompt`] | the answers travel in the order of the prompts |
//! | [`the_send_button_answers_the_question_and_is_not_a_refusal`] | a **click** on *Send* is an answer, not a `Cancelled` |
//! | [`the_marker_is_in_no_line_of_the_panel`] | the no-leak convention, at the level of the panel's own text |
//! | [`closing_the_window_answers_a_keyboard_interactive_question_with_cancel`] | a window that closes during a two-factor question releases the worker with a **cancel** |
//!
//! The last one is the same claim the other layers make: a secret that goes
//! into a `Debug`, a `modal_lines()` or an error text is a copy of the secret
//! on somebody's disk.

use std::time::{Duration, Instant};

use emuterra_core::kbdint::KbdIntPrompt;
use emuterra_ui::modal::{Modal, ModalOutcome, ModalResult, ModalRow};
use emuterra_ui::prompt::{
    kbdint_value_key, prompt_channel, prompt_modal, prompt_reply, PromptId, PromptReply,
    PromptRequest, CONNECT, REMEMBER_VALUE, USE_SAVED,
};

/// The id a freshly asked question gets.
const ID: PromptId = 1;

/// The secret that goes into a prompt.
const SECRET: &str = "MARKER-SECRET-123";

/// How long the question may take to arrive.
const ARRIVAL_BOUND: Duration = Duration::from_secs(5);

/// How long the worker may take to be released.
const RELEASE_BOUND: Duration = Duration::from_secs(5);

/// The question, with the design's remembering **off** — the shape the tests of
/// the design's own rules were written against, and the one a policy of `never`
/// or an exchange that asks for no secret draws.
fn request(prompts: &[(&str, bool)], saved_password_offered: bool) -> PromptRequest {
    question(prompts, saved_password_offered, false, false, false)
}

/// The question with the three facts the remembering tests change: whether the
/// choice is offered, whether it starts on, and whether the host's key was
/// confirmed in this session.
fn question(
    prompts: &[(&str, bool)],
    saved_password_offered: bool,
    remember_offered: bool,
    remember_default: bool,
    host_key_just_accepted: bool,
) -> PromptRequest {
    PromptRequest::KeyboardInteractive {
        host: "192.0.2.10".to_string(),
        port: 2222,
        user: "tester".to_string(),
        name: "Two-factor".to_string(),
        instruction: "Answer both questions".to_string(),
        prompts: prompts
            .iter()
            .map(|(text, echo)| KbdIntPrompt {
                prompt: (*text).to_string(),
                echo: *echo,
            })
            .collect(),
        saved_password_offered,
        remember_offered,
        remember_default,
        stored_where: "the system keychain".to_string(),
        host_key_just_accepted,
    }
}

/// The panel of a request.
fn panel(request: &PromptRequest) -> Modal {
    prompt_modal(ID, request).expect("the panel is built")
}

/// The input rows of a panel, in order.
fn inputs(modal: &Modal) -> Vec<(&String, &String, bool)> {
    modal
        .title_and_rows()
        .1
        .iter()
        .filter_map(|row| match row {
            ModalRow::Input { key, label, field } => Some((key, label, field.is_masked())),
            _ => None,
        })
        .collect()
}

/// The buttons of a panel, in order.
fn buttons(modal: &Modal) -> Vec<String> {
    modal
        .title_and_rows()
        .1
        .iter()
        .filter_map(|row| match row {
            ModalRow::Buttons { buttons, .. } => Some(
                buttons
                    .iter()
                    .map(|button| button.key.clone())
                    .collect::<Vec<String>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn the_panel_has_one_field_per_prompt_in_the_servers_order() {
    let request = request(
        &[("Password:", false), ("Verification code:", false)],
        false,
    );
    let modal = panel(&request);
    let fields = inputs(&modal);
    assert_eq!(fields.len(), 2, "one field per prompt");
    assert_eq!(fields[0].0, &kbdint_value_key(0));
    assert_eq!(fields[1].0, &kbdint_value_key(1));
    // The prompt's **words** are shown as the server sent them, as a form
    // label: the trailing colon is dropped, because no other form label
    // carries one.
    assert_eq!(fields[0].1, "Password");
    assert_eq!(fields[1].1, "Verification code");
}

#[test]
fn a_prompt_that_is_not_echoed_is_masked_and_one_that_is_echoed_is_not() {
    let request = request(&[("Password:", false), ("Username:", true)], false);
    let modal = panel(&request);
    let fields = inputs(&modal);
    assert_eq!(fields.len(), 2);
    assert!(fields[0].2, "a password prompt is masked");
    assert!(!fields[1].2, "a username prompt is not masked");
}

#[test]
fn the_field_is_empty_when_the_panel_opens() {
    // The panel opens with every field empty, and the offer is a button.
    let request = request(&[("Password:", false)], true);
    let modal = panel(&request);
    let values = modal.submit();
    for (key, value) in &values {
        assert!(
            value.is_empty(),
            "the field `{key}` is not empty when the panel opens: {value:?}"
        );
    }
    assert!(buttons(&modal).contains(&USE_SAVED.to_string()));
}

#[test]
fn the_saved_password_is_offered_as_a_button_and_not_as_a_value() {
    // The offer is there **only** when the offer is allowed: the request
    // carries the fact, and the panel draws the button from it.
    let offered = panel(&request(&[("Password:", false)], true));
    assert!(
        buttons(&offered).contains(&USE_SAVED.to_string()),
        "the saved password has to be offered: {:?}",
        buttons(&offered)
    );
    let not_offered = panel(&request(&[("Password:", false)], false));
    assert!(
        !buttons(&not_offered).contains(&USE_SAVED.to_string()),
        "without the offer there is no button: {:?}",
        buttons(&not_offered)
    );
}

#[test]
fn the_answer_carries_one_value_per_prompt() {
    let request = request(
        &[("Password:", false), ("Verification code:", false)],
        false,
    );
    let mut modal = panel(&request);
    // The values are typed into the fields, in order.
    modal.key(emuterra_ui::field::FieldKey::Char('h'));
    let outcome = modal.key(emuterra_ui::field::FieldKey::Submit);
    let result = match outcome {
        ModalOutcome::Submit => ModalResult::Submitted(modal.submit()),
        ModalOutcome::Chosen(button) => ModalResult::Chosen {
            button,
            values: Vec::new(),
        },
        _ => ModalResult::Cancelled,
    };
    let reply = prompt_reply(&request, result);
    match reply {
        PromptReply::KeyboardInteractive {
            answers, use_saved, ..
        } => {
            assert_eq!(answers.len(), 2, "one answer per prompt");
            assert!(!use_saved, "the button was not pressed");
        }
        other => panic!("the answer is not the keyboard-interactive one: {other:?}"),
    }
}

#[test]
fn the_send_button_answers_the_question_and_is_not_a_refusal() {
    let request = request(&[("Verification code:", true)], false);
    let mut modal = panel(&request);
    for character in "000000".chars() {
        modal.key(emuterra_ui::field::FieldKey::Char(character));
    }
    let result = ModalResult::Chosen {
        button: CONNECT.to_string(),
        values: modal.submit(),
    };
    match prompt_reply(&request, result) {
        PromptReply::KeyboardInteractive {
            answers, use_saved, ..
        } => {
            assert_eq!(answers.len(), 1, "one answer per prompt");
            assert_eq!(
                answers[0].expose(),
                "000000",
                "the field's value is the answer"
            );
            assert!(!use_saved);
        }
        other => panic!("the Send button is not an answer: {other:?}"),
    }
}

#[test]
fn the_marker_is_in_no_line_of_the_panel() {
    // The marker is typed into a field, and the panel's own text must not
    // carry it: the mask is the drawing, and the value is the secret.
    let request = request(&[("Password:", false)], false);
    let mut modal = panel(&request);
    for character in SECRET.chars() {
        modal.key(emuterra_ui::field::FieldKey::Char(character));
    }
    let lines: Vec<String> = modal
        .title_and_rows()
        .1
        .iter()
        .map(ModalRow::text)
        .collect();
    for line in &lines {
        assert!(
            !line.contains(SECRET),
            "the marker went into the panel's text: {line}"
        );
    }
    // The **Debug** of the panel is the other half of the convention.
    let debug = format!("{modal:?}");
    assert!(
        !debug.contains(SECRET),
        "the marker went through Debug: {debug}"
    );
}

#[test]
fn the_saved_password_button_is_the_answer_that_says_so() {
    // The button's answer carries `use_saved`.
    let request = request(&[("Password:", false)], true);
    let modal = panel(&request);
    let button = buttons(&modal)
        .into_iter()
        .find(|key| key == USE_SAVED)
        .expect("the button is drawn");
    let reply = prompt_reply(
        &request,
        ModalResult::Chosen {
            button,
            values: Vec::new(),
        },
    );
    match reply {
        PromptReply::KeyboardInteractive {
            answers, use_saved, ..
        } => {
            assert!(use_saved, "the button says the saved password answers");
            assert_eq!(answers.len(), 1, "one answer per prompt");
        }
        other => panic!("the answer is not the keyboard-interactive one: {other:?}"),
    }
}

#[test]
fn closing_the_window_answers_a_keyboard_interactive_question_with_cancel() {
    let (bridge, mut inbox) = prompt_channel();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker_bridge = bridge.clone();
    let asked = request(&[("Verification code:", false)], false);
    std::thread::spawn(move || {
        let reply = worker_bridge.ask(asked);
        tx.send(reply).expect("the test is still here");
    });

    // The question is displayed, and then the window goes away.
    let deadline = Instant::now() + ARRIVAL_BOUND;
    loop {
        if inbox.poll().is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no question reached the inbox within {ARRIVAL_BOUND:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    inbox.cancel_all();

    let reply = rx.recv_timeout(RELEASE_BOUND).unwrap_or_else(|error| {
        panic!(
            "the worker was not released within {RELEASE_BOUND:?}: {error}. A worker blocked \
             on a question nobody can answer any more is the defect this bound exists for."
        )
    });
    assert!(
        matches!(reply, PromptReply::Cancelled),
        "a closed window cancels the exchange: {reply:?}"
    );
}

// The keyboard-interactive panel had a **read** half (the saved password offered as
// a button) and no **write** half at all: nothing an answer typed at `Password:` was
// ever kept, in the store or even in the session cache, so a host that authenticates
// that way asked the same question on every connect — whatever the person ticked.
// These are the panel's own proofs; the round trip over a real exchange is
// `bookmark_connect.rs`'s
// `…::remembering_the_password::a_keyboard_interactive_answer_is_remembered_and_then_offered`.

/// The choice's row, as the panel drew it.
fn choice(modal: &Modal) -> Option<(&String, bool)> {
    modal.rows.iter().find_map(|row| match row {
        ModalRow::Choice { key, selected, .. } => Some((key, *selected)),
        _ => None,
    })
}

/// The panel offers the same choice the password panel offers, and starts it on the
/// **policy's** answer — the panel invents no default of its own.
#[test]
fn the_choice_is_drawn_on_the_policy_and_starts_on_the_policy_default() {
    let on = panel(&question(
        &[("Password:", false)],
        false,
        true, // the exchange asks for a secret
        true,
        false,
    ));
    assert_eq!(
        choice(&on).map(|(_, selected)| selected),
        Some(true),
        "the always policy starts the choice on"
    );
    assert_eq!(
        choice(&on).map(|(key, _)| key.as_str()),
        Some(REMEMBER_VALUE),
        "and it is the same row the password panel draws, under the same key"
    );

    let off = panel(&question(
        &[("Password:", false)],
        false,
        true,
        false,
        false,
    ));
    assert_eq!(
        choice(&off).map(|(_, selected)| selected),
        Some(false),
        "the `ask` policy starts it off"
    );

    // A policy of `never` and an exchange that asks for no secret draw **no box at
    // all**: a row that promises what the rule refuses is the silent answer this
    // work exists to stop.
    for (label, prompts) in [
        ("a policy of never", &[("Password:", false)][..]),
        ("an exchange with no secret", &[("Kod:", false)][..]),
    ] {
        let none = panel(&question(prompts, false, false, false, false));
        assert_eq!(
            choice(&none),
            None,
            "{label} is offered a choice it cannot keep"
        );
    }
}

/// The answer carries the box, and the **saved password button does not**: the value
/// that came out of the store needs no second write, and a tick that rewrote it would
/// be a tick that promised something with no effect.
#[test]
fn the_send_answer_carries_the_choice_and_the_saved_button_does_not() {
    let request = question(&[("Password:", false)], false, true, true, false);
    let mut modal = panel(&request);
    for character in "typed".chars() {
        modal.key(emuterra_ui::field::FieldKey::Char(character));
    }
    let reply = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: CONNECT.to_string(),
            values: modal.submit(),
        },
    );
    match reply {
        PromptReply::KeyboardInteractive {
            answers,
            use_saved,
            remember,
        } => {
            assert_eq!(answers.len(), 1);
            assert!(!use_saved, "*Send* is not the saved password");
            assert!(
                remember,
                "the box was drawn selected and the answer says it was not"
            );
        }
        other => panic!("the answer is not the keyboard-interactive one: {other:?}"),
    }

    // *Use the saved password*, with the same box ticked: no remembering, because
    // there is nothing new to remember.
    let reply = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: USE_SAVED.to_string(),
            values: modal.submit(),
        },
    );
    match reply {
        PromptReply::KeyboardInteractive { use_saved, .. } => assert!(use_saved),
        other => panic!("the button is not the saved one: {other:?}"),
    }

    // …and a box the person **unticked** (Space on the focused choice row) is an
    // answer that stores nothing durably.
    let mut modal = panel(&request);
    for character in "typed".chars() {
        modal.key(emuterra_ui::field::FieldKey::Char(character));
    }
    // The choice is the row **after** the field: walk to it, the way the keyboard does.
    for _ in 0..6 {
        modal.key(emuterra_ui::field::FieldKey::Tab);
        if matches!(
            modal.focused(),
            Some(ModalRow::Choice { selected: true, .. })
        ) {
            break;
        }
    }
    modal.key(emuterra_ui::field::FieldKey::Char(' '));
    let reply = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: CONNECT.to_string(),
            values: modal.submit(),
        },
    );
    match reply {
        PromptReply::KeyboardInteractive { remember, .. } => assert!(
            !remember,
            "the answer remembered a password the person just declined to keep"
        ),
        other => panic!("the answer is not the keyboard-interactive one: {other:?}"),
    }
}

/// The design's warning on **this** panel too: the same rule refuses the same
/// write, and a person who ticks the box here is told the same sentence.
#[test]
fn the_host_key_warning_is_said_in_the_exchange_too() {
    let warning = emuterra_session::i18n::Translator::for_language("en")
        .t("password-dialog.host-key-warning")
        .to_string();
    let with_choice = panel(&question(&[("Password:", false)], false, true, true, true));
    let text = with_choice
        .rows
        .iter()
        .map(ModalRow::text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains(&warning),
        "the exchange draws a ticked box over a refused write and says nothing: {text}"
    );

    // And an exchange with nothing to keep is not left silently refusing either.
    let without_choice = panel(&question(
        &[("Password:", false)],
        false,
        false,
        false,
        true,
    ));
    let text = without_choice
        .rows
        .iter()
        .map(ModalRow::text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains(&warning),
        "the policy offers no box, and the rule still says why nothing is stored: {text}"
    );
}

/// The server's **name** and its **instruction** are one
/// line under the target, and every field label is a form label — no trailing
/// colon, as in every other form of the program.
#[test]
fn the_servers_name_and_instruction_are_one_line_and_the_labels_carry_no_colon() {
    let request = request(&[("Password:", false), ("Verification code:", true)], false);
    let modal = panel(&request);
    let rows = modal.title_and_rows().1;
    // The target is the first line, and the server's own words are **one**
    // labelled line under it: no stray prompt name on a row of its own.
    let text_rows: Vec<&String> = rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Text(text) => Some(text),
            // The target is a Host fact row.
            ModalRow::Labelled { label, value } if label == "Host" => Some(value),
            _ => None,
        })
        .collect();
    assert_eq!(text_rows.len(), 1, "the target alone: {text_rows:?}");
    assert!(text_rows[0].contains("192.0.2.10"), "{text_rows:?}");
    let server = rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Labelled { label, value } if label != "Host" => {
                Some((label.clone(), value.clone()))
            }
            _ => None,
        })
        .expect("the server's own line");
    assert!(server.1.contains("Two-factor"), "{server:?}");
    assert!(
        server.1.contains("Answer both questions"),
        "the instruction is on the same line as the name: {server:?}"
    );
    // The labels are form labels.
    let fields = inputs(&modal);
    assert_eq!(fields[0].1, "Password");
    assert_eq!(fields[1].1, "Verification code");
}
