//! The **outside click** rule, and the `Enter` that closes a read-only panel.
//!
//! ## Why the rule is tested here and not in the window's tests
//!
//! Because the rule is the **panel's** own — [`Modal::closes_on_outside_click`] says it, and
//! the window asks it. A rule with no subject in the product is still a rule the window asks,
//! and it is proved where it lives — a window-level test would have had to invent a panel to
//! ask it about, and a test that invents its subject proves the test, not the product.
//!
//! ## Why the file is a **test** and not the module's own tests
//!
//! Because the CLI's parity walk reads the window's **source** for the buttons a panel draws
//! (`crates/emuterra-cli/tests/cli.rs`'s `every_panel_with_a_button_is_in_the_parity_table`),
//! and a `ModalButton::new(` in `crates/emuterra-ui/src/modal.rs` would be a **panel** button
//! that the table does not see. The rule's fixtures are not the product's panels, and they
//! are **not** in the source for that reason.

use emuterra_ui::field::FieldKey;
use emuterra_ui::modal::{Modal, ModalButton, ModalOutcome, ModalPurpose, ModalRow};

/// An `Info` panel with **only text** closes when the click misses it.
///
/// A panel that only *shows* something has nothing to answer, and a click
/// that misses it is the way out.
#[test]
fn an_info_panel_with_only_text_closes_on_an_outside_click() {
    let panel = Modal::new(
        "Read only",
        vec![
            ModalRow::Heading("A heading".into()),
            ModalRow::Text("A line".into()),
        ],
    );
    assert!(
        panel.closes_on_outside_click(),
        "a panel that only shows something has nothing to answer: the click that \
         misses it is the way out"
    );
}

/// An `Info` panel with a **focusable** row does not.
///
/// A panel with a control of its own must not go away under a stray click —
/// the person was reaching for the button.
#[test]
fn an_info_panel_with_a_focusable_row_stays_on_an_outside_click() {
    let panel = Modal::new(
        "A panel with a button",
        vec![
            ModalRow::Text("A line".into()),
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("close", "Close")],
                selected: 0,
            },
        ],
    );
    assert!(
        !panel.closes_on_outside_click(),
        "a panel with a control of its own must not close under a click that missed it"
    );
}

/// A **question** does not.
///
/// The question is still asked, and the worker that is waiting for the answer
/// is still waiting.
#[test]
fn a_question_does_not_close_on_an_outside_click() {
    let panel = Modal::new("A question", vec![ModalRow::Text("A line".into())])
        .with_purpose(ModalPurpose::Prompt(7));
    assert!(
        !panel.closes_on_outside_click(),
        "the question is still asked: a click that missed it does not answer it"
    );
}

/// `Enter` on a panel with **nothing to collect** is `Close`.
///
/// The honest answer: there is nothing to submit, so a caller must not be
/// told a change was made. And the key is **not** swallowed — the panel goes
/// away, which is what the person who pressed it meant.
#[test]
fn enter_on_a_panel_with_nothing_to_collect_closes_it() {
    let mut panel = Modal::new("Read only", vec![ModalRow::Text("A line".into())]);
    assert_eq!(
        panel.key(FieldKey::Submit),
        ModalOutcome::Close,
        "nothing to collect is nothing to submit: the answer is Close"
    );
}

/// And `Enter` on a panel with a **button** is that button's key.
#[test]
fn enter_on_a_panel_with_a_button_presses_it() {
    let mut panel = Modal::new(
        "A panel with a button",
        vec![ModalRow::Buttons {
            buttons: vec![ModalButton::new("close", "Close")],
            selected: 0,
        }],
    );
    assert_eq!(
        panel.key(FieldKey::Submit),
        ModalOutcome::Chosen("close".into()),
        "the focused button answers Enter with its own key"
    );
}
