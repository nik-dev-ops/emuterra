//! The window's **crash-report panel**.
//!
//! ## What it does
//!
//! A panic writes `<data>/crashes/<time>.txt` (the core crate's reporter). With
//! `telemetry.crash_reports = ask` the **next start** shows the report in this
//! panel: its **full text**, and four buttons — *Copy*, *Open folder*, *Save as
//! draft…* and *Dismiss*. With `off` (the default) the window shows nothing and
//! the file stays where it was written.
//!
//! **Nothing is sent.** "Send" is a draft: *Save as draft…* writes
//! `<time>.draft.txt` beside the report (the core crate's `draft`), which the
//! person pastes into an issue or a mail. The panel has no network code.
//!
//! ## Shown once
//!
//! A report is marked **seen** the moment the panel is built for it: an empty
//! sidecar `<time>.seen` beside the report. A panel closed with `Esc`, a window
//! closed behind it and a *Dismiss* all leave the same state, so the report is
//! never shown twice and never needs a fourth way to say "I have seen it". The
//! report itself is never deleted.

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use emuterra_session::tr;
use std::path::{Path, PathBuf};

/// The button that copies the report.
pub const COPY: &str = "crash-copy";
/// The button that opens the folder of the reports.
pub const FOLDER: &str = "crash-folder";
/// The button that writes the draft.
pub const DRAFT: &str = "crash-draft";
/// The button that closes the panel.
pub const DISMISS: &str = "crash-dismiss";

/// The key of the report box.
pub const REPORT_KEY: &str = "crash-report";
/// How many lines the report box shows before it scrolls.
const REPORT_ROWS: usize = 12;

/// A report the panel shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrashPanel {
    /// The report file.
    pub path: PathBuf,
    /// The file's full text, exactly.
    pub text: String,
}

/// The sidecar that says a report was shown.
pub fn seen_path(report: &Path) -> PathBuf {
    report.with_extension("seen")
}

/// The file the draft is written to.
pub fn draft_path(report: &Path) -> PathBuf {
    report.with_extension("draft.txt")
}

impl CrashPanel {
    /// The oldest report in `dir` that was not shown yet, and **marks it
    /// seen**. `None` when there is none (or the directory does not exist).
    pub fn next_unseen(dir: &Path) -> Option<CrashPanel> {
        let file = emuterra_core::crash::list(dir).into_iter().find(|f| {
            // A draft is a `.txt` too; it is not a report.
            !f.name.ends_with(".draft.txt") && !seen_path(&f.path).exists()
        })?;
        let text = std::fs::read_to_string(&file.path).ok()?;
        // Marked before it is shown: a failed marker means the panel would
        // come back on every start, so a report whose marker cannot be
        // written is not shown at all.
        std::fs::write(seen_path(&file.path), b"").ok()?;
        Some(CrashPanel {
            path: file.path,
            text,
        })
    }

    /// The panel's model: the report line by line, then the buttons.
    pub fn modal(&self) -> Modal {
        // The title is the goal; the intro is a warning bar over the report.
        let mut rows = vec![ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: format!("{} {}", tr!("crash.heading"), tr!("crash.intro")),
        }];
        // The report is a **read-only, scrollable box**: a long backtrace is
        // wrapped to the box (a long path continues on the next line) and
        // scrolled, never cut, and the window is resizable because the box can
        // use more room.
        rows.push(ModalRow::Input {
            key: REPORT_KEY.to_string(),
            label: String::new(),
            field: Field::with_text(&self.text.lines().collect::<Vec<_>>().join("\n"))
                .multiline(REPORT_ROWS)
                .read_only(),
        });
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The panel's four answers are **peers**: it reports a crash
                // and offers the ways to act on the report, and none of them
                // is the one action the panel exists for. So none of them
                // wears the accent.
                ModalButton::new(COPY, tr!("button-copy")),
                ModalButton::new(FOLDER, tr!("crash.folder")),
                ModalButton::new(DRAFT, tr!("crash.draft")),
                ModalButton::new(DISMISS, tr!("crash.dismiss")),
            ],
            selected: 3,
        });
        // The updater's purpose carries the "panel the window answers for itself"
        // behaviour; its own help kind keeps the help/collapse memory apart from
        // the update panel.
        // The keyboard starts on the buttons (Dismiss), not in the report box.
        let buttons_at = rows.len() - 1;
        Modal::new(tr!("crash.title"), rows)
            .with_focus(buttons_at)
            .with_purpose(ModalPurpose::Updates)
            .with_help_kind("crash-panel")
    }

    /// The text of the report as the panel shows it (the lines, joined).
    pub fn shown_text(modal: &Modal) -> String {
        let (_, rows) = modal.title_and_rows();
        rows.iter()
            .find_map(|r| match r {
                ModalRow::Input { key, field, .. } if key == REPORT_KEY => {
                    Some(field.value().to_string())
                }
                _ => None,
            })
            .unwrap_or_default()
    }

    /// Writes the draft beside the report; the answer is the file.
    pub fn save_draft(&self, build: &emuterra_core::crash::BuildInfo) -> std::io::Result<PathBuf> {
        let draft = emuterra_core::crash::draft(&self.path, &self.text, build);
        let path = draft_path(&self.path);
        std::fs::write(&path, draft)?;
        Ok(path)
    }
}
