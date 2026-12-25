//! **`OSC 52` — the clipboard from the other end**.
//!
//! ## What this module is
//!
//! The **decision** and the **confirmation panel** for a program that asked
//! the terminal to change the clipboard.
//!
//! ## Why the decision is here and not in the engine
//!
//! Because the answer needs three things the engine does not have: the
//! **clipboard** (which lives in the window), the **person** (who has to
//! confirm, because a server that can silently change the clipboard can
//! replace what the person pastes somewhere else), and the **policy** (the
//! settings). The engine's half is [`emuterra_termcore::osc52`]: it decodes
//! the payload and applies the cap, and it hands the request over.
//!
//! ## The rules, and where each one is
//!
//! * **The cap is applied to the encoded length, before the decode** — in the
//!   engine, and it is why the engine holds the number.
//! * **A write is confirmed unless the person turned the confirmation off**
//!   (`terminal.osc52_require_confirm`).
//! * **A read is refused** unless `terminal.osc52_allow_read` says otherwise,
//!   and even then it is answered only on a **focused** window: a clipboard
//!   read is a leak of the local clipboard to the server, and a window that
//!   does not have the focus is a window whose person is not looking.
//! * **A selection this terminal does not have is ignored** — but the
//!   window **says so**, because a program that asked and got nothing is
//!   something a person can report.
//!
//! ## Every outcome has a sentence
//!
//! The status strip says what happened in **every** case, including the
//! refusals and their sizes. A clipboard request that vanished without a word
//! is the outcome this whole module exists to prevent.

use emuterra_session::tr;
use emuterra_session::Settings;
use emuterra_termcore::osc52::{Osc52Request, Osc52Selection};

use crate::modal::{Modal, ModalButton, ModalRow};

/// The panel's title, and the heading it draws.
pub const TITLE: &str = "osc52.title";

/// The key of the **Accept** button — take the clipboard.
pub const ACCEPT: &str = "accept";
/// The key of the **Cancel** button — leave the clipboard alone.
pub const CANCEL: &str = "cancel";

/// How many characters of the payload the panel shows.
///
/// The payload is a **decision**, and a decision needs enough of the text to
/// be made on. Eighty characters is enough to see what it is and short
/// enough to read at a glance.
pub const PREVIEW_CHARS: usize = 80;

/// What the window may do with an `OSC 52` request.
///
/// The three settings, read by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Osc52Policy {
    /// The cap on the **encoded** payload (`terminal.osc52_max_bytes`).
    ///
    /// The **same number** the engine holds, and the engine's is the one
    /// that matters: it is the one applied before the decoding. This copy is
    /// here so the window can say *how much* was refused.
    pub max_bytes: usize,
    /// Whether a write is confirmed (`terminal.osc52_require_confirm`).
    pub require_confirm: bool,
    /// Whether a read is answered at all (`terminal.osc52_allow_read`).
    pub allow_read: bool,
}

impl Osc52Policy {
    /// The schema's defaults, for a window that was **not** given any settings.
    ///
    /// The same name and the same reason as
    /// [`crate::paste_dialog::PasteConfig::default_for_tests`]: a `Default` on
    /// this type would be a second definition of "no configuration", sitting
    /// next to [`Osc52Policy::from_settings`] and the schema's own defaults.
    pub fn default_for_tests() -> Osc52Policy {
        Osc52Policy::from_settings(&Settings::default())
    }

    /// Reads the three keys, with the schema's own defaults for any that are
    /// absent.
    pub fn from_settings(settings: &Settings) -> Osc52Policy {
        Osc52Policy {
            max_bytes: settings
                .get_int("terminal.osc52_max_bytes")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_i64("terminal.osc52_max_bytes")
                })
                .max(0) as usize,
            require_confirm: settings
                .get_bool("terminal.osc52_require_confirm")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_bool("terminal.osc52_require_confirm")
                }),
            allow_read: settings
                .get_bool("terminal.osc52_allow_read")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_bool("terminal.osc52_allow_read")
                }),
        }
    }
}

/// What the window does with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Osc52Outcome {
    /// The clipboard is set to the payload.
    Write,
    /// The person is asked first.
    Ask,
    /// The payload is over the cap and was **never decoded**.
    RefuseTooLarge,
    /// A read was refused — the person did not allow it, or the window does
    /// not have the focus.
    RefuseRead,
    /// Nothing to do: the selection is one this terminal does not have, or
    /// the payload was not base64.
    Ignore,
}

/// The decision, and the rules behind it.
///
/// ## The rules
///
/// 1. **A payload over the cap is refused**, and it was **never decoded** —
///    the engine applied the cap before the decoding, and the number the
///    window compares is the *encoded* length.
/// 2. **A selection this terminal does not have is ignored** — but the window
///    says so.
/// 3. **A read is refused** unless `terminal.osc52_allow_read` allows it, and
///    **even then only on a focused window** — the window's focus is the
///    argument, and it is passed in.
/// 4. **A write is confirmed** unless `terminal.osc52_require_confirm` was
///    turned off.
///
/// The order matters: the cap is checked **first**, because a payload over it
/// was never decoded and there is nothing to confirm.
pub fn osc52_decision(request: &Osc52Request, policy: &Osc52Policy, focused: bool) -> Osc52Outcome {
    if request.payload_len > policy.max_bytes {
        return Osc52Outcome::RefuseTooLarge;
    }
    match request.selection {
        Osc52Selection::Other => Osc52Outcome::Ignore,
        Osc52Selection::Read => {
            if policy.allow_read && focused {
                // A read that is answered is a write of the clipboard's text
                // **to the program**, which is the same kind of act as the
                // write below: the clipboard's contents are changing hands.
                Osc52Outcome::Write
            } else {
                Osc52Outcome::RefuseRead
            }
        }
        Osc52Selection::Clipboard | Osc52Selection::Primary => {
            if request.data.is_none() {
                // The payload was within the cap and was **not** decoded: it
                // was not base64.
                return Osc52Outcome::Ignore;
            }
            if policy.require_confirm {
                Osc52Outcome::Ask
            } else {
                Osc52Outcome::Write
            }
        }
    }
}

/// The sentence the status strip shows for an outcome.
///
/// **Every** outcome has one, including the refusals — and the refusal for a
/// payload that was too big **names the size**, because "the clipboard
/// request was refused" does not tell a person whether the server sent four
/// kilobytes or four hundred.
pub fn outcome_note(outcome: Osc52Outcome, request: &Osc52Request, policy: &Osc52Policy) -> String {
    match outcome {
        Osc52Outcome::Write => match request.selection {
            Osc52Selection::Read => tr!("osc52.server-given-clipboard"),
            _ => {
                tr!("osc52.clipboard-set-from-server", "bytes" => &request.payload_len.to_string())
            }
        },
        Osc52Outcome::Ask => tr!("osc52.ask", "bytes" => &request.payload_len.to_string()),
        Osc52Outcome::RefuseTooLarge => too_large_note(request, policy),
        Osc52Outcome::RefuseRead => {
            tr!("osc52.refuse-read")
        }
        Osc52Outcome::Ignore => match request.selection {
            Osc52Selection::Other => {
                tr!("osc52.no-selection")
            }
            _ => tr!("osc52.not-base64"),
        },
    }
}

/// The sentence for a refusal that was too big, with the **limit** the person
/// configured.
pub fn too_large_note(request: &Osc52Request, policy: &Osc52Policy) -> String {
    tr!("osc52.too-large", "bytes" => &request.payload_len.to_string(), "limit" => &policy.max_bytes.to_string())
}

/// The panel that asks the person about a clipboard write.
///
/// ## The rules
///
/// * **Cancel is the default.** A panel whose default is *Accept* is a panel
///   where a stray `Enter` hands the clipboard to whatever asked for it.
/// * **The body is one sentence** (who asks, how many bytes go on the
///   clipboard) **and a short read-only monospace preview**: the first line of
///   the text, ellipsised, control characters escaped. The person decides from
///   the text, so it is shown on a row of its own and never inside the
///   sentence.
pub fn modal(request: &Osc52Request) -> Modal {
    // The sentence, then a short **read-only monospace preview** of what the
    // server wants to write: the person decides from the text, not only from
    // its size.
    // The sentence is body text (a fact the person decides on), and the
    // preview is a **labelled read-only one-line box** in the monospace face,
    // so it is plainly the payload and not a second sentence.
    let mut rows = vec![
        ModalRow::Text(size_line(request.payload_len)),
        ModalRow::Input {
            key: "osc52-preview".to_string(),
            label: tr!("osc52.text-label"),
            field: crate::field::Field::with_text(&preview_line(request))
                .multiline(1)
                .read_only(),
        },
    ];

    let buttons = vec![
        // **Accept** is the action the panel exists for.
        ModalButton::new(ACCEPT, tr!("button-accept")).primary(),
        ModalButton::new(CANCEL, tr!("button-cancel")),
    ];
    let cancel = buttons
        .iter()
        .position(|b| b.key == CANCEL)
        .unwrap_or(buttons.len() - 1);
    rows.push(ModalRow::Buttons {
        buttons,
        // **Cancel is the default**: a stray `Enter` must not hand the
        // clipboard to whatever asked for it.
        selected: cancel,
    });

    // The keyboard starts on Cancel, not in the preview box.
    let buttons_at = rows.len() - 1;
    // The sentence is the **question's subject**: body text, never the muted
    // intro line.
    Modal::new_with_first_row(
        tr!("osc52.title-for"),
        rows,
        crate::modal::FirstRowKind::Question,
    )
    .with_focus(buttons_at)
    .with_help_kind("osc52-modal")
}

/// The size of the payload, in the words a person reads.
pub fn size_line(bytes: usize) -> String {
    if bytes < 1024 {
        return tr!("osc52.size", "bytes" => &bytes.to_string());
    }
    let kb = bytes as f64 / 1024.0;
    tr!(
        "osc52.size-kb",
        "bytes" => &bytes.to_string(),
        "kb" => &format!("{kb:.1}")
    )
}

/// The first [`PREVIEW_CHARS`] characters of the payload, escaped.
///
/// The escaping is the same one the paste analyser uses
/// ([`emuterra_termcore::paste::excerpt_of`]): every character a terminal
/// would not draw becomes `<U+XXXX>`, so what is invisible in the panel is
/// invisible in the clipboard too.
pub fn preview_line(request: &Osc52Request) -> String {
    let Some(data) = request.data.as_deref() else {
        return tr!("osc52.payload-not-read");
    };
    let Some(text) = emuterra_termcore::osc52::as_text(data) else {
        return tr!("osc52.payload-not-text");
    };
    // Only the **first line**: the preview is a glance at what the server
    // wants to write, and a payload of many lines is one line and an ellipsis.
    let first = text.split('\n').next().unwrap_or_default();
    let head: String = first.chars().take(PREVIEW_CHARS).collect();
    let escaped = emuterra_termcore::paste::excerpt_of(&head, 0..head.len());
    if first.chars().count() > PREVIEW_CHARS || first.len() < text.len() {
        format!("{escaped}…")
    } else {
        escaped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_write(payload: &str) -> Osc52Request {
        Osc52Request {
            selection: Osc52Selection::Clipboard,
            payload_len: payload.len(),
            data: Some(payload.as_bytes().to_vec()),
        }
    }

    #[test]
    fn a_write_under_the_cap_is_confirmed_by_default() {
        let request = a_write("hello");
        let policy = Osc52Policy::default_for_tests();
        assert_eq!(
            osc52_decision(&request, &policy, true),
            Osc52Outcome::Ask,
            "a write is confirmed unless the person turned the confirmation off"
        );
    }

    #[test]
    fn a_write_without_the_confirmation_goes_straight_to_the_clipboard() {
        let request = a_write("hello");
        let policy = Osc52Policy {
            require_confirm: false,
            ..Osc52Policy::default_for_tests()
        };
        assert_eq!(osc52_decision(&request, &policy, true), Osc52Outcome::Write);
    }

    #[test]
    fn a_read_is_refused_unless_it_is_allowed() {
        let request = Osc52Request::read();
        let policy = Osc52Policy::default_for_tests();
        assert_eq!(
            osc52_decision(&request, &policy, true),
            Osc52Outcome::RefuseRead,
            "a read of the local clipboard leaks it to the server"
        );
    }

    #[test]
    fn a_read_is_answered_only_on_a_focused_window() {
        let request = Osc52Request::read();
        let policy = Osc52Policy {
            allow_read: true,
            ..Osc52Policy::default_for_tests()
        };
        assert_eq!(
            osc52_decision(&request, &policy, false),
            Osc52Outcome::RefuseRead,
            "a window that does not have the focus is a window whose person is not looking"
        );
        assert_eq!(osc52_decision(&request, &policy, true), Osc52Outcome::Write);
    }

    #[test]
    fn a_selection_this_terminal_does_not_have_is_ignored() {
        let request = Osc52Request {
            selection: Osc52Selection::Other,
            payload_len: 4,
            data: Some(b"abcd".to_vec()),
        };
        let policy = Osc52Policy::default_for_tests();
        assert_eq!(
            osc52_decision(&request, &policy, true),
            Osc52Outcome::Ignore
        );
    }

    #[test]
    fn a_payload_that_is_not_base64_is_ignored() {
        let request = Osc52Request {
            selection: Osc52Selection::Clipboard,
            payload_len: 4,
            data: None,
        };
        let policy = Osc52Policy::default_for_tests();
        assert_eq!(
            osc52_decision(&request, &policy, true),
            Osc52Outcome::Ignore
        );
    }

    #[test]
    fn every_outcome_has_a_sentence() {
        let request = a_write("hello");
        let policy = Osc52Policy::default_for_tests();
        for outcome in [
            Osc52Outcome::Write,
            Osc52Outcome::Ask,
            Osc52Outcome::RefuseTooLarge,
            Osc52Outcome::RefuseRead,
            Osc52Outcome::Ignore,
        ] {
            let note = outcome_note(outcome, &request, &policy);
            assert!(!note.is_empty(), "{outcome:?} has no sentence");
        }
    }

    #[test]
    fn a_refusal_for_a_big_payload_names_the_size() {
        let request = a_write("hello");
        let policy = Osc52Policy::default_for_tests();
        let note = too_large_note(&request, &policy);
        assert!(note.contains("5"), "{note}");
        assert!(note.contains(&policy.max_bytes.to_string()), "{note}");
    }

    #[test]
    fn the_panel_asks_in_one_sentence_and_keeps_the_bytes_out_of_the_title() {
        let request = a_write("hello");
        let panel = modal(&request);
        assert_eq!(
            panel.title, "Allow the clipboard write?",
            "the title carries the byte count"
        );
        let body: Vec<String> = panel
            .rows
            .iter()
            .filter(|row| !matches!(row, ModalRow::Buttons { .. }))
            .map(|row| row.text())
            .collect();
        assert_eq!(
            body.len(),
            2,
            "the body is one sentence and the preview of the text: {body:?}"
        );
        assert_eq!(body[1], "Text: hello", "the preview is a labelled row");
        assert!(
            matches!(panel.rows[0], ModalRow::Text(_)),
            "the sentence is body text, not a muted help line"
        );
        assert!(
            matches!(&panel.rows[1], ModalRow::Input { field, .. } if field.is_read_only()),
            "the preview is a read-only box"
        );
        assert_eq!(
            panel.focused_button_key().as_deref(),
            Some(CANCEL),
            "the keyboard starts on Cancel"
        );
        assert!(
            body[0].contains("program in the session") && body[0].contains("5 bytes"),
            "the sentence does not say who asks and what: {body:?}"
        );
        assert!(
            !body[0].contains("hello"),
            "the preview is its own row, not part of the sentence: {body:?}"
        );
        // The buttons row is the last one, and **Cancel** is the selected
        // button in it.
        let buttons = panel
            .rows
            .iter()
            .find_map(|r| match r {
                ModalRow::Buttons { buttons, selected } => Some((buttons.clone(), *selected)),
                _ => None,
            })
            .expect("the panel has a buttons row");
        assert_eq!(buttons.0[buttons.1].key, CANCEL);
    }

    #[test]
    fn the_preview_is_the_first_line_only_and_ends_in_an_ellipsis_when_more_follows() {
        let request = a_write("first line\nsecond line");
        assert_eq!(preview_line(&request), "first line…");
        let request = a_write(&"x".repeat(PREVIEW_CHARS + 5));
        assert_eq!(
            preview_line(&request),
            format!("{}…", "x".repeat(PREVIEW_CHARS))
        );
        let panel = modal(&request);
        assert!(
            panel
                .rows
                .iter()
                .any(|row| matches!(row, ModalRow::Input { field, .. } if field.is_read_only())),
            "the preview is a read-only box"
        );
    }

    /// The preview is a one-line box, which does not make the window
    /// resizable (only a table, a list or a box of several rows does).
    #[test]
    fn the_one_line_preview_does_not_make_the_window_resizable() {
        let panel = modal(&a_write("hello"));
        assert!(!panel.has_growing_row());
        assert!(!panel.is_resizable());
    }

    #[test]
    fn a_control_character_in_the_payload_is_shown_as_one() {
        let request = a_write("a\u{1b}b");
        assert_eq!(preview_line(&request), "a<U+001B>b");
    }
}
