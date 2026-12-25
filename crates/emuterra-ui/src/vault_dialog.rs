//! The design's **master password** panel.
//!
//! ## Why this is not in [`crate::prompt`]
//!
//! Because it is a panel with **rules in the drawing**, like the two host-key
//! panels in [`crate::host_key_dialog`] and the password panel in
//! [`crate::password_dialog`]:
//!
//! * a vault that is being **created** asks for the password **twice**, and the
//!   second field is only drawn when it is needed — a field that is always
//!   there would ask a person to type a password they did not have to type;
//! * the reason the last attempt was refused is the **first** row, because a
//!   person who typed a wrong master password and is asked again has to be told
//!   why before they read anything else;
//! * **No row of this panel is a help row**: the reason the vault is asked for
//!   **now** and the path of the file the master password unlocks are what make
//!   the question answerable. Both stay drawn with the help off. The reason
//!   sits at **row 0** before the heading when there is no refusal to lead
//!   with: converting it would not only shrink the panel, it would silently
//!   change what the panel leads with;
//! * the master password is in a **masked** field, and the value never leaves
//!   the field except as a [`emuterra_secrets::Secret`].
//!
//! ## The default is the positive answer
//!
//! The same rule as the password panel and for the same reason: nothing has to
//! be confirmed here, and a default of Cancel would put the wrong button under
//! the caret of the field the person is about to type into.
//!
//! ## What the panel does **not** do
//!
//! It does not compare the two passwords. The **store** does, because the store
//! is what knows whether the file is being created — and a panel that compared
//! them would have to be told the answer, which is one more fact to keep in
//! step.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{
    PromptId, PromptRequest, CANCEL, MASTER_REPEAT_VALUE, MASTER_VALUE, REMEMBER_VALUE, UNLOCK,
};

/// The panel for the design's master password question.
pub fn vault_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::VaultUnlock {
        path,
        create,
        last_error,
        reason,
    } = request
    else {
        return not_a_vault_question(id);
    };

    let mut rows = Vec::with_capacity(6);
    // The reason first, when there is one — the same rule as the password panel.
    if let Some(reason) = last_error {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Error,
            text: refusal_text(reason),
        });
    }
    // **Why** the vault is asked for, before the question itself. It is
    // a `Text` row and **not** a `Help` one: the purpose is what
    // makes the question answerable, and with no refusal to lead it is row 0 —
    // a row the help toggle hides would change what the panel leads with.
    if let Some(reason) = reason {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Accent,
            text: reason.clone(),
        });
    }
    rows.push(ModalRow::Heading(if *create {
        tr!("vault-dialog.new-vault")
    } else {
        tr!("vault-dialog.locked")
    }));
    // **The path**, on a row of its own: the panel says where the password is
    // going, and a path in a heading would be cut in half by the panel's width.
    // It stays a `Text` row, like the passphrase
    // panel's fingerprint: the file is the **identity** of the question,
    // and a person unlocking a store has to see *which* vault with the help
    // off as well as on.
    rows.push(ModalRow::Labelled {
        label: tr!("vault-dialog.file-label"),
        value: path.clone(),
    });
    rows.push(ModalRow::Input {
        key: MASTER_VALUE.to_string(),
        label: tr!("vault-dialog.label-master"),
        field: Field::default().masked(true),
    });
    if *create {
        // The **second** field, only for a vault that does not exist yet: a
        // master password that is typed once is a password that can be typed
        // wrong, and the store asks for it twice.
        rows.push(ModalRow::Input {
            key: MASTER_REPEAT_VALUE.to_string(),
            label: tr!("vault-dialog.label-repeat"),
            field: Field::default().masked(true),
        });
    }
    // **Remember on this computer**: off by default, and only offered where
    // this computer can seal it. Where it cannot (a Linux without a keyring
    // that answers), the panel says why instead of drawing a box that would do
    // nothing (R3). The line under the box is a `Text` row and not `Help`:
    // what the choice exposes is a promise the person has to see with the help
    // off as well.
    match emuterra_secrets::remember::availability() {
        Ok(()) => {
            rows.push(ModalRow::Choice {
                key: REMEMBER_VALUE.to_string(),
                label: tr!("vault-dialog.remember"),
                selected: false,
            });
            rows.push(ModalRow::Help(tr!("vault-dialog.remember-note")));
        }
        Err(why) => rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!(
                "vault-dialog.remember-unavailable",
                "reason" => why.as_str()
            ),
        }),
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(
                UNLOCK,
                &if *create {
                    tr!("button-create")
                } else {
                    tr!("button-unlock")
                },
            )
            .primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        selected: 0,
    });

    Modal::new(tr!(TITLE), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The first line of the panel for the store's refusal: the two sentences of
/// the remembered master password are translated, every other refusal is the
/// store's own text.
fn refusal_text(reason: &str) -> String {
    match reason {
        emuterra_secrets::remember::REMEMBERED_REFUSED => tr!("vault-dialog.remembered-refused"),
        emuterra_secrets::remember::REMEMBERED_WRONG => tr!("vault-dialog.remembered-wrong"),
        other => other.to_string(),
    }
}

/// The panel for a request that is **not** a vault question.
///
/// The same reasoning as [`crate::password_dialog`]'s fallback: a panel that
/// was handed the wrong question says so and refuses, and does not `panic!` —
/// a panic would take the window down over a mistake made somewhere else.
fn not_a_vault_question(id: PromptId) -> Modal {
    Modal::new(
        tr!(NOT_A_VAULT_QUESTION),
        vec![
            ModalRow::Text(tr!(NOT_A_VAULT_QUESTION_BODY)),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The catalogue key of the vault panel's title.
const TITLE: &str = "vault-dialog.title";

/// The catalogue key of the fallback panel's title.
const NOT_A_VAULT_QUESTION: &str = "vault-dialog.not-a-vault-question";

/// The catalogue key of the fallback panel's one line.
const NOT_A_VAULT_QUESTION_BODY: &str = "vault-dialog.not-a-vault-question-body";
