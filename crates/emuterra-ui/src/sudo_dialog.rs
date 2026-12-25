//! The **sudo password** panel of the Files browser.
//!
//! *Password for sudo on web-1*: one masked field, an optional *Remember* row
//! and the two answers. It is the password panel's sibling and keeps its rules:
//! the reason of a failed attempt comes first, the field has the keyboard from
//! the first frame, and the default button is the answer.
//!
//! The value leaves the panel as a `Secret` (see `prompt_reply`) and is in no
//! label, no status line and no log.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{PromptId, PromptRequest, CANCEL, CONNECT, PASSWORD_VALUE, REMEMBER_VALUE};

/// The panel for the sudo password question.
pub fn sudo_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::SudoPassword {
        host,
        user,
        remember_offered,
        stored_where,
        last_error,
    } = request
    else {
        return Modal::new(
            tr!("password-dialog.not-a-password-question"),
            vec![ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            }],
        )
        .with_purpose(ModalPurpose::Prompt(id));
    };
    let mut rows = Vec::with_capacity(6);
    if let Some(reason) = last_error {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Error,
            text: reason.clone(),
        });
    }
    rows.push(ModalRow::Text(tr!("sudo-dialog.account", "user" => user)));
    rows.push(ModalRow::Input {
        key: PASSWORD_VALUE.to_string(),
        label: tr!("password-dialog.label"),
        field: Field::default().masked(true),
    });
    if *remember_offered {
        rows.push(ModalRow::Choice {
            key: REMEMBER_VALUE.to_string(),
            label: tr!("sudo-dialog.remember"),
            selected: false,
        });
        rows.push(ModalRow::Help(tr!(
            "prompt.stored-in",
            "where" => &crate::host_details_dialog::store_word(stored_where)
        )));
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(CONNECT, tr!("sudo-dialog.answer")).primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        selected: 0,
    });
    Modal::new(tr!("sudo-dialog.title", "host" => host), rows)
        .with_purpose(ModalPurpose::Prompt(id))
}
