//! The design's passphrase panel.
//!
//! ## Why this is not in [`crate::prompt`]
//!
//! Because it is a panel with **rules in the drawing**, like the password
//! panel beside it:
//!
//! * the "remember the passphrase" row is drawn **only** when the policy
//!   allows it, and the sentence that says where it would go is the **help
//!   line** under it — still one row of its own, so it is not cut in half by
//!   the panel's width, and the kind that hides it with the shared help
//!   toggle;
//! * the reason the previous attempt failed is the **first** row, because a
//!   person who has typed a wrong passphrase and is asked again has to be told
//!   why before they read anything else;
//! * the **fingerprint** is on a row of its own, because "the key" is not an
//!   answer and two encrypted keys in one session are two questions — and the
//!   path and fingerprint rows are deliberately **not** `Help` rows, unlike
//!   the attempts and stored-in notes: they are the subject of the question,
//!   *which key is being unlocked*, and a person comparing two keys needs to
//!   read them with the help toggle off as well as on.
//!
//! ## The default is the positive answer
//!
//! The same reasoning as the password panel and for the same reason: nothing
//! has to be confirmed here. A person who reached this panel is already
//! opening a key, and a default of Cancel would put the wrong button under
//! the caret of the field they are about to type into.
//!
//! ## What is **not** in the panel
//!
//! The passphrase itself is never a row: the field is **masked**, and the
//! panel's own projection carries the mask and not the value — the same rule
//! as the password panel (`field.rs`).

use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{PromptId, PromptRequest, CANCEL, PASSPHRASE_VALUE, REMEMBER_VALUE, UNLOCK};

/// The panel for the design's passphrase question.
pub fn passphrase_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::Passphrase {
        path,
        fingerprint,
        attempts_left,
        remember_offered,
        remember_default,
        stored_where,
        last_error,
    } = request
    else {
        return not_a_passphrase_question(id);
    };

    let mut rows = Vec::with_capacity(8);
    // The reason first, when there is one — the same rule as the password
    // panel, and for the same reason.
    if let Some(reason) = last_error {
        let text = if reason.trim() == "wrong passphrase" {
            tr!("passphrase-dialog.wrong-passphrase")
        } else {
            reason.clone()
        };
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Error,
            text,
        });
    }
    // **The key's own state**, not the title again: the title bar already says
    // the goal, and `Modal::new` drops a *leading* heading that repeats it — so
    // until this row had a sentence of its own, a panel that led with a failure
    // reason drew the title twice, once in the bar and once in the body. The
    // vault panel's heading is the same kind of row.
    rows.push(ModalRow::Labelled {
        label: tr!("passphrase-dialog.file-label"),
        value: path.clone(),
    });
    // The fingerprint is on a row of its own: it is the **store's** key, and a
    // person comparing two keys needs to see it — as a `Text` row and not a
    // `Help` one, so the row stays with the help toggle off.
    rows.push(ModalRow::Text(tr!("host-key.fingerprint-label")));
    rows.push(ModalRow::Code(fingerprint.clone()));
    // `masked(true)` changes `Field::display` and nothing else: the caret is
    // still a character index and every edit is still byte-safe (`field.rs`).
    rows.push(ModalRow::Input {
        key: PASSPHRASE_VALUE.to_string(),
        label: tr!("passphrase-dialog.label"),
        field: Field::default().masked(true),
    });
    // The attempts sentence is a **note** under its field — `crate::prompt` names
    // it that — so it is a `Help` row: the shared help toggle
    // hides this note together with the stored-in line under the choice, while
    // the field, its label and the key identity above stay.
    rows.push(ModalRow::Help(tr_counted!(
        crate::prompt::ATTEMPTS_LEFT_KEYS,
        *attempts_left as usize,
        "count" => &attempts_left.to_string()
    )));
    if *remember_offered {
        rows.push(ModalRow::Choice {
            key: REMEMBER_VALUE.to_string(),
            label: tr!("passphrase-dialog.remember"),
            selected: *remember_default,
        });
        // **The help line under the choice**.
        // The sentence is the answer to "where does this go" — so it keeps its
        // own line, in the kind that wraps it under the field column and hides
        // it with the shared help toggle.
        rows.push(ModalRow::Help(tr!(
            "prompt.stored-in",
            "where" => &crate::host_details_dialog::store_word(stored_where)
        )));
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(UNLOCK, tr!("button-unlock")).primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        // The positive answer — see the module docs.
        selected: 0,
    });

    Modal::new(tr!("passphrase-dialog.title"), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for a request that is **not** a passphrase question.
///
/// The same reasoning as the password panel's fallback: both builders take a
/// `&PromptRequest` — the transport type — and one of them can be handed the
/// wrong one. The answer is a panel that says so and refuses, and **not** a
/// `panic!`, which would take the window down over a mistake made somewhere
/// else.
fn not_a_passphrase_question(id: PromptId) -> Modal {
    Modal::new(
        tr!("passphrase-dialog.not-a-passphrase-question"),
        vec![
            ModalRow::Text(tr!("passphrase-dialog.not-a-passphrase-question-body")),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}
