//! The **AI palette** — `Ctrl+Shift+I`.
//!
//! ## What it is
//!
//! The person picks one with the keyboard; the window records the choice.
//!
//! ## What it is **not**
//!
//! It is **not** the model call. The call belongs to `emuterra-ai`, and this
//! crate does not depend on it — that crate carries an HTTP client, and a
//! window that linked one would put the whole TLS stack into the GUI's closure
//! for a panel that draws seven rows. So the palette holds the **choice** and
//! the window's own answer to it; the prompt and the call are the AI crate's,
//! and the CLI's `emt ai …` commands are the CLI's half of the same
//! feature.
//!
//! ## Three rules, and each is a decision
//!
//! 1. **Nothing is sent without a click**. Opening the palette writes **zero**
//!    bytes into any session, and choosing an action sends nothing either: the
//!    choice is a fact the window holds. The person is told so in the note,
//!    because a palette that answers *nothing* without saying why looks
//!    broken.
//! 2. **With `ai.enabled = false` the palette is not built**, and the window
//!    says why — the same rule the context menu's *Ask AI…* row follows. A row
//!    that is drawn and does nothing is a row that lies.
//! 3. **The rows are the catalogue's**, not this file's: every label is a
//!    `tr!` key, so a translator can say the seven actions in their own words.

use emuterra_session::tr;

use crate::modal::{ListItem, Modal, ModalButton, ModalRow};

/// The panel's title.
pub const TITLE: &str = "ai-palette.title";

/// The key of the palette's **list** row.
///
/// The list's own key, and the answer a list activation carries: a panel with
/// two lists says which one was activated.
pub const LIST_KEY: &str = "ai-palette";

/// The key of the sentence the window says when the palette is **not built**.
pub const DISABLED: &str = "ai-palette.disabled";

/// The key of the sentence the window says when an action was chosen.
pub const CHOSEN: &str = "ai-palette.chosen";

/// The key of the sentence the window says while the model is asked.
pub const ASKING: &str = "ai-palette.asking";

/// The key of the sentence the window says when no provider is installed.
pub const NO_PROVIDER: &str = "ai-palette.no-provider";

/// The key of the sentence the window says when an activation names no
/// action.
pub const NO_ACTION: &str = "ai-palette.no-action";

/// The key of the sentence the window says when the context menu's *Ask AI…*
/// row has **no selection** to give the palette.
///
/// The row is built and reaches the palette through the same door the chord
/// uses, but it carries a **context**: with nothing selected the palette would
/// be seven actions over nothing, so the row says why it did not open.
pub const NO_SELECTION: &str = "ai-palette.no-selection";

/// The key of the sentence the window says when the selection is **no longer
/// valid** — its rows were re-laid by a width change or trimmed away.
///
/// The selection model's own rule: an invalid selection has **no** text, and
/// a palette over it would explain other text than the person selected.
pub const INVALID_SELECTION: &str = "ai-palette.invalid-selection";

/// The key of the sentence the window says when the selection is valid but
/// carries **no text** — blank cells only.
pub const EMPTY_SELECTION: &str = "ai-palette.empty-selection";

/// The **seven actions** of the design, in the table's order.
pub const NUMBERS: [u8; 7] = [1, 2, 3, 4, 5, 6, 7];

/// One action of the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// *Explain the last command*.
    ExplainLastCommand,
    /// *Make a command*.
    MakeCommand,
    /// *Fix an error*.
    FixError,
    /// *Explain the selection*.
    ExplainSelection,
    /// *Translate*.
    Translate,
    /// *Summarise*.
    Summarise,
    /// *Strengthen the prompt*.
    StrengthenPrompt,
}

impl Action {
    /// The seven actions, in the design's order.
    pub const ALL: [Action; 7] = [
        Action::ExplainLastCommand,
        Action::MakeCommand,
        Action::FixError,
        Action::ExplainSelection,
        Action::Translate,
        Action::Summarise,
        Action::StrengthenPrompt,
    ];

    /// The action's **number** in the design's table — **1** to **7**.
    pub fn number(self) -> u8 {
        match self {
            Action::ExplainLastCommand => 1,
            Action::MakeCommand => 2,
            Action::FixError => 3,
            Action::ExplainSelection => 4,
            Action::Translate => 5,
            Action::Summarise => 6,
            Action::StrengthenPrompt => 7,
        }
    }

    /// The action of a **number** in the design's table, if there is one.
    pub fn from_number(number: u8) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.number() == number)
    }

    /// The action of an **index** in the palette's list — the index the list
    /// activation carries.
    pub fn from_index(index: usize) -> Option<Action> {
        Action::ALL.get(index).copied()
    }

    /// The action's **slug** — the name the audit log carries.
    ///
    /// The log's tool field is `palette:<slug>`, and the slug is **here** and
    /// not in the AI crate: the action is the window's own, and the crate
    /// that writes the line is handed the name. The slugs are stable words —
    /// a reader of the log reads them.
    pub fn slug(self) -> &'static str {
        match self {
            Action::ExplainLastCommand => "explain",
            Action::MakeCommand => "suggest-command",
            Action::FixError => "fix-error",
            Action::ExplainSelection => "explain-selection",
            Action::Translate => "translate",
            Action::Summarise => "summarise",
            Action::StrengthenPrompt => "strengthen-prompt",
        }
    }

    /// The action's **label**, in the reader's language.
    ///
    /// The catalogue's word and not this crate's: the seven labels are
    /// translated, and a second copy of them here would be a second answer.
    pub fn label(self) -> String {
        match self {
            Action::ExplainLastCommand => tr!("ai-palette.explain-last-command"),
            Action::MakeCommand => tr!("ai-palette.make-command"),
            Action::FixError => tr!("ai-palette.fix-error"),
            Action::ExplainSelection => tr!("ai-palette.explain-selection"),
            Action::Translate => tr!("ai-palette.translate"),
            Action::Summarise => tr!("ai-palette.summarise"),
            Action::StrengthenPrompt => tr!("ai-palette.strengthen-prompt"),
        }
    }
}

/// The palette's **rows**: the seven actions, in the design's order, each with
/// its number.
///
/// ## Why the rows are written out and not built from a table
///
/// Because the **parity test** (`crates/emuterra-cli/tests/cli.rs`) reads this
/// file's **source** for the rows the window draws — the CLI may not depend on
/// the window, and a table of catalogue keys the test cannot see would be a
/// table the parity test cannot check.
pub fn rows() -> Vec<ListItem> {
    vec![
        ListItem::new(tr!("ai-palette.explain-last-command"), "1"),
        ListItem::new(tr!("ai-palette.make-command"), "2"),
        ListItem::new(tr!("ai-palette.fix-error"), "3"),
        ListItem::new(tr!("ai-palette.explain-selection"), "4"),
        ListItem::new(tr!("ai-palette.translate"), "5"),
        ListItem::new(tr!("ai-palette.summarise"), "6"),
        ListItem::new(tr!("ai-palette.strengthen-prompt"), "7"),
    ]
}

/// The palette's panel: the seven rows of the design's table.
pub fn modal() -> Modal {
    Modal::new(tr!(TITLE), vec![ModalRow::list(LIST_KEY, rows())])
        .with_help_kind("ai-palette-modal")
}

/// The sentence the window says when the palette is **not built** — the
/// reason, in the reader's language.
pub fn disabled_note() -> String {
    tr!(DISABLED)
}

/// The sentence the window says when *Ask AI…* has **nothing selected** to
/// give the palette.
pub fn no_selection_note() -> String {
    tr!(NO_SELECTION)
}

/// The sentence the window says when the selection is **no longer valid**.
pub fn invalid_selection_note() -> String {
    tr!(INVALID_SELECTION)
}

/// The sentence the window says when the selection carries **no text**.
pub fn empty_selection_note() -> String {
    tr!(EMPTY_SELECTION)
}

/// The sentence the window says when an action was chosen.
///
/// The choice starts the model call — on a worker, never on the window's
/// thread — and nothing is typed into the session. The sentence says
/// *asking*, because an action that answers nothing without saying why
/// looks broken.
pub fn asking_note(action: Action) -> String {
    tr!(ASKING, "action" => &action.label())
}

/// The sentence the window says when **no provider is installed**.
///
/// The window makes no network call by itself: a build whose caller has not
/// handed a provider over says so instead of pretending to ask.
pub fn no_provider_note() -> String {
    tr!(NO_PROVIDER)
}

/// The button key of the "no AI profile" panel that opens Settings → AI.
pub const NO_PROFILE_SETTINGS: &str = "ai-no-profile-settings";

/// The panel the palette is **replaced** by when no AI profile is set up: the reason in the panel, where it is read, and a button that goes to the
/// page where a profile is added. A note on the status strip alone looked like a
/// palette that closed for no reason.
pub fn no_profile_modal() -> Modal {
    let rows = vec![
        ModalRow::Heading(tr!("ai-palette.no-profile-title")),
        ModalRow::Text(tr!("ai-palette.no-profile")),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new(NO_PROFILE_SETTINGS, tr!("ai-palette.no-profile-open")).primary(),
                ModalButton::new("ai-no-profile-close", tr!("button-close")),
            ],
            selected: 0,
        },
    ];
    Modal::new(tr!(TITLE), rows).with_help_kind("ai-palette-no-profile-modal")
}

/// The sentence the window says when a palette activation names no action.
pub fn no_action_note() -> String {
    tr!(NO_ACTION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_the_seven_actions_of_the_table() {
        let rows = rows();
        assert_eq!(rows.len(), 7, "the table has seven rows");
        for (index, row) in rows.iter().enumerate() {
            let action = Action::from_index(index).expect("seven actions");
            assert_eq!(
                row.detail,
                action.number().to_string(),
                "row {} carries its action number",
                index + 1
            );
            assert_eq!(
                row.label,
                action.label(),
                "row {} carries its label",
                index + 1
            );
        }
    }

    #[test]
    fn the_numbers_are_the_tables_own() {
        assert_eq!(NUMBERS, [1, 2, 3, 4, 5, 6, 7]);
        for action in Action::ALL {
            assert_eq!(Action::from_number(action.number()), Some(action));
        }
        assert_eq!(Action::from_number(8), None);
    }
}
