//! The **masked panel** a program over the socket asks the person in.
//!
//! ## Why this is a panel and not a line on the status strip
//!
//! Because the answer is a **secret**, and a secret must not be typed where
//! anybody can see it. The panel's field is **masked** (`Field::masked`), the
//! same field the password panel uses, and the value leaves the panel as a
//! [`emuterra_secrets::Secret`] — whose `Debug` is `«redacted»` — so it is
//! never printed into a test failure or a log line.
//!
//! ## What the panel says
//!
//! * **the program's own prompt**, verbatim: it is what the program that
//!   asked will recognise, and a person who is asked twice by two programs
//!   must be able to tell them apart;
//! * **one masked field**, and a **second** one when the request says the
//!   answer is to be typed twice.
//!
//! ## The two fields must agree
//!
//! A secret that is typed twice and does not match is **not** an answer: it is
//! a typo, and a program that received the first half of a mistyped password
//! would send it to a server. The comparison is in
//! [`crate::prompt::prompt_reply`], and a mismatch is a **refusal** — the
//! panel's own answer is "no", and the caller asks again.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{PromptId, PromptRequest, CANCEL, CONNECT, SECRET_REPEAT_VALUE, SECRET_VALUE};

/// The panel for a program's question about a secret.
pub fn secret_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::Secret { prompt, confirm } = request else {
        return not_a_secret_question(id);
    };

    let mut rows = Vec::with_capacity(5);
    rows.push(ModalRow::Heading(tr!("secret-dialog.title")));
    // The program's own words, verbatim. A person who is asked by two
    // programs must be able to tell the two questions apart, and the program
    // that asked is the one that will recognise its own prompt.
    rows.push(ModalRow::Text(prompt.clone()));
    rows.push(ModalRow::Input {
        key: SECRET_VALUE.to_string(),
        label: tr!("secret-dialog.label"),
        field: Field::default().masked(true),
    });
    if *confirm {
        rows.push(ModalRow::Input {
            key: SECRET_REPEAT_VALUE.to_string(),
            label: tr!("secret-dialog.repeat"),
            field: Field::default().masked(true),
        });
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(CONNECT, tr!("secret-dialog.answer")).primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        // **The answer is the default**, and the reason is the password
        // panel's: the person reached this panel to type something, and a
        // default of *Cancel* would put the wrong choice under the caret of
        // the field they are about to type into.
        selected: 0,
    });

    Modal::new(tr!(TITLE), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for a request that is **not** a secret question.
///
/// The same reasoning as [`crate::password_dialog`]'s fallback: the builder
/// takes the transport type, and one of them can be handed the wrong one. The
/// answer is a panel that says so and refuses — and not a `panic!`, which
/// would take the window down over a mistake made somewhere else.
fn not_a_secret_question(id: PromptId) -> Modal {
    Modal::new(
        tr!(NOT_A_SECRET_QUESTION),
        vec![
            ModalRow::Text(tr!(NOT_A_SECRET_QUESTION_BODY)),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The catalogue key of the panel's title.
const TITLE: &str = "secret-dialog.title";

/// The catalogue key of the fallback panel's title.
const NOT_A_SECRET_QUESTION: &str = "secret-dialog.not-a-secret-question";

/// The catalogue key of the fallback panel's one line.
const NOT_A_SECRET_QUESTION_BODY: &str = "secret-dialog.not-a-secret-question-body";
