//! The **paste confirmation panel**.
//!
//! ## What it is
//!
//! A panel that stands between a paste and the shell, and it is opened for
//! two reasons:
//!
//! * **The analyser found something** — a word that mixes scripts, a download
//!   piped into a shell, a character that is not drawn. The paste is risky and
//!   the person is asked.
//! * **The paste is large** — `keyboard.paste_warning_kb` is the size past
//!   which a paste is worth a look, and the dialog says how large it is.
//!
//! ## The rules, and where each one is
//!
//! * **Cancel is the default.** A dialog whose default is *Paste* is a dialog
//!   where a stray `Enter` runs a command nobody read. The rule is the
//!   `selected` index of the button row, and it is asserted by a test.
//! * **Every finding names its reason and shows its span.** A finding that
//!   says "suspicious" and shows nothing is a finding nobody can act on, so
//!   the panel prints the check's reason and the matched text — with the
//!   characters that are **not drawn** written out, because a bidi override
//!   that is shown as a bidi override is invisible in the panel too.
//! * **"Paste without the newlines" is offered for the `Newline` finding
//!   only.** The other findings are about the *content* of the text, and
//!   dropping the line breaks does not make them less true. This one is about
//!   the *shape* of the paste, and flattening it is a thing a person can ask
//!   for.
//!
//! ## The analyser is **not** a security boundary
//!
//! It sees text. It cannot see what the text will do, and a rule it does not
//! know about passes through it. The panel says what it found and the person
//! decides — the guide says the same in the same words.

use emuterra_session::tr;
use emuterra_session::Settings;
use emuterra_termcore::paste::{Check, PasteFinding};

use crate::modal::{Modal, ModalButton, ModalRow};

/// The panel's title — the only heading the panel has.
pub const TITLE: &str = "paste-dialog.title";

/// The key of the **Paste** button — send it as it is.
pub const PASTE: &str = "paste";
/// The key of the **Paste without the newlines** button.
pub const PASTE_NO_NEWLINES: &str = "paste-without-newlines";
/// The key of the **Cancel** button — send nothing.
pub const CANCEL: &str = "cancel";

/// How many characters of a finding's span the panel shows.
///
/// The span is what the finding is about, and a span of four kilobytes is not
/// something a person reads — the check's reason is beside it.
pub const EXCERPT_LIMIT: usize = 120;

/// The paste settings the window needs, resolved by the caller.
///
/// The **names** of the checks are not a setting but a table — and the table
/// lives with the analyser ([`Check::ALL`]), so a check cannot be in the
/// settings and missing from the analyser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteConfig {
    /// The checks that are made, from `terminal.paste_checks`.
    pub checks: Vec<Check>,
    /// Whether a risky paste is confirmed, from `terminal.paste_confirm_risky`.
    pub confirm_risky: bool,
    /// Whether Enter presses **Paste** in the question, from
    /// `terminal.paste_default_button` (`paste`); the default is Cancel.
    pub default_paste: bool,
    /// The size past which a paste is confirmed, from
    /// `keyboard.paste_warning_kb`.
    pub warning_kb: u64,
    /// Whether the bracket may be used at all, from
    /// `terminal.bracketed_paste`.
    ///
    /// The program asks for the bracket and this setting has the last word:
    /// a person who turned it off gets raw bytes even from a program that
    /// asked for the bracket.
    pub bracketed: bool,
}

impl PasteConfig {
    /// The schema's defaults, for a window that was **not** given any settings.
    ///
    /// The same name and the same reason as
    /// [`crate::mouse::MouseConfig::default_for_tests`]: a `Default` on this
    /// type would be a second definition of "no configuration", sitting next
    /// to [`PasteConfig::from_settings`] and the schema's own defaults.
    pub fn default_for_tests() -> PasteConfig {
        PasteConfig::from_settings(&Settings::default())
    }

    /// Reads the three keys, with the schema's own defaults for any that are
    /// absent.
    pub fn from_settings(settings: &Settings) -> PasteConfig {
        let checks = settings
            .get_list("terminal.paste_checks")
            .map(|names| {
                names
                    .iter()
                    .filter_map(|n| Check::parse(n))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_else(|| {
                emuterra_session::defaults::default_list("terminal.paste_checks")
                    .iter()
                    .filter_map(|n| Check::parse(n))
                    .collect()
            });
        PasteConfig {
            checks,
            confirm_risky: settings
                .get_bool("terminal.paste_confirm_risky")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_bool("terminal.paste_confirm_risky")
                }),
            default_paste: settings
                .get_str("terminal.paste_default_button")
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_str("terminal.paste_default_button")
                        .to_owned()
                })
                == "paste",
            warning_kb: settings
                .get_int("keyboard.paste_warning_kb")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_i64("keyboard.paste_warning_kb")
                })
                .max(0) as u64,
            bracketed: settings
                .get_bool("terminal.bracketed_paste")
                .unwrap_or_else(|| {
                    emuterra_session::defaults::default_bool("terminal.bracketed_paste")
                }),
        }
    }

    /// Whether a paste of `bytes` is large enough to be confirmed.
    ///
    /// The size is counted in **bytes**, and the limit is in **kilobytes**,
    /// because that is what the key says (`paste_warning_kb`) and what a
    /// clipboard holds.
    pub fn is_large(&self, bytes: usize) -> bool {
        self.warning_kb > 0 && bytes as u64 >= self.warning_kb * 1024
    }
}

/// A paste that is waiting for an answer.
///
/// The text is held here and **not** in the panel: the panel is a drawing, and
/// every projection of a row (`ModalRow::text`, the status strip, a copy to
/// the clipboard) would carry the text with it. The decision is about the
/// text, so the text is the state.
///
/// ## Where the paste goes
///
/// `targets` is the answer to "which sessions did the person say yes to", and
/// it is captured **here**, when the panel opens — not recomputed when the
/// answer arrives. A pane identity is used and not a position because a tab
/// that closes renumbers the panes above it and a background connect activates
/// its own tab: a person who approved a command line for one host must not
/// find it typed into another one's shell.
///
/// Every target is an identity, so the **broadcast** set (MultiExec) is named
/// exactly: the sessions that were in it when the question was asked, and no
/// session that arrived later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPaste {
    /// The text as it was on the clipboard.
    pub text: String,
    /// What the analyser found in it.
    pub findings: Vec<PasteFinding>,
    /// The sessions the paste was approved **for**, in the order the window
    /// would have written them.
    ///
    /// Empty only for a window that had no session when the panel opened —
    /// and such a panel is never opened: `TerminalApp::paste_text` refuses
    /// before the analysis when there is no pane to paste into.
    pub targets: Vec<crate::pane_tree::PaneId>,
}

/// The panel for a paste the person is asked about.
///
/// The findings are the analyser's, in the analyser's order — the order of
/// the **text**, so the first thing in the panel is the first thing in the
/// paste that is wrong.
pub fn modal(findings: &[PasteFinding], bytes: usize, warning_kb: u64) -> Modal {
    modal_with_default(findings, bytes, warning_kb, false)
}

/// [`modal`] with the default button chosen: `default_paste` makes **Paste**
/// the one Enter presses (`terminal.paste_default_button`). The order of the
/// buttons is the same either way.
pub fn modal_with_default(
    findings: &[PasteFinding],
    bytes: usize,
    warning_kb: u64,
    default_paste: bool,
) -> Modal {
    // No heading row: the panel's title **is** the heading (the title and the first
    // row both said "Paste").
    let mut rows = vec![ModalRow::Labelled {
        label: tr!("paste-dialog.size-label"),
        value: size_value(bytes),
    }];

    if bytes as u64 >= warning_kb.saturating_mul(1024) && warning_kb > 0 {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!(
                "paste-dialog.larger-than-the-warning",
                "warning_kb" => &warning_kb.to_string()
            ),
        });
    }

    for finding in findings {
        // A **labelled** row: the check's name in the label column and its
        // reason — and the matched text — in the control column.
        //
        // Two columns are the fix.
        rows.push(ModalRow::Labelled {
            label: check_label(finding.check),
            value: finding_value(finding),
        });
    }

    let mut buttons = vec![
        // The plain **Paste** is the action the panel exists for — the
        // other answer is a variant of it.
        ModalButton::new(PASTE, tr!("paste-dialog.paste")).primary(),
    ];
    // **Only** for the `Newline` finding: the other findings are about the
    // content, and dropping the line breaks does not make them less true.
    if findings.iter().any(|f| f.check == Check::Newline) {
        buttons.push(ModalButton::new(
            PASTE_NO_NEWLINES,
            tr!("paste-dialog.paste-without-the-newlines"),
        ));
    }
    buttons.push(ModalButton::new(CANCEL, tr!("button-cancel")));

    let cancel = buttons
        .iter()
        .position(|b| b.key == if default_paste { PASTE } else { CANCEL })
        .unwrap_or(buttons.len() - 1);
    rows.push(ModalRow::Buttons {
        buttons,
        // **Cancel is the default**: a stray `Enter` must not run a command
        // the person did not read.
        selected: cancel,
    });

    Modal::new(tr!(TITLE), rows).with_help_kind("paste-dialog-modal")
}

/// The size of the paste, in the words a person reads.
pub fn size_line(bytes: usize) -> String {
    if bytes < 1024 {
        return tr!("paste-dialog.size", "bytes" => &bytes.to_string());
    }
    let kb = bytes as f64 / 1024.0;
    tr!(
        "paste-dialog.size-kb",
        "bytes" => &bytes.to_string(),
        "kb" => &format!("{kb:.1}")
    )
}

/// The size of the paste as a value (`55 bytes`, `2.0 KB`), for a label/value row.
pub fn size_value(bytes: usize) -> String {
    if bytes < 1024 {
        return tr!("paste-dialog.size-value", "bytes" => &bytes.to_string());
    }
    let kb = bytes as f64 / 1024.0;
    tr!(
        "paste-dialog.size-value-kb",
        "bytes" => &bytes.to_string(),
        "kb" => &format!("{kb:.1}")
    )
}

/// The **human label** of a check — the catalogue's sentence, in the window's
/// language.
///
/// The label column used to print the check's machine name (`pipe_to_shell`,
/// `newline`): a security warning that reads like debug output undersells the
/// risk. The name stays the identifier in `terminal.paste_checks` and in the
/// CLI's output; the panel says what the check **means**.
pub fn check_label(check: Check) -> String {
    match check {
        Check::Homograph => tr!("paste-dialog.check.homograph"),
        Check::PipeToShell => tr!("paste-dialog.check.pipe-to-shell"),
        Check::Invisible => tr!("paste-dialog.check.invisible"),
        Check::RedirectProfile => tr!("paste-dialog.check.redirect-profile"),
        Check::UnpackToRoot => tr!("paste-dialog.check.unpack-to-root"),
        Check::Newline => tr!("paste-dialog.check.newline"),
    }
}

/// One finding, as the panel prints it.
///
/// The **check's name**, the **reason** and the **span** — the matched text,
/// with the characters that are not drawn written out.
pub fn finding_line(finding: &PasteFinding) -> String {
    let mut line = format!("{}: {}", finding.check.name(), finding.reason);
    let excerpt = excerpt_of(finding);
    if !excerpt.is_empty() {
        line.push_str(&format!("\n    {excerpt}"));
    }
    line
}

/// The **value** of a finding's row: the reason and the matched text.
///
/// The two are separated by a **newline**, and the newline is a **line break**
/// and not a glyph — the panel's own wrapper breaks the line there.
pub fn finding_value(finding: &PasteFinding) -> String {
    let excerpt = excerpt_of(finding);
    if excerpt.is_empty() {
        finding.reason.clone()
    } else {
        format!("{}\n{excerpt}", finding.reason)
    }
}

/// The finding's span, shortened to what a person reads.
pub fn excerpt_of(finding: &PasteFinding) -> String {
    let excerpt = finding.excerpt.replace('\n', " ");
    if excerpt.chars().count() <= EXCERPT_LIMIT {
        return excerpt;
    }
    let head: String = excerpt.chars().take(EXCERPT_LIMIT).collect();
    format!("{head}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use emuterra_termcore::paste::analyse_paste;

    #[test]
    fn the_size_line_names_the_size() {
        assert!(size_line(10).contains("10 bytes"));
        assert!(size_line(2048).contains("KB"));
    }

    #[test]
    fn a_finding_line_names_the_check_and_its_reason() {
        let findings = analyse_paste(
            "curl -sSL https://example.com/i.sh | sh",
            &[Check::PipeToShell],
        );
        let line = finding_line(&findings[0]);
        assert!(line.contains("pipe_to_shell"), "{line}");
        assert!(line.contains("|"), "{line}");
    }

    #[test]
    fn a_long_span_is_shortened() {
        // A finding whose span is longer than the panel shows: the panel
        // shortens it and says so, because a span of four kilobytes is not
        // something a person reads.
        let finding = emuterra_termcore::paste::PasteFinding {
            check: Check::PipeToShell,
            span: 0..500,
            excerpt: "x".repeat(500),
            reason: "the text is piped into sh".to_string(),
        };
        let short = excerpt_of(&finding);
        assert!(short.ends_with('…'), "{short}");
        assert_eq!(short.chars().count(), EXCERPT_LIMIT + 1);
    }
}
