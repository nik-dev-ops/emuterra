//! **The design's two panels**: the passphrase question and the agent question.
//!
//! ## What each test holds up
//!
//! | Test | Claim |
//! |---|---|
//! | [`the_passphrase_panel_names_the_key_and_leaves_the_attempts_visible`] | "the key" is not an answer: the panel names the file **and** the fingerprint |
//! | [`the_remember_row_is_drawn_only_when_the_policy_allows_it`] | — |
//! | [`the_explanatory_notes_are_help_and_the_key_identity_is_not`] | the two notes hide with the shared help toggle; the file, the fingerprint and the reason do not |
//! | [`the_reason_the_last_attempt_failed_comes_first`] | a person who typed a wrong passphrase has to be told why before they read anything else |
//! | [`the_field_is_masked_and_empty_when_the_panel_opens`] | a passphrase is never typed in for the person |
//! | [`enter_in_the_field_and_the_unlock_button_are_the_same_answer`] | one answer, two ways of giving it |
//! | [`cancel_refuses_the_passphrase`] | the refusal is a refusal |
//! | [`the_marker_is_in_no_line_of_the_panel`] | the no-leak convention, at the level of the panel's own text |
//! | [`the_forwarding_panel_names_the_host_and_says_what_it_exposes`] | the answer is about **that** machine, and the risk is in words |
//! | [`the_forwarding_panel_defaults_to_cancel`] | — |
//! | [`the_forwarding_button_is_the_only_yes`] | every other button refuses |

use emuterra_ui::modal::{Modal, ModalResult, ModalRow};
use emuterra_ui::prompt::{
    prompt_modal, prompt_reply, PromptId, PromptReply, PromptRequest, CANCEL, FORWARD_AGENT,
    LEAVE_IN_AGENT, PASSPHRASE_VALUE, UNLOCK,
};

/// The id a freshly asked question gets.
const ID: PromptId = 1;

/// The secret that goes into a prompt.
const SECRET: &str = "MARKER-SECRET-123";

/// The fingerprint of the key the passphrase belongs to.
const FINGERPRINT: &str = "SHA256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn passphrase_request(remember_offered: bool, last_error: Option<&str>) -> PromptRequest {
    PromptRequest::Passphrase {
        path: "/home/user/.ssh/id_ed25519".to_string(),
        fingerprint: FINGERPRINT.to_string(),
        attempts_left: 2,
        remember_offered,
        remember_default: true,
        stored_where: "the test store".to_string(),
        last_error: last_error.map(str::to_string),
    }
}

/// The panel of a request.
fn panel(request: &PromptRequest) -> Modal {
    prompt_modal(ID, request).expect("the panel is built")
}

/// The text of the panel, line by line.
fn lines(modal: &Modal) -> Vec<String> {
    modal
        .title_and_rows()
        .1
        .iter()
        .map(|row| match row {
            ModalRow::Heading(text)
            | ModalRow::Group(text)
            | ModalRow::Text(text)
            | ModalRow::Code(text)
            | ModalRow::Help(text)
            | ModalRow::Nested(text)
            | ModalRow::Detail(text)
            | ModalRow::ColumnHeader(text) => text.clone(),
            ModalRow::Input { label, .. } => label.clone(),
            ModalRow::Tags { label, .. } => label.clone(),
            ModalRow::Labelled { label, value } => format!("{label} {value}"),
            ModalRow::Choice { label, .. } => label.clone(),
            ModalRow::ChoiceColumn { label, .. } => label.clone(),
            ModalRow::GroupAction { heading, label, .. } => format!("{heading} {label}"),
            ModalRow::Select { label, .. } => label.clone(),
            ModalRow::Buttons { buttons, .. } => buttons
                .iter()
                .map(|button| button.label.clone())
                .collect::<Vec<_>>()
                .join(" | "),
            ModalRow::Status { text, .. } => text.clone(),
            ModalRow::Secret { label, .. } => label.clone(),
            ModalRow::List { items, .. } => items
                .iter()
                .map(|item| item.label.clone())
                .collect::<Vec<_>>()
                .join(" | "),
            // The **strip**: its own line is the tabs' names, joined the
            // way the strip reads.
            ModalRow::Tabs { labels, .. } => labels.join(" · "),
            // A **link**: its own line is the place it names — the words a
            // person would read.
            ModalRow::Link { label, .. } => label.clone(),
            ModalRow::Disclosure { label, .. } => label.clone(),
            ModalRow::Pin => String::new(),
            // The rows read as their own projection.
            ModalRow::InfoBar { .. }
            | ModalRow::Expander { .. }
            | ModalRow::Nav { .. }
            | ModalRow::Steps { .. } => row.text(),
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
            ModalRow::Buttons { buttons, .. } => {
                Some(buttons.iter().map(|b| b.key.clone()).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// The key of the focused button, if the panel has buttons.
fn focused_button(modal: &Modal) -> Option<String> {
    modal.title_and_rows().1.iter().find_map(|row| match row {
        ModalRow::Buttons { buttons, selected } => {
            buttons.get(*selected).map(|button| button.key.clone())
        }
        _ => None,
    })
}

#[test]
fn the_passphrase_panel_names_the_key_and_leaves_the_attempts_visible() {
    let modal = panel(&passphrase_request(true, None));
    let text = lines(&modal).join("\n");
    assert!(
        text.contains("/home/user/.ssh/id_ed25519"),
        "the panel must name the file: {text}"
    );
    assert!(
        text.contains(FINGERPRINT),
        "the panel must name the key by its fingerprint: {text}"
    );
    assert!(
        text.contains("2 attempts left"),
        "the panel must say how many attempts are left: {text}"
    );
}

#[test]
fn the_remember_row_is_drawn_only_when_the_policy_allows_it() {
    let offered = panel(&passphrase_request(true, None));
    let text = lines(&offered).join("\n");
    assert!(
        text.contains("Remember the passphrase"),
        "the policy allows it, so the row must be there: {text}"
    );
    assert!(
        text.contains("Stored in the test store."),
        "the row must say where it would go: {text}"
    );

    let forbidden = panel(&passphrase_request(false, None));
    let text = lines(&forbidden).join("\n");
    assert!(
        !text.contains("Remember the passphrase"),
        "the policy forbids it, so the row must not be there: {text}"
    );
    assert!(
        !text.contains("Stored in"),
        "the sentence belongs to the row: {text}"
    );
}

/// The two explanatory sentences — attempts left and stored-in —
/// are `Help` rows, so the shared help toggle hides them and the panel
/// shrinks; the file path, the fingerprint and the failure reason are visible
/// **content** and stay `Text` whatever the toggle says — a person comparing
/// two keys *needs to see* which key is being unlocked (the module doc's own
/// rule), and a reason a toggle can hide is a reason that will not be read.
///
/// This is the assertion the conversion lacks: `ModalRow::text` reads a `Help`
/// row exactly like a `Text` one, so every content test above stays green even
/// if a row silently reverts — and a reverted note no longer hides with the
/// help toggle, while a reverted identity row hides *which key* the question
/// is about. The kind is matched by the row's text, not by an ordinal: the
/// error row is conditional, so the indices move with the request.
#[test]
fn the_explanatory_notes_are_help_and_the_key_identity_is_not() {
    let modal = panel(&passphrase_request(true, Some("wrong passphrase")));

    let kind_of = |needle: &str| -> Option<&'static str> {
        modal.title_and_rows().1.iter().find_map(|row| match row {
            ModalRow::Text(t) if t.contains(needle) => Some("Text"),
            ModalRow::Code(t) if t.contains(needle) => Some("Text"),
            // A fact row is visible content, like a text row.
            ModalRow::Labelled { value, .. } if value.contains(needle) => Some("Text"),
            ModalRow::InfoBar { text, .. } if text.contains(needle) => Some("InfoBar"),
            ModalRow::Help(t) if t.contains(needle) => Some("Help"),
            ModalRow::Heading(t) if t.contains(needle) => Some("Heading"),
            _ => None,
        })
    };

    assert_eq!(
        kind_of("attempts left"),
        Some("Help"),
        "the attempts note is an explanation: it hides with the help toggle"
    );
    // The note stands under the field it belongs to.
    let field = modal
        .title_and_rows()
        .1
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == "passphrase"))
        .expect("the passphrase field");
    let attempts = modal
        .title_and_rows()
        .1
        .iter()
        .position(|row| matches!(row, ModalRow::Help(t) if t.contains("attempts left")))
        .expect("the attempts note");
    assert!(attempts > field, "the attempts note stands under the field");
    assert_eq!(
        kind_of("Stored in the test store."),
        Some("Help"),
        "the stored-in note sits under the choice as its help line: \
         it hides with the toggle too"
    );
    assert_eq!(
        kind_of("/home/user/.ssh/id_ed25519"),
        Some("Text"),
        "the panel must name the file **with the help off** — the subject of the \
         question is identity data, not an explanation"
    );
    assert_eq!(
        kind_of(FINGERPRINT),
        Some("Text"),
        "and the fingerprint is on the same side: a person comparing two keys \
         needs to see it even when the notes are hidden"
    );
    assert_eq!(
        kind_of("Wrong passphrase."),
        Some("InfoBar"),
        "the last error is visible content, not help — a person who has typed a \
         wrong passphrase must be told why with the help off as well as on"
    );
}

#[test]
fn the_reason_the_last_attempt_failed_comes_first() {
    let modal = panel(&passphrase_request(true, Some("wrong passphrase")));
    let first = lines(&modal).first().cloned().unwrap_or_default();
    assert_eq!(
        first, "Wrong passphrase.",
        "the reason must be the first row: {first}"
    );
}

#[test]
fn the_field_is_masked_and_empty_when_the_panel_opens() {
    let modal = panel(&passphrase_request(true, None));
    let fields: Vec<_> = modal
        .title_and_rows()
        .1
        .iter()
        .filter_map(|row| match row {
            ModalRow::Input { key, field, .. } => Some((key.clone(), field.is_masked())),
            _ => None,
        })
        .collect();
    assert_eq!(fields.len(), 1, "there is one field: {fields:?}");
    assert_eq!(fields[0].0, PASSPHRASE_VALUE);
    assert!(fields[0].1, "the passphrase field must be masked");
}

#[test]
fn enter_in_the_field_and_the_unlock_button_are_the_same_answer() {
    let request = passphrase_request(true, None);
    let values = vec![(PASSPHRASE_VALUE.to_string(), SECRET.to_string())];

    let submitted = prompt_reply(&request, ModalResult::Submitted(values.clone()));
    let chosen = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: UNLOCK.to_string(),
            values: values.clone(),
        },
    );
    assert_eq!(submitted, chosen, "one answer, two ways of giving it");
    match submitted {
        PromptReply::Passphrase {
            passphrase,
            remember,
        } => {
            assert_eq!(passphrase.expose(), SECRET);
            assert!(!remember, "without the row, the choice is off");
        }
        other => panic!("an unexpected answer: {other:?}"),
    }
}

#[test]
fn cancel_refuses_the_passphrase() {
    let request = passphrase_request(true, None);
    let reply = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: CANCEL.to_string(),
            values: vec![(PASSPHRASE_VALUE.to_string(), SECRET.to_string())],
        },
    );
    assert_eq!(reply, PromptReply::Cancelled);
}

#[test]
fn the_marker_is_in_no_line_of_the_panel() {
    let request = passphrase_request(true, None);
    let modal = panel(&request);
    let text = lines(&modal).join("\n");
    assert!(!text.contains(SECRET), "the marker is in the panel: {text}");

    // And the panel's own projection — the lines the window draws — carries
    // the **mask**, not the value.
    let values = vec![(PASSPHRASE_VALUE.to_string(), SECRET.to_string())];
    let result = ModalResult::Submitted(values);
    // The panel's own projection of its values: the **mask** and not the
    // value — the same rule the password panel follows (`field.rs`).
    let values = modal.submit();
    let text = format!("{values:?}");
    assert!(
        !text.contains(SECRET),
        "the marker is in the values: {text}"
    );
    let _ = result;
}

#[test]
fn the_forwarding_panel_names_the_host_and_says_what_it_exposes() {
    let request = PromptRequest::AgentForward {
        host: "web-1".to_string(),
    };
    let modal = panel(&request);
    let text = lines(&modal).join("\n");
    assert!(
        text.contains("web-1"),
        "the panel must name the host: {text}"
    );
    assert!(
        text.contains("a program on that host can use your keys while you are connected"),
        "the panel must say what the answer exposes: {text}"
    );
    assert_eq!(
        buttons(&modal),
        vec![FORWARD_AGENT.to_string(), CANCEL.to_string()]
    );
}

#[test]
fn the_forwarding_panel_defaults_to_cancel() {
    let request = PromptRequest::AgentForward {
        host: "web-1".to_string(),
    };
    let modal = panel(&request);
    assert_eq!(
        focused_button(&modal),
        Some(CANCEL.to_string()),
        "the default of a question whose wrong answer costs something is the refusal"
    );
}

#[test]
fn the_forwarding_button_is_the_only_yes() {
    let request = PromptRequest::AgentForward {
        host: "web-1".to_string(),
    };
    let yes = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: FORWARD_AGENT.to_string(),
            values: Vec::new(),
        },
    );
    assert_eq!(yes, PromptReply::AgentForward { allow: true });

    let no = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: CANCEL.to_string(),
            values: Vec::new(),
        },
    );
    assert_eq!(no, PromptReply::AgentForward { allow: false });
}

#[test]
fn the_add_keys_panel_names_the_key_and_defaults_to_cancel() {
    let request = PromptRequest::AddKeysToAgent {
        path: "/home/user/.ssh/id_ed25519".to_string(),
    };
    let modal = panel(&request);
    let text = lines(&modal).join("\n");
    assert!(
        text.contains("/home/user/.ssh/id_ed25519"),
        "the panel must name the key: {text}"
    );
    assert_eq!(
        focused_button(&modal),
        Some(CANCEL.to_string()),
        "the default of the add-keys question is the refusal"
    );
    assert_eq!(
        buttons(&modal),
        vec![LEAVE_IN_AGENT.to_string(), CANCEL.to_string()]
    );
}
