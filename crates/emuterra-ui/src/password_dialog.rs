//! The design's password panel.
//!
//! ## Why this is not in [`crate::prompt`]
//!
//! Because it is a panel with **rules in the drawing**, like the two host-key
//! panels in [`crate::host_key_dialog`]:
//!
//! * the "remember the password" row is drawn **only** when the policy allows it,
//!   and the sentence that says where the password would go is the **help line**
//!   under it — still one row of its own, so it is not cut in half by the panel's
//!   width, and the kind that hides it with the shared help toggle;
//! * the reason the previous attempt failed is the **first** row, because a person
//!   who has typed a wrong password and is asked again has to be told why before
//!   they read anything else;
//! * the field has the **keyboard** from the first frame — a person who clicked a
//!   host should be able to type at once.
//!
//! ## The three answers, and only two of them are answers
//!
//! The third row — the masked field — is not an answer but the **thing being asked
//! about**, and `Enter` in it is the same answer as "Connect".
//! `crate::prompt::prompt_reply` is where that mapping lives, and it is the same
//! mapping for both keys, so a dialog that drew a third button would not need a
//! third arm there.
//!
//! ## The default is Connect, and that is the opposite of the host-key dialog
//!
//! A password prompt has nothing to confirm: the person reached the panel by
//! clicking a host, and a default of Cancel would put the wrong button under the
//! caret of the field they are about to type into.

use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{PromptId, PromptRequest, CANCEL, CONNECT, PASSWORD_VALUE, REMEMBER_VALUE};

/// The panel for the design's password question.
pub fn password_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::Password {
        host,
        port,
        user,
        attempts_left,
        remember_offered,
        remember_default,
        stored_where,
        last_error,
        host_key_just_accepted,
    } = request
    else {
        return not_a_password_question(id);
    };

    let mut rows = Vec::with_capacity(7);
    // The reason first, when there is one. It is a **text** row and not a heading:
    // the heading is the name of the host, and a person who has seen two headings
    // in a row reads the first one and stops. It is also **not a
    // `Help` row**: the reason is the one row that changes what the person should
    // do, and a row the help toggle can hide is a reason that will not be read.
    if let Some(reason) = last_error {
        let text = if reason.trim() == "wrong password" {
            tr!("password-dialog.wrong-password")
        } else {
            reason.clone()
        };
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Error,
            text,
        });
    }
    rows.push(ModalRow::Labelled {
        label: tr!("host-key.host-label"),
        value: format!("{user}@{host}:{port}"),
    });
    // `masked(true)`, which changes `Field::display` and nothing else: the caret is
    // still a character index and every edit is still byte-safe (`field.rs`).
    rows.push(ModalRow::Input {
        key: PASSWORD_VALUE.to_string(),
        label: tr!("password-dialog.label"),
        field: Field::default().masked(true),
    });
    // The attempts sentence is a **note** under its field — `crate::prompt` names
    // it that — so it is a `Help` row: the shared help toggle
    // hides this note together with the stored-in line under the choice, while
    // the field, its label and the identity above stay.
    rows.push(ModalRow::Help(tr_counted!(
        crate::prompt::ATTEMPTS_LEFT_KEYS,
        *attempts_left as usize,
        "count" => &attempts_left.to_string()
    )));
    if *remember_offered {
        rows.push(ModalRow::Choice {
            key: REMEMBER_VALUE.to_string(),
            label: tr!("password-dialog.remember"),
            selected: *remember_default,
        });
        // **The line under the choice**, and there is
        // exactly one of it. Normally it answers "where does this go", in the kind
        // of row the shared help toggle hides.
        if *host_key_just_accepted {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: tr!("password-dialog.host-key-warning"),
            });
        } else {
            rows.push(ModalRow::Help(tr!(
                "prompt.stored-in",
                "where" => &crate::host_details_dialog::store_word(stored_where)
            )));
        }
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(CONNECT, tr!("button-connect")).primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        // **The one dialog whose default is not Cancel** — see the module docs.
        selected: 0,
    });

    Modal::new(tr!(TITLE), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for a request that is **not** a password question.
///
/// The same reasoning as [`crate::host_key_dialog`]'s fallback: both builders take
/// a `&PromptRequest` — the transport type, which has three variants — and one of
/// them can be handed the wrong one. The answer is a panel that says so and
/// refuses, and **not** a `panic!`, which would take the window down over a
/// mistake made somewhere else.
fn not_a_password_question(id: PromptId) -> Modal {
    Modal::new(
        tr!(NOT_A_PASSWORD_QUESTION),
        vec![
            ModalRow::Text(tr!(NOT_A_PASSWORD_QUESTION_BODY)),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The catalogue key of the password panel's title.
const TITLE: &str = "password-dialog.title";

/// The catalogue key of the fallback panel's title.
const NOT_A_PASSWORD_QUESTION: &str = "password-dialog.not-a-password-question";

/// The catalogue key of the fallback panel's one line.
const NOT_A_PASSWORD_QUESTION_BODY: &str = "password-dialog.not-a-password-question-body";
