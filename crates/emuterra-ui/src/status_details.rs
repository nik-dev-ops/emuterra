//! The **status details** — the full text of the notes the strip has said.
//!
//! ## What the strip is and what this is
//!
//! The status strip is **one line**: it says a concise summary and it
//! **ellipsizes** what does not fit. A note that has expired — a refused
//! connection, a transfer waiting for a remote side, a keychain that is not
//! running — is therefore **gone** the moment the next thing happens, and a
//! person who wants to read the whole sentence has nowhere to read it.
//!
//! This module is the other half: it **keeps** the notes (the last
//! [`MAX_NOTES`]), it **summarises** them for the strip, and it builds the
//! **panel** that shows the whole text with a **Copy** action.
//!
//! ## Why the model is a separate module
//!
//! Because the rule "the strip says the summary and the details keep the
//! sentence" is a rule a test can ask about with two strings, and a rule that
//! lives in the window's frame code can only be asked about with a display
//! server. The model is here; the window wires it.
//!
//! ## The **copy** is sanitised
//!
//! A note is a sentence the window said, and a sentence may carry a path, a
//! host and a **reason**. It must never carry a secret: the copy goes to the
//! clipboard, and the clipboard is the one place in the program that a person
//! pastes into something else. [`sanitize`] takes the value out of anything
//! that looks like a credential before the text is copied.

use std::collections::VecDeque;

use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow, Tone};

/// How many notes are **kept**.
///
/// The last twenty: enough for the two failures of an afternoon and the
/// keychain notice of the morning, and few enough that the panel is not a
/// log file.
pub const MAX_NOTES: usize = 20;

/// How long the strip's **summary** of a note may be, in characters.
///
/// The strip is one line and it ellipsizes by **width**; this is the
/// **character** cut that happens before that, so that the summary is the
/// same sentence on every width and a test can ask about it without a font.
pub const STRIP_LIMIT: usize = 72;

/// The **key** of the panel's *Copy* button.
pub const COPY: &str = "status-details-copy";

/// The **key** of the panel's *Close* button.
pub const CLOSE: &str = "status-details-close";

/// What a **status event** is about — the kind of thing that failed.
///
/// The kind is **typed** so that a producer cannot quietly write a sentence
/// on the strip and leave the details empty: every durable failure goes
/// through one of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusEventKind {
    /// A **transfer**: it could not start, or it failed on the way.
    Transfer,
    /// An **assistant** request: the provider could not answer it.
    Assistant,
    /// A **file operation** on the server (delete, rename, new folder,
    /// permissions) that did not work.
    FileOperation,
}

/// A failure the **details** keep: what failed, whose it was, and why.
///
/// ## Why the subject is part of the event
///
/// Because the window's one queue list holds **several hosts'** rows, and
/// two transfers can fail with the same sentence. The host the failure
/// belongs to travels with it, so the person reading the details knows
/// **which** transfer the sentence is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusEvent {
    /// What kind of thing failed.
    pub kind: StatusEventKind,
    /// The host (or owner) the event belongs to — `None` when the window
    /// does not know one.
    pub subject: Option<String>,
    /// The reason, in the strip's own words.
    pub detail: String,
}

impl StatusEvent {
    /// An event of a kind, for a subject, with a reason.
    ///
    /// An empty subject is **no** subject: the window does not know the
    /// host, and the details must not carry a placeholder that names one.
    pub fn new(kind: StatusEventKind, subject: Option<String>, detail: impl Into<String>) -> Self {
        let subject = subject
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        Self {
            kind,
            subject,
            detail: detail.into(),
        }
    }

    /// The sentence the **details** keep: the subject, when there is one,
    /// and the reason.
    ///
    /// The subject comes **first** and is separated by a colon, so a person
    /// reading a list of failures sees *whose* failure it is before *what*
    /// went wrong.
    pub fn text(&self) -> String {
        let detail = self.detail.trim();
        match self.subject.as_deref() {
            Some(subject) => format!("{subject}: {detail}"),
            None => detail.to_string(),
        }
    }
}

/// One note the strip said, kept after the strip has forgotten it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusNote {
    /// The **whole** sentence — not the summary the strip showed.
    pub text: String,
    /// When it was said, in milliseconds on the window's own clock.
    pub at_ms: u64,
}

/// The notes the strip has said, the **newest last**.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusLog {
    notes: VecDeque<StatusNote>,
}

impl StatusLog {
    /// The empty log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps a note, and says how many are kept.
    ///
    /// The **newest** note is the one a person is reading, so it is the one
    /// that is kept when the bound is reached.
    pub fn push(&mut self, text: impl Into<String>, at_ms: u64) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.notes.push_back(StatusNote { text, at_ms });
        while self.notes.len() > MAX_NOTES {
            self.notes.pop_front();
        }
    }

    /// The notes, **oldest first**.
    pub fn notes(&self) -> Vec<StatusNote> {
        self.notes.iter().cloned().collect()
    }

    /// How many notes are kept.
    pub fn len(&self) -> usize {
        self.notes.len()
    }

    /// Whether there is nothing to read.
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// The **newest** note, or `None` when there is none.
    pub fn latest(&self) -> Option<&StatusNote> {
        self.notes.back()
    }
}

/// The strip's **summary** of a note: the first `limit` characters, cut with
/// an ellipsis.
///
/// The cut is on **characters** and not on bytes, so a note in any language is
/// cut at the same place and never in the middle of a letter.
pub fn summary(text: &str, limit: usize) -> String {
    let text = text.trim();
    if limit == 0 || text.chars().count() <= limit {
        return text.to_string();
    }
    let cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// The text the **Copy** action puts on the clipboard.
///
/// Every kept note, the **newest first**, each on its own line, and each
/// **sanitised**.
pub fn copy_text(notes: &[StatusNote]) -> String {
    notes
        .iter()
        .rev()
        .map(|note| sanitize(&note.text))
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<String>>()
        .join("\n")
}

/// A note with anything that looks like a **credential** taken out of it.
///
/// ## What is taken out
///
/// The value of a `password`, `passphrase`, `secret` or `token` — written
/// `key=value` or `key: value` — is replaced by `«redacted»`.
///
/// ## Why this is here and not in the note
///
/// Because a note is said on the strip and the strip is in a screenshot; the
/// **copy** is the one that leaves the program. A window that said a secret
/// once has already failed, but a window that lets a person copy one has
/// failed in a way nobody can see afterwards.
pub fn sanitize(text: &str) -> String {
    const SECRETS: [&str; 4] = ["password", "passphrase", "secret", "token"];
    const REDACTED: &str = "«redacted»";
    let mut redacted = false;
    let mut out: Vec<String> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let lower = word.to_lowercase();
        let Some(key) = SECRETS.iter().find(|key| lower.starts_with(**key)) else {
            out.push(word.to_string());
            continue;
        };
        // The word is `password`, `password=` or `password:`.
        let after = &word[key.len()..];
        if after.is_empty() {
            // `password` on its own: the **value** is the next word.
            out.push(word.to_string());
            if let Some(value) = words.peek() {
                if !value.starts_with('«') {
                    out.push(REDACTED.to_string());
                    words.next();
                    redacted = true;
                }
            }
            continue;
        }
        if let Some(_value) = after.strip_prefix('=') {
            out.push(format!("{key}={REDACTED}"));
            redacted = true;
            continue;
        }
        if after.starts_with(':') {
            out.push(format!("{key}:"));
            if let Some(value) = words.peek() {
                if !value.starts_with('«') {
                    out.push(REDACTED.to_string());
                    words.next();
                    redacted = true;
                }
            }
            continue;
        }
        // The word only **starts** with the key's name (`secretary`): nothing
        // to take out.
        out.push(word.to_string());
    }
    if !redacted {
        // Nothing was taken out: the copied text is the **whole** sentence,
        // byte for byte.
        return text.to_string();
    }
    out.join(" ")
}

/// The **panel** that shows the notes in full, with a *Copy* action.
///
/// The panel is a **modal**: it is a question the window asks ("here is the
/// whole sentence — do you want it on the clipboard?"), it takes the keyboard
/// while it is up, and `Esc` closes it.
pub fn modal(notes: &[StatusNote]) -> Modal {
    let mut rows: Vec<ModalRow> = Vec::new();
    let mut footer_status = None;
    if notes.is_empty() {
        rows.push(ModalRow::InfoBar {
            tone: Tone::Plain,
            text: emuterra_session::tr!("status.details-empty"),
        });
    } else {
        // The **count** is said once, in the footer: how many of them there
        // are is the one fact a person cannot work out for themselves.
        footer_status = Some(emuterra_session::tr_counted!(
            crate::app::STATUS_DETAILS_COUNT_KEYS,
            notes.len(),
            "count" => &notes.len().to_string()
        ));
        // The **newest first**: the note a person is asking about is the one
        // that just happened.
        for note in notes.iter().rev() {
            rows.push(ModalRow::Text(note.text.clone()));
        }
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            // There is nothing to cancel in a panel that only shows messages:
            // the way out is **Close**.
            ModalButton::new(CLOSE, emuterra_session::tr!("button-close")),
            ModalButton::new(COPY, emuterra_session::tr!("button-copy")).primary(),
        ],
        // **Copy** is the default: the panel exists so that the sentence can
        // leave the window.
        selected: 1,
    });
    let mut modal = Modal::new(emuterra_session::tr!("status.details-title"), rows)
        .with_purpose(ModalPurpose::Manager)
        .with_min_rows(8);
    modal.footer_status = footer_status;
    modal
}

/// The tone a note is drawn in: the newest one is **plain**, and nothing here
/// is a failure — a failure has its own sentence.
pub fn tone() -> Tone {
    Tone::Plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_note_is_summarised_for_the_strip() {
        let text = "x".repeat(200);
        let cut = summary(&text, STRIP_LIMIT);
        assert_eq!(cut.chars().count(), STRIP_LIMIT);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn a_short_note_is_its_own_summary() {
        assert_eq!(summary("connected", STRIP_LIMIT), "connected");
    }

    #[test]
    fn the_log_keeps_the_last_twenty_notes() {
        let mut log = StatusLog::new();
        for i in 0..(MAX_NOTES + 5) {
            log.push(format!("note {i}"), i as u64);
        }
        assert_eq!(log.len(), MAX_NOTES);
        assert_eq!(log.latest().map(|n| n.text.as_str()), Some("note 24"));
    }

    #[test]
    fn a_secret_is_taken_out_of_the_copied_text() {
        let text = "connecting with password=hunter2 to 198.51.100.7";
        let safe = sanitize(text);
        assert!(!safe.contains("hunter2"), "{safe}");
        assert!(safe.contains("«redacted»"), "{safe}");
    }

    #[test]
    fn the_copied_text_is_the_whole_sentence() {
        let notes = vec![StatusNote {
            text: "the whole sentence about the keychain".to_string(),
            at_ms: 1,
        }];
        assert_eq!(copy_text(&notes), "the whole sentence about the keychain");
    }
}
