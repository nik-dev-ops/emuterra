//! The **conflict dialog** (Files redesign, part 6): one dialog per batch that
//! shows both files and asks what to do with the one that is in the way.
//!
//! Replace, Skip and Keep both, with *Apply to all N remaining*. `Enter` is
//! **Keep both**, never Replace: the answer that loses nothing is the
//! default.

use crate::modal::{Modal, ModalButton, ModalRow};
use crate::transfer_queue::ConflictAnswer;
use emuterra_session::tr;

/// The *Keep both* button's key.
pub const KEEP_BOTH: &str = "conflict-keep-both";
/// The *Replace* button's key.
pub const REPLACE: &str = "conflict-replace";
/// The *Replace if newer* button's key.
pub const REPLACE_NEWER: &str = "conflict-replace-newer";
/// The *Resume* button's key.
pub const RESUME: &str = "conflict-resume";
/// The *Skip* button's key.
pub const SKIP: &str = "conflict-skip";
/// The *Cancel* button's key: the dialog closes and the rows keep their
/// inline answers.
pub const CANCEL: &str = "conflict-cancel";
/// The *Apply to all* choice's key.
pub const APPLY_ALL: &str = "conflict-apply-all";

/// What the dialog shows.
pub struct Facts {
    /// The file's name.
    pub name: String,
    /// The file that is there: size and modified, already spelled.
    pub existing: String,
    /// The file that arrives: size and modified, already spelled.
    pub incoming: String,
    /// How many questions of the batch are still open, this one included.
    pub remaining: usize,
    /// Whether *Resume* can act: an SFTP **file** whose destination is
    /// shorter than the source. When it cannot, the button is there, disabled,
    /// and the line under the buttons says why.
    pub can_resume: bool,
}

/// The `size · modified` line of one side.
pub fn describe(size: Option<u64>, modified: Option<String>) -> String {
    let size = size
        .filter(|size| *size > 0)
        .map(crate::transfer_queue::page_size)
        .unwrap_or_default();
    let modified = modified.unwrap_or_default();
    match (size.is_empty(), modified.is_empty()) {
        (true, true) => "—".to_string(),
        (false, true) => size,
        (true, false) => modified,
        (false, false) => format!("{size} · {modified}"),
    }
}

/// The dialog.
pub fn modal(facts: &Facts) -> Modal {
    let mut rows = vec![
        ModalRow::Labelled {
            label: tr!("conflict-dialog.existing-label"),
            value: facts.existing.to_string(),
        },
        ModalRow::Labelled {
            label: tr!("conflict-dialog.incoming-label"),
            value: facts.incoming.to_string(),
        },
    ];
    if facts.remaining > 1 {
        rows.push(ModalRow::Choice {
            key: APPLY_ALL.to_string(),
            label: tr!(
                "conflict-dialog.apply-all",
                "count" => &facts.remaining.to_string()
            ),
            selected: false,
        });
    }
    let mut resume = ModalButton::new(RESUME, tr!("conflict-dialog.resume"));
    if !facts.can_resume {
        resume = resume.disabled();
        // A disabled button says why.
        rows.push(ModalRow::Help(tr!("conflict-dialog.resume-why-not")));
    }
    // The command buttons stand in **one** row — primary first,
    // Cancel last. Six buttons are wide, so the secondary ones are compact.
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(KEEP_BOTH, tr!("conflict-dialog.keep-both")).primary(),
            ModalButton::new(REPLACE, tr!("conflict-dialog.replace")).danger(),
            ModalButton::new(REPLACE_NEWER, tr!("conflict-dialog.replace-newer")),
            resume,
            ModalButton::new(SKIP, tr!("conflict-dialog.skip")),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        // Keep both: the answer that loses nothing.
        selected: 0,
    });
    Modal::new(tr!("conflict-dialog.title", "name" => &facts.name), rows)
        .with_help_kind("files-transfer-conflict")
}

/// The answer a button stands for.
pub fn answer_of(button: &str) -> Option<ConflictAnswer> {
    match button {
        KEEP_BOTH => Some(ConflictAnswer::Rename),
        REPLACE => Some(ConflictAnswer::Overwrite),
        SKIP => Some(ConflictAnswer::Skip),
        REPLACE_NEWER => Some(ConflictAnswer::OverwriteIfNewer),
        RESUME => Some(ConflictAnswer::Resume),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_map_to_the_three_answers_and_cancel_is_none() {
        assert_eq!(answer_of(KEEP_BOTH), Some(ConflictAnswer::Rename));
        assert_eq!(answer_of(REPLACE), Some(ConflictAnswer::Overwrite));
        assert_eq!(answer_of(SKIP), Some(ConflictAnswer::Skip));
        assert_eq!(answer_of(CANCEL), None);
    }

    #[test]
    fn the_dialog_offers_replace_if_newer_and_resume_and_a_disabled_resume_says_why() {
        let facts = |can_resume| Facts {
            name: "a.txt".into(),
            existing: "1 KiB".into(),
            incoming: "2 KiB".into(),
            remaining: 1,
            can_resume,
        };
        assert_eq!(
            answer_of(REPLACE_NEWER),
            Some(ConflictAnswer::OverwriteIfNewer)
        );
        assert_eq!(answer_of(RESUME), Some(ConflictAnswer::Resume));
        let rows_of = |modal: &Modal| {
            modal
                .rows
                .iter()
                .filter_map(|row| match row {
                    ModalRow::Buttons { buttons, selected } => Some((buttons.clone(), *selected)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let rows = rows_of(&modal(&facts(true)));
        // One row, primary first, Cancel last.
        assert_eq!(rows.len(), 1, "the command buttons stand in one row");
        let (first, selected) = &rows[0];
        assert_eq!(
            first[*selected].key, KEEP_BOTH,
            "Enter keeps both, never replaces"
        );
        assert_eq!(
            rows.last()
                .and_then(|(b, _)| b.last())
                .map(|b| b.key.as_str()),
            Some(CANCEL)
        );
        assert!(first.iter().any(|b| b.key == REPLACE_NEWER));
        let resume_disabled = |modal: &Modal| {
            rows_of(modal)
                .iter()
                .flat_map(|(b, _)| b.iter())
                .any(|b| b.key == RESUME && !b.enabled)
        };
        assert!(!resume_disabled(&modal(&facts(true))));
        let off = modal(&facts(false));
        assert!(resume_disabled(&off));
        assert!(off.rows.iter().any(|row| matches!(row, ModalRow::Help(_))));
    }

    #[test]
    fn a_side_is_described_by_size_and_date_and_a_missing_one_by_a_dash() {
        assert_eq!(describe(None, None), "—");
        assert!(describe(Some(2048), Some("2026-12-01".into())).contains("2026-12-01"));
    }
}
