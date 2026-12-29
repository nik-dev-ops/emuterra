//! The **Export sessions** panel.
//!
//! ## What the panel is
//!
//! A form over the **existing** widgets — [`Modal`] rows and [`Field`]s, and
//! **no new kind of control** — because a third kind of control would be a
//! second answer to "how does a person type a value into this window".
//!
//! It holds: the **format**, the **file**, the **scope** (everything, or one
//! folder), *Include passwords* (off), and — when the format writes the
//! passwords in plain text — the **second confirmation**.
//!
//! ## The five password rules, and where each one lives
//!
//! 1. **Without passwords is the default** — the *Include passwords* row starts
//!    off, and a format with no password field refuses the request.
//! 2. **A plain-text export with passwords asks for a second confirmation** —
//!    the *Write them in plain text* row, which starts **off** and has to be
//!    turned on before the export may happen. It names the file.
//! 3. **The file is written 0600** — by `emuterra-fsutil`'s atomic write, in
//!    the caller, not here.
//! 4. **The passwords never reach the panel** — the panel shows **counts**,
//!    never a value, and the export set's password type prints `«redacted»`.
//! 5. **A host without a stored password is exported without one**, and the
//!    summary counts them: "12 hosts, 9 with a password, 3 without".
//!
//! ## The summary is shown **before** the file is written
//!
//! The panel carries the [`ExportSummary`] the caller computed, and the
//! summary is **what the person reads before they commit** — how many hosts,
//! how many folders, what the format does with the tree, and the format's
//! warnings. A panel that wrote the file and then reported would have made
//! the report useless.

use emuterra_session::exporters::{ExportFormat, ExportSummary};
use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow, SelectOption};

/// The key of the format's field.
pub const FORMAT: &str = "format";
/// The key of the file's field.
pub const PATH: &str = "path";
/// The key of the folder's field.
pub const FOLDER: &str = "folder";

/// The key of the *Include passwords* row.
pub const WITH_PASSWORDS: &str = "with_passwords";
/// The key of the *plain text* confirmation row.
pub const PLAINTEXT: &str = "plaintext";
/// The key of the **export passphrase**' field.
pub const PASSPHRASE: &str = "passphrase";

/// The button that writes the file.
pub const EXPORT: &str = "export";
/// The button that closes the panel.
pub const CANCEL: &str = "cancel";

/// The title of the panel.
pub const TITLE: &str = "export-dialog.title";

/// The **counted** rows of the panel's title — *one*, *few* and *many*.
///
/// The count is counted the **catalogue's** way (`plural.rule`), so one
/// session is "Export 1 session" and not "Export 1 sessions".
pub const TITLE_FOR_KEYS: [&str; 3] = [
    "export-dialog.title-for-one",
    "export-dialog.title-for-few",
    "export-dialog.title-for-many",
];

/// The panel's state.
#[derive(Clone)]
pub struct ExportDialog {
    /// The format's name — `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`,
    /// `mremoteng` or `putty`.
    pub format: String,
    /// The file to write.
    pub path: String,
    /// One folder — and everything below it. Empty means **everything**.
    pub folder: String,
    /// Whether the passwords are included (off by default).
    pub with_passwords: bool,
    /// Whether the person confirmed that a plain-text file may hold the
    /// passwords (off by default).
    pub plaintext: bool,
    /// The **export passphrase** — the native format's key.
    ///
    /// It is a `String` and not a `Secret` because the **window** has no
    /// secret type of its own — but the `Debug` of this struct is hand-written
    /// and prints `«redacted»`, and the field the panel draws is **masked**,
    /// so the value is in exactly one place in memory and in none of the
    /// projections.
    pub passphrase: String,
    /// The summary of what is about to be written.
    pub summary: Option<ExportSummary>,
    /// Why the panel refused, if it did.
    pub note: Option<String>,
    /// The existing file the person has been asked about; *Export* on the
    /// same path replaces it.
    pub replace: Option<String>,
}

impl std::fmt::Debug for ExportDialog {
    /// **Hand-written**, because the panel holds the export passphrase: a
    /// derived `Debug` would put it into every test failure and every log
    /// line that mentions the panel.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportDialog")
            .field("format", &self.format)
            .field("path", &self.path)
            .field("folder", &self.folder)
            .field("with_passwords", &self.with_passwords)
            .field("plaintext", &self.plaintext)
            .field("passphrase", &"«redacted»")
            .field("summary", &self.summary)
            .field("note", &self.note)
            .field("replace", &self.replace)
            .finish()
    }
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self::new("emuterra")
    }
}

/// The **formats** as the options of the panel's **select**.
///
/// ## Why the value is the format's own name
///
/// Because the name is the **machine's** word for the format: the CLI's
/// `--format` takes it, the setting `export.default_format` holds it and
/// [`ExportFormat::parse`] reads it — so the panel hands back exactly what
/// the command line would have taken. The **label** is the catalogue's word
/// (*JSON*, *CSV*, *Excel (.xlsx)*), so the panel reads in the reader's
/// language.
pub fn format_options() -> Vec<SelectOption> {
    ExportFormat::ALL
        .iter()
        .map(|format| SelectOption {
            value: format.name().to_string(),
            label: emuterra_session::i18n::translate(format.label_key()),
        })
        .collect()
}

impl ExportDialog {
    /// A panel over the default format.
    pub fn new(format: &str) -> Self {
        Self {
            format: format.to_string(),
            path: String::new(),
            folder: String::new(),
            with_passwords: false,
            plaintext: false,
            passphrase: String::new(),
            summary: None,
            note: None,
            replace: None,
        }
    }

    /// The format in force, or `None` when the name is not one.
    pub fn format(&self) -> Option<ExportFormat> {
        ExportFormat::parse(&self.format)
    }

    /// Whether the second confirmation is **needed**.
    ///
    /// It is needed when the passwords are included **and** the format writes
    /// them in plain text — the JSON, the CSV and the Excel sheet. The native
    /// format is encrypted and the mRemoteNG one is encrypted with
    /// mRemoteNG's own scheme, so neither asks.
    pub fn needs_confirmation(&self) -> bool {
        self.with_passwords
            && self
                .format()
                .is_some_and(|f| f.needs_plaintext_confirmation())
    }

    /// Whether the export may go ahead.
    ///
    /// **The rule and the reason**: a plain-text export with the passwords has
    /// to be confirmed twice — the switch *Include passwords* and the
    /// confirmation *Write them in plain text* — because the second one is the
    /// one that says "anyone who opens this file can read them".
    pub fn may_export(&self) -> bool {
        !self.needs_confirmation() || self.plaintext
    }

    /// The warning the panel shows when the confirmation is needed.
    ///
    /// It **names the file**, because a warning that does not say which file
    /// is a warning about a file the person cannot see.
    pub fn warning(&self) -> Option<String> {
        if !self.needs_confirmation() {
            return None;
        }
        let file = if self.path.trim().is_empty() {
            tr!("export-dialog.the-file-you-name")
        } else {
            self.path.clone()
        };
        Some(tr!("export-dialog.plaintext-warning", "file" => &file))
    }

    /// Puts the summary in the panel.
    pub fn with_summary(mut self, summary: ExportSummary) -> Self {
        self.summary = Some(summary);
        self
    }

    /// The panel, as the window draws it.
    pub fn modal(&self) -> Modal {
        // The **format** is a **choice**, not a field to type into: the
        // panel knows the seven names, and a name spelled wrong is a format
        // the export cannot write — a typo that used to yield no format at
        // all, silently.
        //
        // The **default** is the format the panel was opened with; a name
        // that is not one of the seven is not a format, so the panel
        // starts on the first one (the native format) rather than on a
        // value it cannot hold.
        let format_row = {
            let options = format_options();
            let default = ExportFormat::parse(&self.format)
                .map(|format| format.name())
                .unwrap_or(ExportFormat::Emuterra.name());
            let selected = options
                .iter()
                .position(|option| option.value == default)
                .unwrap_or(0);
            ModalRow::Select {
                key: FORMAT.to_string(),
                label: tr!("export-dialog.format").to_string(),
                options,
                selected,
            }
        };
        let mut rows: Vec<ModalRow> = vec![
            format_row,
            // The sentence under the format choice says what the export carries.
            ModalRow::Help(tr!("export-dialog.the-sessions-the-folder-tree").to_string()),
            ModalRow::Input {
                key: PATH.to_string(),
                label: tr!("export-dialog.file").to_string(),
                field: Field::with_text(&self.path),
            },
            ModalRow::Input {
                key: FOLDER.to_string(),
                label: tr!("export-dialog.folder-empty-all").to_string(),
                field: Field::with_text(&self.folder),
            },
            ModalRow::Choice {
                key: WITH_PASSWORDS.to_string(),
                label: tr!("export-dialog.include-passwords").to_string(),
                selected: self.with_passwords,
            },
        ];
        if self.format().is_some_and(|f| {
            f.passwords() == emuterra_session::exporters::PasswordCarriage::Encrypted
        }) {
            rows.push(ModalRow::Input {
                key: PASSPHRASE.to_string(),
                label: tr!("export-dialog.export-passphrase").to_string(),
                field: Field::with_text(&self.passphrase).masked(true),
            });
        }
        if self.needs_confirmation() {
            rows.push(ModalRow::Choice {
                key: PLAINTEXT.to_string(),
                label: tr!("export-dialog.write-them-in-plain-text").to_string(),
                selected: self.plaintext,
            });
        }
        if let Some(warning) = self.warning() {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: warning,
            });
        }
        let replacing = self.replace.as_deref() == Some(self.path.as_str());
        if replacing {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Warning,
                text: tr!("export-dialog.replace-warning", "file" => &self.path),
            });
        }
        if let Some(summary) = &self.summary {
            for line in summary.lines() {
                // The **summary** is a **help line**: it describes what the
                // export will carry, so it is drawn at the **controls'** x —
                // the column the values stand in — and not at the label
                // column's x where it stood under the labels.
                rows.push(ModalRow::Help(line));
            }
        }
        if let Some(note) = &self.note {
            rows.push(ModalRow::InfoBar {
                tone: crate::modal::Tone::Error,
                text: note.clone(),
            });
        }
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!("button-cancel")),
                ModalButton::new(
                    EXPORT,
                    if replacing {
                        tr!("button-replace")
                    } else {
                        tr!("button-export")
                    },
                )
                .primary(),
            ],
            // **Cancel is the default**: the panel is asking for a file and a
            // format, and nothing has been written yet.
            selected: 0,
        });
        let title = self.summary.as_ref().map_or_else(
            || tr!(TITLE),
            |summary| {
                let count = summary.hosts;
                let text = count.to_string();
                tr_counted!(TITLE_FOR_KEYS, count, "count" => &text)
            },
        );
        Modal::new(title, rows)
            .with_purpose(ModalPurpose::Manager)
            .with_min_rows(8)
            .with_help_kind("export-dialog-modal")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passwords_are_off_until_they_are_asked_for() {
        let d = ExportDialog::new("json");
        assert!(!d.with_passwords);
        assert!(d.may_export());
    }

    #[test]
    fn a_plain_text_export_with_passwords_needs_the_second_confirmation() {
        let mut d = ExportDialog::new("json");
        d.with_passwords = true;
        assert!(d.needs_confirmation());
        assert!(!d.may_export(), "the confirmation has not been given");
        d.plaintext = true;
        assert!(d.may_export());
    }

    #[test]
    fn the_warning_names_the_file() {
        let mut d = ExportDialog::new("csv");
        d.with_passwords = true;
        d.path = "/tmp/sessions.csv".to_string();
        let w = d.warning().expect("the warning");
        assert!(w.contains("/tmp/sessions.csv"), "{w}");
    }

    #[test]
    fn an_encrypted_format_does_not_ask_for_the_confirmation() {
        let mut d = ExportDialog::new("emuterra");
        d.with_passwords = true;
        assert!(!d.needs_confirmation());
        assert!(d.may_export());
    }
}
