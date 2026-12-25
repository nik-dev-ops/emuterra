//! The **transfer confirmation**: the small form a download, an upload or a
//! move asks first.
//!
//! The title is the goal and its subject (*Download "report.txt"*, *Upload 3
//! items*). The form has the **folder** the files go to, the **settings
//! summary** of the transfer with *Change…*, a check box to run it **in the
//! background** (the queue) and one to **stop asking**. The foot has the
//! primary button first and *Cancel* at the far right; a move adds a warning
//! that the originals are deleted after the copy.
//!
//! Every rule here is a pure function over the facts, so each is a test
//! without a window. The window's side (what a confirmed answer starts) is
//! [`crate::app`]'s.

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow};
use emuterra_core::transfer::Direction;
use emuterra_session::{tr, tr_counted, Settings};

/// The folder field's key.
pub const FOLDER: &str = "confirm-folder";
/// *Browse…* — only for a folder on this machine.
pub const BROWSE: &str = "confirm-browse";
/// *Change…* — opens the transfer settings.
pub const CHANGE: &str = "confirm-change";
/// The *run in the background* check box.
pub const BACKGROUND: &str = "confirm-background";
/// The *don't ask again* check box.
pub const DONT_ASK: &str = "confirm-dont-ask";
/// The primary button.
pub const GO: &str = "confirm-go";
/// *Cancel*.
pub const CANCEL: &str = "confirm-cancel";

/// What is being confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    /// Which way the bytes move.
    pub direction: Direction,
    /// Whether the originals are deleted after the copy (F6).
    pub moves: bool,
    /// The names of the items, in the order they were chosen.
    pub names: Vec<String>,
    /// The folder the items go to, prefilled.
    pub folder: String,
    /// Whether the folder is on this machine (and so can be browsed).
    pub folder_is_local: bool,
    /// The one-line summary of the transfer's settings.
    pub summary: String,
    /// Whether the transfer runs in the background, as the setting says.
    pub background: bool,
}

/// The three words of the title, by goal.
fn title_keys(direction: Direction, moves: bool) -> [&'static str; 3] {
    match (moves, direction) {
        (true, _) => [
            "transfer-confirm.title-move-one",
            "transfer-confirm.title-move-few",
            "transfer-confirm.title-move-many",
        ],
        (false, Direction::Download) => [
            "transfer-confirm.title-download-one",
            "transfer-confirm.title-download-few",
            "transfer-confirm.title-download-many",
        ],
        (false, Direction::Upload) => [
            "transfer-confirm.title-upload-one",
            "transfer-confirm.title-upload-few",
            "transfer-confirm.title-upload-many",
        ],
    }
}

/// The primary button's word.
fn go_key(direction: Direction, moves: bool) -> &'static str {
    match (moves, direction) {
        (true, _) => "transfer-confirm.go-move",
        (false, Direction::Download) => "transfer-confirm.go-download",
        (false, Direction::Upload) => "transfer-confirm.go-upload",
    }
}

/// The settings summary line: `Binary · keep permissions and times`.
///
/// The words come from the keys that decide the transfer, so the line is a
/// fact and not a promise: `sftp.transfer_mode` and `sftp.preserve_attributes`.
pub fn settings_summary(settings: &Settings) -> String {
    let mode = if settings.str_or_default("sftp.transfer_mode") == "ascii" {
        tr!("transfer-confirm.mode-ascii")
    } else {
        tr!("transfer-confirm.mode-binary")
    };
    let attributes = if settings.bool_or_default("sftp.preserve_attributes") {
        tr!("transfer-confirm.keeps-attributes")
    } else {
        tr!("transfer-confirm.drops-attributes")
    };
    format!("{mode} · {attributes}")
}

impl Confirm {
    /// The title: the goal and its subject.
    pub fn title(&self) -> String {
        let name = self.names.first().cloned().unwrap_or_default();
        tr_counted!(
            title_keys(self.direction, self.moves),
            self.names.len(),
            "name" => &name,
            "count" => &self.names.len().to_string()
        )
    }

    /// The panel.
    pub fn modal(&self) -> Modal {
        let mut rows = vec![ModalRow::Input {
            key: FOLDER.to_string(),
            label: tr!("transfer-confirm.to-folder"),
            field: Field::with_text(&self.folder),
        }];
        rows.push(ModalRow::Help(if self.folder_is_local {
            tr!("transfer-confirm.folder-help-local")
        } else {
            tr!("transfer-confirm.folder-help-remote")
        }));
        if self.folder_is_local {
            rows.push(ModalRow::Link {
                key: BROWSE.to_string(),
                label: tr!("transfer-confirm.browse"),
            });
        }
        rows.push(ModalRow::Labelled {
            label: tr!("transfer-confirm.settings"),
            value: self.summary.clone(),
        });
        rows.push(ModalRow::Link {
            key: CHANGE.to_string(),
            label: tr!("transfer-confirm.change"),
        });
        rows.push(ModalRow::Choice {
            key: BACKGROUND.to_string(),
            label: tr!("transfer-confirm.background"),
            selected: self.background,
        });
        rows.push(ModalRow::Choice {
            key: DONT_ASK.to_string(),
            label: tr!("transfer-confirm.dont-ask"),
            selected: false,
        });
        if self.moves {
            rows.push(ModalRow::Text(tr!("transfer-confirm.move-warning")));
        }
        rows.push(ModalRow::Buttons {
            buttons: vec![
                ModalButton::new(GO, tr!(go_key(self.direction, self.moves))).primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            selected: 0,
        });
        Modal::new(self.title(), rows).with_help_kind("files-transfer-confirm")
    }
}

/// What the person answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The folder, trimmed.
    pub folder: String,
    /// Whether to run in the background.
    pub background: bool,
    /// Whether to stop asking.
    pub dont_ask: bool,
}

/// Reads the panel's values into an [`Answer`], or says why the folder is not
/// acceptable.
pub fn read_answer(values: &[(String, String)]) -> Result<Answer, String> {
    let value = |key: &str| {
        values
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or_default()
    };
    let folder = value(FOLDER).trim().to_string();
    if folder.is_empty() {
        return Err(tr!("transfer-confirm.folder-empty"));
    }
    Ok(Answer {
        folder,
        background: value(BACKGROUND) == "true",
        dont_ask: value(DONT_ASK) == "true",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirm(names: &[&str], direction: Direction, moves: bool) -> Confirm {
        Confirm {
            direction,
            moves,
            names: names.iter().map(|name| name.to_string()).collect(),
            folder: "/srv/in".to_string(),
            folder_is_local: direction == Direction::Download,
            summary: "Binary".to_string(),
            background: true,
        }
    }

    #[test]
    fn the_title_is_the_goal_and_its_subject() {
        let one = confirm(&["report.txt"], Direction::Download, false).title();
        assert!(one.contains("report.txt"), "{one}");
        let many = confirm(&["a", "b", "c"], Direction::Upload, false).title();
        assert!(many.contains('3'), "{many}");
        assert_ne!(
            confirm(&["a"], Direction::Download, false).title(),
            confirm(&["a"], Direction::Download, true).title(),
            "a move says it moves"
        );
    }

    #[test]
    fn the_foot_has_the_primary_first_and_cancel_last_and_only_a_move_warns() {
        let modal = confirm(&["a"], Direction::Download, false).modal();
        let ModalRow::Buttons { buttons, selected } = modal.rows.last().expect("a foot") else {
            panic!("the last row is the foot");
        };
        assert_eq!(buttons.first().map(|b| b.key.as_str()), Some(GO));
        assert_eq!(buttons.last().map(|b| b.key.as_str()), Some(CANCEL));
        assert_eq!(*selected, 0);
        assert!(!modal
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Text(_))));
        let moving = confirm(&["a"], Direction::Upload, true).modal();
        assert!(moving
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Text(text) if text == &tr!("transfer-confirm.move-warning"))));
    }

    #[test]
    fn browse_is_offered_only_for_a_folder_on_this_machine() {
        let has_browse = |modal: &Modal| {
            modal
                .rows
                .iter()
                .any(|row| matches!(row, ModalRow::Link { key, .. } if key == BROWSE))
        };
        assert!(has_browse(
            &confirm(&["a"], Direction::Download, false).modal()
        ));
        assert!(!has_browse(
            &confirm(&["a"], Direction::Upload, false).modal()
        ));
    }

    #[test]
    fn the_background_box_follows_the_setting_and_dont_ask_starts_off() {
        let modal = confirm(&["a"], Direction::Download, false).modal();
        let box_of = |key: &str| {
            modal.rows.iter().find_map(|row| match row {
                ModalRow::Choice {
                    key: k, selected, ..
                } if k == key => Some(*selected),
                _ => None,
            })
        };
        assert_eq!(box_of(BACKGROUND), Some(true));
        assert_eq!(box_of(DONT_ASK), Some(false));
    }

    #[test]
    fn an_empty_folder_is_refused_and_the_values_are_read() {
        let values = |folder: &str| {
            vec![
                (FOLDER.to_string(), folder.to_string()),
                (BACKGROUND.to_string(), "true".to_string()),
                (DONT_ASK.to_string(), "false".to_string()),
            ]
        };
        assert!(read_answer(&values("   ")).is_err());
        let answer = read_answer(&values(" /srv/out ")).expect("a folder");
        assert_eq!(answer.folder, "/srv/out");
        assert!(answer.background && !answer.dont_ask);
    }

    #[test]
    fn the_summary_names_the_mode_and_the_attributes_from_the_settings() {
        let mut settings = Settings::default();
        let binary = settings_summary(&settings);
        settings
            .set("sftp.transfer_mode", "ascii")
            .expect("a schema key");
        settings
            .set("sftp.preserve_attributes", "true")
            .expect("a schema key");
        let ascii = settings_summary(&settings);
        assert_ne!(binary, ascii);
        assert!(ascii.contains(" · "));
    }
}
