//! The design's two agent panels: the **forwarding** question and the
//! **`AddKeysToAgent`** question.
//!
//! ## The forwarding panel is the one with a **risk** in it
//!
//! Forwarding the agent hands a **signing oracle** to the remote host: a
//! program running there can sign with the person's keys for as long as the
//! session lasts, and it can ask the agent to sign **anything**. That is why
//! the panel
//!
//! * **names the host** — the answer is about that machine and nobody else;
//! * **says what it exposes**, in words, on a row of its own — and that row
//!   is a `Text` row and **never** a `Help` one: the sentence **is** the
//!   consent. A panel whose risk line the help toggle can hide is a bare
//!   yes/no to a permission nobody described, and a warning that can be
//!   hidden is a warning that will not be read. The `AddKeysToAgent` panel's
//!   `leave-body` row is the same kind of sentence and is treated the same way,
//!   and its path row is the identity of the question — the vault panel's
//!   rule (see `vault_dialog`);
//!
//! ## The `AddKeysToAgent` panel is the same shape
//!
//! It asks whether a key may be **left in the local agent** — a smaller
//! exposure than the forwarding, and the same kind of question: a fact about
//! the person's machine that only the person can decide. Its default is
//! Cancel as well.

use emuterra_session::tr;

use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{PromptId, PromptRequest, CANCEL, FORWARD_AGENT, LEAVE_IN_AGENT};

/// The panel for the design's forwarding question.
pub fn agent_forward_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::AgentForward { host } = request else {
        return not_this_question(id, "agent-forward.what-forwarding");
    };

    let rows = vec![
        ModalRow::Heading(tr!("agent-forward.heading", "host" => host.as_str())),
        // **The risk, in words.** The sentence is the answer to "what does
        // this allow", and it is on a row of its own so that it is not cut in
        // half by the panel's width. It stays a `Text` row and is never a
        // `Help` one: it is the warning the *Forward* button needs
        // an answer to, and it is there with the help off as well as on.
        ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!("agent-forward.risk"),
        },
        ModalRow::Buttons {
            buttons: vec![
                // **Forward the agent** is the action the panel exists for:
                // the accent fill says which button answers the question.
                ModalButton::new(FORWARD_AGENT, tr!("agent-forward.forward")).primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            // **Cancel** — the default of every question whose wrong answer
            // costs something.
            selected: 1,
        },
    ];

    Modal::new(tr!("agent-forward.title"), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for the design's `AddKeysToAgent` question.
pub fn add_keys_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::AddKeysToAgent { path } = request else {
        return not_this_question(id, "agent-forward.what-add-keys");
    };

    let rows = vec![
        ModalRow::Heading(tr!("agent-forward.leave-heading")),
        // The path is the identity of the question and the body is its
        // warning — both `Text` rows and never `Help` ones (the
        // module doc's rule), so the panel says what it leaves and where
        // with the help off as well as on.
        ModalRow::Labelled {
            label: tr!("agent-forward.key-label"),
            value: path.clone(),
        },
        ModalRow::Text(tr!("agent-forward.leave-body")),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new(LEAVE_IN_AGENT, tr!("agent-forward.leave")).primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            selected: 1,
        },
    ];

    Modal::new(tr!("agent-forward.add-title"), rows).with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for a request that is **not** the question the builder draws.
///
/// The same reasoning as the password panel's fallback: both builders take a
/// `&PromptRequest` — the transport type — and one of them can be handed the
/// wrong one. The answer is a panel that says so and refuses.
fn not_this_question(id: PromptId, what: &str) -> Modal {
    Modal::new(
        tr!("agent-forward.not-this-question"),
        vec![
            ModalRow::Text(tr!(
                "agent-forward.not-this-question-body",
                "what" => tr!(what).as_str()
            )),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}
