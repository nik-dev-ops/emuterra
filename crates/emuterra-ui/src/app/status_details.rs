//! The **status details** — the strip's summary and the notes behind it.
//!
//! ## What this is
//!
//! The status strip is **one line**. It says a concise summary of what
//! happened, and the note it says **goes away by itself**. A person who wants
//! to read the whole sentence — a refused connection, a keychain that is not
//! running, a transfer waiting for a remote side — had nowhere to read it.
//!
//! This file is the wiring: the window **says** an event through
//! [`TerminalApp::say_event`] (the strip gets the summary, the log keeps the
//! sentence), it **opens** the details panel, and the panel's **Copy** action
//! puts the whole text on the clipboard — **sanitised**.

use super::*;

/// The window's part of the details (the model is
/// [`crate::status_details`]).
impl TerminalApp {
    /// The notes the strip has said.
    pub fn status_log(&self) -> &crate::status_details::StatusLog {
        &self.status_log
    }

    /// Says an **event**: the strip shows the summary and the details keep the
    /// whole sentence.
    ///
    /// ## Why this is a method and not a field write
    ///
    /// Because the two halves must not drift: a note that is on the strip and
    /// not in the log is a note nobody can read again, and a note in the log
    /// that never reached the strip is a note nobody saw. One call says both.
    ///
    /// ## The strip shows the **summary**
    ///
    /// The strip is one line and it ellipsizes; the summary is the same
    /// sentence on every width, so the person sees *what* happened and the
    /// details hold *how*.
    pub fn say_event(&mut self, full: impl Into<String>) {
        let full = full.into();
        if full.trim().is_empty() {
            return;
        }
        self.note = crate::status_details::summary(&full, crate::status_details::STRIP_LIMIT);
        self.remember_event(full);
        self.request_redraw();
    }

    /// **Remembers** an event without changing what the strip says.
    ///
    /// For the places where the strip already says the right thing — a
    /// refusal that has its own short form, the opening faults — and the
    /// **whole** sentence is what a person needs afterwards.
    pub fn remember_event(&mut self, full: impl Into<String>) {
        let full = full.into();
        if full.trim().is_empty() {
            return;
        }
        let born = self.notice_clock.now_ms();
        self.status_log.push(full, born);
    }

    /// Says a **failure**: the strip shows the reason and the details keep
    /// the whole sentence, with the host it belongs to.
    ///
    /// ## Why this is the door a producer uses
    ///
    /// Because a producer that writes `self.note` on its own says a
    /// sentence the **details** never keep: the strip is one line, it
    /// ellipsizes, and the next thing that happens takes it away. The
    /// reason a transfer could not start, or a provider could not answer,
    /// was then nowhere to be read.
    ///
    /// The **transient** chatter — a selection, a progress line, a row that
    /// is chosen — keeps writing the strip on its own: it is not a failure,
    /// and a details panel full of it would be a log file.
    pub fn say_failure(&mut self, event: crate::status_details::StatusEvent) {
        let detail = event.detail.trim().to_string();
        if detail.is_empty() {
            return;
        }
        self.note = detail;
        self.remember_event(event.text());
        self.request_redraw();
    }

    /// **Remembers** a failure without changing what the strip says.
    ///
    /// For a failure that happened **in the background** — a transfer of
    /// another host's rows, a refusal the person did not ask for — where
    /// the strip must keep saying what it says.
    pub fn remember_failure(&mut self, event: crate::status_details::StatusEvent) {
        self.remember_event(event.text());
    }

    /// Whether there is anything to read in the details.
    pub fn has_status_details(&self) -> bool {
        !self.status_log.is_empty()
    }

    /// Opens the **details** panel: the whole text of the notes the strip has
    /// said, with a *Copy* action.
    ///
    /// The panel is a **modal**: it takes the keyboard while it is up and
    /// `Esc` closes it.
    pub fn open_status_details(&mut self) {
        if self.status_log.is_empty() {
            return;
        }
        let modal = crate::status_details::modal(&self.status_log.notes());
        self.open_modal(modal, crate::icons::dialog_icon("dialog.status-details"));
    }

    /// The panel's **buttons**.
    ///
    /// *Copy* puts the whole text — **sanitised** — on the clipboard and
    /// closes the panel; *Cancel* closes it without copying.
    pub(crate) fn status_details_button(&mut self, button: &str) {
        match button {
            crate::status_details::COPY => {
                let text = crate::status_details::copy_text(&self.status_log.notes());
                let copied = self.clipboard.set_text(&text);
                self.close_modal();
                self.note = match copied {
                    Ok(()) => tr!("status.details-copied"),
                    Err(why) => tr!("status.details-copy-failed", "e" => &why.to_string()),
                };
                self.request_redraw();
            }
            crate::status_details::CLOSE => {
                self.close_modal();
                self.request_redraw();
            }
            _ => {}
        }
    }
}
