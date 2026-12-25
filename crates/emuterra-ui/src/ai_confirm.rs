//! The **confirmation panel** an MCP tool's text is shown in before it reaches
//! a live session.
//!
//! ## What the panel says, and why each line is there
//!
//! * the **tool's name** — a person is being asked about `send_input`, and a
//!   panel that does not name the asking tool is a question with no author;
//! * the **text, verbatim** — the same bytes the tool would send, on a row of
//!   their own: no ellipsis, no normalisation, no line ending added. The panel
//!   draws it through the shared **visible renderer** (SEC-B-2): a carriage
//!   return, ESC, bidi override or zero-width character is a mark or a
//!   `<U+XXXX>` name a person can read, while the bytes the transport sends
//!   stay the original string. The test is that the recording transport saw
//!   nothing before *Allow* and exactly this after;
//! * the **host** the text would go to — an empty host is a **local** session,
//!   and the panel says so instead of drawing a blank;
//! * the sentence that **nothing has been sent yet**, so the moment between
//!   reading and allowing is not mistaken for an after-the-fact notice.
//!
//! ## The default button is *Refuse*
//!
//! The keyboard's `Enter` lands on the button that types **nothing**. A panel
//! whose default is *Allow* is one keystroke away from running text the person
//! never read, which is the same rule the host-key dialogs follow ("by
//! default: refused") and the reason [`crate::prompt::prompt_reply`] treats
//! every answer but *Allow* as a refusal.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::prompt::PromptId;

/// The button key that sends the text and remembers the panel's rule until the
/// agent disconnects.
pub const ALLOW_SESSION: &str = "ai-confirm-allow-session";
/// The button key that sends the text and remembers the panel's rule for this
/// host for good.
pub const ALLOW_ALWAYS: &str = "ai-confirm-allow-always";
/// The button key that **sends** the text, this once.
pub const ALLOW: &str = "ai-confirm-allow";
/// The button key that refuses, and the panel's default.
pub const REFUSE: &str = "ai-confirm-refuse";

/// Whether the tool **types into a session**.
///
/// The panel says *"wants to type into a session"* only for these two, because
/// it is true only for them: every other `Ask` — a read, a session change — is
/// a request about the window's resources and gets the other heading. A panel
/// that said "type" over a read would be a warning about the wrong act.
fn types_into_a_session(tool: &str) -> bool {
    matches!(
        tool,
        "send_input" | "send_key" | "run_command" | "run_in_session"
    )
}

/// The confirmation panel: the tool, its exact text (or its request) and the
/// host.
pub fn confirm_dialog(id: PromptId, tool: &str, text: &str, host: &str) -> Modal {
    confirm_dialog_with_reason(id, tool, text, host, "")
}

/// The confirmation panel with the **command rule** that made the question
/// (`Destructive: rm`), as a labelled row above the exact text. An empty
/// reason draws no row.
pub fn confirm_dialog_with_reason(
    id: PromptId,
    tool: &str,
    text: &str,
    host: &str,
    reason: &str,
) -> Modal {
    confirm_dialog_with_rule(id, tool, text, host, reason, "")
}

/// The confirmation panel whose answer may be **remembered** as `rule`.
///
/// The rule is on the panel ("Remember as: cargo test"), because a person who
/// allows a thing for good has to see how much that is. An empty rule offers
/// this once only: a new host and a destructive command are always asked about.
pub fn confirm_dialog_with_rule(
    id: PromptId,
    tool: &str,
    text: &str,
    host: &str,
    reason: &str,
    rule: &str,
) -> Modal {
    let host = if host.trim().is_empty() {
        tr!("ai-confirm.local")
    } else {
        host.to_string()
    };
    let types = types_into_a_session(tool);
    let mut rows = vec![
        ModalRow::Heading(if types {
            tr!("ai-confirm.heading")
        } else {
            tr!("ai-confirm.heading-request")
        }),
        // The tool and the host are a **labelled** pair each: the word in the
        // label column and the name in the control column — the person reads
        // *what* asks and *where* it asks from, and the exact text stays the
        // row alone below them.
        ModalRow::Labelled {
            label: tr!("ai-confirm.tool"),
            value: tool.to_string(),
        },
        ModalRow::Labelled {
            label: tr!("ai-confirm.host"),
            value: host,
        },
    ];
    if !reason.trim().is_empty() {
        // The rule behind the question, above the exact text: "Destructive:
        // rm".
        rows.push(ModalRow::Labelled {
            label: tr!("ai-confirm.reason"),
            value: reason.to_string(),
        });
    }
    if !rule.is_empty() {
        rows.push(ModalRow::Labelled {
            label: tr!("ai-confirm.remember"),
            value: match rule.strip_prefix("tool:") {
                Some(name) => tr!("ai-confirm.remember-tool", "tool" => name),
                None => rule.to_string(),
            },
        });
    }
    // From the narrowest answer to the widest, and the refusal at the end.
    let mut buttons = Vec::new();
    if !rule.is_empty() {
        buttons.push(ModalButton::new(
            ALLOW_SESSION,
            tr!("ai-confirm.allow-session"),
        ));
        buttons.push(ModalButton::new(
            ALLOW_ALWAYS,
            tr!("ai-confirm.allow-always"),
        ));
    }
    let refuse_at = buttons.len();
    buttons.push(ModalButton::new(REFUSE, tr!("ai-confirm.refuse")));
    // **Allow** is the action the panel exists for — and it is **not** the
    // default: *Refuse* stays the answer a stray `Enter` gives.
    buttons.push(ModalButton::new(ALLOW, tr!("ai-confirm.allow")).primary());
    rows.extend([
        // **The exact text in a labelled, read-only, multi-line box.** It is
        // data and not a label: it wraps by character where a word is too wide
        // (nothing is cut) and scrolls when it is long. It is drawn through the
        // **visible renderer** (SEC-B-2): a carriage return, ESC, a bidi
        // override or a zero-width character is a mark or a name a person can
        // read, never an invisible byte that acts on the shell. The raw string
        // still travels to the session unchanged.
        ModalRow::Input {
            key: "ai-confirm-text".to_string(),
            label: if types {
                tr!("ai-confirm.exact")
            } else {
                tr!("ai-confirm.request")
            },
            field: Field::with_text(&emuterra_termcore::visible::render_visible(text))
                .multiline(4)
                .read_only(),
        },
        ModalRow::Help(tr!("ai-confirm.nothing-sent")),
        ModalRow::Buttons {
            buttons,
            // **Refuse is the default** — see the module's header.
            selected: refuse_at,
        },
    ]);
    // The keyboard starts on the buttons row (Refuse), not in the read-only box.
    let buttons_at = rows.len() - 1;
    Modal::new(
        if types {
            tr!("ai-confirm.title")
        } else {
            tr!("ai-confirm.title-request")
        },
        rows,
    )
    .with_focus(buttons_at)
    .with_purpose(ModalPurpose::Prompt(id))
}
