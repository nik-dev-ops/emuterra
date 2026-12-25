//! The design's keyboard-interactive panel: **one field per prompt**. **One
//! field per prompt**.
//!
//! ## Why this is not in [`crate::prompt`]
//!
//! Because it is a panel with **rules in the drawing**, like the two host-key
//! panels in [`crate::host_key_dialog`] and the password panel in
//! [`crate::password_dialog`]:
//!
//! * **one field per prompt**, in the server's order, and a prompt the server
//!   said not to echo is **masked** — the field says so and nothing else;
//! * the "use the saved password" button is drawn **only** when the saved
//!   password may be offered, and it is the **only** way a saved password
//!   enters the exchange.
//!
//! ## The default is Connect, and that is the opposite of the host-key dialog
//!
//! A keyboard-interactive exchange has nothing to confirm: the person reached
//! the panel by clicking a host, and a default of Cancel would put the wrong
//! button under the caret of the field they are about to type into.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::{
    kbdint_value_key, PromptId, PromptRequest, CANCEL, CONNECT, REMEMBER_VALUE, USE_SAVED,
};

/// The panel for the design's keyboard-interactive exchange.
///
/// ## The rows, in order
///
/// The heading (who is asking), the server's own instruction (its words, not
/// ours), **one field per prompt**, and the buttons. The instruction is on a
/// row of its own because it is the server's sentence and it can be long: a
/// panel that cuts it in half says something the server did not say.
pub fn kbdint_dialog(id: PromptId, request: &PromptRequest) -> Modal {
    let PromptRequest::KeyboardInteractive {
        host,
        port,
        user,
        name,
        instruction,
        prompts,
        saved_password_offered,
        remember_offered,
        remember_default,
        stored_where,
        host_key_just_accepted,
    } = request
    else {
        return not_a_keyboard_interactive_question(id);
    };

    let mut rows = Vec::with_capacity(prompts.len() + 5);
    rows.push(ModalRow::Labelled {
        label: tr!("host-key.host-label"),
        value: format!("{user}@{host}:{port}"),
    });
    // The server's **name** and its **instruction** are one line under the
    // target: the name alone was a stray word on a row of
    // its own, and the two are one thing the server said about the exchange.
    // The row is a **labelled** one — a form row like every other — because
    // the server's own words are not a sentence of this program.
    let server_line = match (name.trim(), instruction.trim()) {
        ("", "") => None,
        (name, "") => Some(name.to_string()),
        ("", instruction) => Some(instruction.to_string()),
        (name, instruction) => Some(format!("{name} — {instruction}")),
    };
    if let Some(line) = server_line {
        rows.push(ModalRow::Labelled {
            label: tr!("kbdint-dialog.server").to_string(),
            value: line,
        });
    }
    for (index, prompt) in prompts.iter().enumerate() {
        rows.push(ModalRow::Input {
            key: kbdint_value_key(index),
            // The prompt's **words** are shown as the server sent them, as a
            // **form label**: the trailing colon every prompt ends with is
            // dropped, because no other form label carries one. The length is bounded by the engine's guard, so it
            // cannot be the panel's problem to shorten it.
            label: prompt
                .prompt
                .trim_end()
                .trim_end_matches(':')
                .trim_end()
                .to_string(),
            // `masked(true)` when the server said the answer is not echoed.
            // The mask changes the **drawing** and nothing else: the caret is
            // still a character index and every edit is still byte-safe
            // (`field.rs`).
            field: Field::default().masked(!prompt.echo),
        });
    }
    // It is drawn **only** when the exchange has a secret in it to keep: the
    // question carries that fact, so the panel cannot offer to remember a username,
    // and a box that promises what the rule refuses — or a rule that refuses while
    // the box says otherwise — is the silent answer the owner met when the same host
    // asked again on the next connect.
    if *remember_offered {
        rows.push(ModalRow::Choice {
            key: REMEMBER_VALUE.to_string(),
            label: tr!("password-dialog.remember"),
            selected: *remember_default,
        });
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
    } else if *host_key_just_accepted {
        // Nothing may be offered, and still nothing is withheld: the answer will be
        // kept for this session only, and the person reading the panel is the one who
        // has to know that.
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!("password-dialog.host-key-warning"),
        });
    }

    let mut buttons = Vec::new();
    if *saved_password_offered {
        // The button is the **only** way the saved password enters. It is
        // not drawn when the setting says it may not be offered, and it
        // never fills a field in.
        buttons.push(ModalButton::new(USE_SAVED, tr!("kbdint-dialog.use-saved")));
    }
    // **Send** is the action the panel exists for: the answer goes back to
    // the server with it.
    buttons.push(ModalButton::new(CONNECT, tr!("kbdint-dialog.send")).primary());
    buttons.push(ModalButton::new(CANCEL, tr!("button-cancel")));
    rows.push(ModalRow::Buttons {
        buttons,
        // The **first** button is the default: "Send", or "Use the saved
        // password" when it is offered — see the module docs for why this is
        // not Cancel.
        selected: 0,
    });

    Modal::new(
        tr!("kbdint-dialog.title-for", "host" => host.as_str()),
        rows,
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The panel for a request that is **not** a keyboard-interactive question.
///
/// The same reasoning as [`crate::host_key_dialog`]'s fallback: both builders
/// take a `&PromptRequest` — the transport type — and one of them can be
/// handed the wrong one. The answer is a panel that says so and refuses, and
/// **not** a `panic!`, which would take the window down over a mistake made
/// somewhere else.
fn not_a_keyboard_interactive_question(id: PromptId) -> Modal {
    Modal::new(
        tr!(NOT_A_KEYBOARD_INTERACTIVE_QUESTION),
        vec![
            ModalRow::Text(tr!(NOT_A_KEYBOARD_INTERACTIVE_QUESTION_BODY)),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new(CANCEL, tr!("button-cancel"))],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(id))
}

/// The catalogue key of the fallback panel's title.
const NOT_A_KEYBOARD_INTERACTIVE_QUESTION: &str = "kbdint-dialog.not-a-question";

/// The catalogue key of the fallback panel's one line.
const NOT_A_KEYBOARD_INTERACTIVE_QUESTION_BODY: &str = "kbdint-dialog.not-a-question-body";
