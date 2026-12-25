//! The **text diff** of a pair of files.
//!
//! ## What this view is
//!
//! The comparison is [`emuterra_transfer::textdiff`] — the crate's own Myers walk, the
//! one `emt diff --text` calls — so the window and the command line cannot
//! disagree about what differs.
//!
//! ## The rules that matter
//!
//! * **A file that is above the bound is refused, and not read.** The bound
//!   is `sftp.diff_text_max_kb`; the refusal says the size and the limit and
//!   the file is not even opened.
//! * **Two files that are too different are refused, and the process does not die.**
//!   The walk is bounded in memory and in distance, so two dissimilar files at the
//!   bound give a **sentence** and not an aborted process.
//! * **A file that is not text is not compared as text.** A `NUL` byte or
//!   bytes that are not UTF-8 make the answer "these are not text", and the
//!   panel says so.

use std::path::Path;

use emuterra_session::tr;
use emuterra_transfer::textdiff::{self, DiffOutcome, DiffSettings, Hunk, LineKind};

use crate::modal::{ListItem, Modal, ModalButton, ModalRow};

/// The key of the list that holds the **diff**.
pub const DIFF: &str = "diff";

/// The button that closes the view.
pub const CLOSE: &str = "close";

/// Compares two files **as text** — and refuses what is too large.
///
/// The bound is applied **while the files are read**: a file that is above
/// `sftp.diff_text_max_kb` is refused **without being read**, so the
/// comparison of two huge files costs two round trips and no memory.
pub fn compare_text(
    left: &Path,
    right: &Path,
    settings: &DiffSettings,
) -> Result<DiffOutcome, DiffError> {
    let limit = settings.max_text_bytes;
    let left_bytes = read(left, limit)?;
    let right_bytes = read(right, limit)?;
    Ok(textdiff::diff_bytes(&left_bytes, &right_bytes, settings))
}

/// Why two files could not be compared as text.
///
/// The two reasons the comparison has: a file that is **too large** to
/// compare, and a file that could not be **read** at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffError {
    /// A file is above the bound and is refused without being read.
    TooLarge {
        /// The sentence the comparison gives.
        reason: String,
    },
    /// A file could not be read.
    Read {
        /// The reason the reader gave.
        reason: String,
    },
}

impl std::fmt::Display for DiffError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { reason } | Self::Read { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for DiffError {}

impl From<DiffError> for String {
    fn from(error: DiffError) -> String {
        error.to_string()
    }
}

/// The bytes of a file — and **not more than the limit**.
///
/// A file that is above the bound is refused **without being read**, and the
/// refusal is the one the comparison gives — the sentence that says the file
/// is too large to compare as text.
fn read(path: &Path, limit: u64) -> Result<Vec<u8>, DiffError> {
    match emuterra_core::sync::read_local(path, limit) {
        Ok(bytes) => Ok(bytes),
        Err(emuterra_core::sync::SyncError::TooLarge { size, limit }) => Err(DiffError::TooLarge {
            reason: textdiff::too_large_note(size, limit),
        }),
        Err(error) => Err(DiffError::Read {
            reason: error.to_string(),
        }),
    }
}

/// The **rows** of a diff — the lines, with the mark that says what happened.
///
/// `+` a line that is only in the new file, `-` a line that is only in the
/// old one, and a space a line that is in both — the marks `diff -u`
/// prints.
pub fn diff_items(hunks: &[Hunk]) -> Vec<ListItem> {
    let mut items = Vec::new();
    for hunk in hunks {
        for line in &hunk.lines {
            let mark = match line.kind {
                LineKind::Added => "+",
                LineKind::Removed => "-",
                LineKind::Context => " ",
            };
            items.push(ListItem::new(format!("{mark}{}", line.text), ""));
        }
    }
    items
}

/// The **panel** of a pair — the diff, or the refusal that replaced it.
///
/// The three refusals are the ones the comparison itself gives, and each one
/// says what to do about it: a file that is too large is not compared as
/// text, two files that are too different are not compared either, and a
/// file that is not text is not text.
pub fn diff_panel(left: &str, right: &str, outcome: &DiffOutcome) -> Modal {
    let mut rows = vec![
        ModalRow::Heading(tr!("diff-view.title")),
        // The pair is a **labelled** fact each: the catalogue's word in the
        // label column and the path in the control column — the two glued
        // into one sentence were the pair this spec splits, and the path
        // now wraps **under its own column**.
        ModalRow::Labelled {
            label: tr!("diff-view.left"),
            value: left.to_string(),
        },
        ModalRow::Labelled {
            label: tr!("diff-view.right"),
            value: right.to_string(),
        },
    ];
    match outcome {
        DiffOutcome::Text(hunks) => {
            if hunks.is_empty() {
                rows.push(ModalRow::InfoBar {
                    tone: crate::modal::Tone::Success,
                    text: tr!("diff-view.equal"),
                });
            }
            rows.push(ModalRow::list(DIFF, diff_items(hunks)));
        }
        DiffOutcome::Binary => {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: textdiff::binary_note(left, right),
            });
        }
        DiffOutcome::TooLarge { size, limit, .. } => {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: textdiff::too_large_note(*size, *limit),
            });
        }
        DiffOutcome::TooDifferent { cap } => {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: textdiff::too_different_note(*cap),
            });
        }
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new(CLOSE, tr!("button-close"))],
        selected: 0,
    });
    Modal::new(tr!("diff-view.title"), rows).with_help_kind("diff-view-diff-panel")
}
