//! The **suggestion panel** — the one place in the window where a model's
//! answer becomes something a person can act on.
//!
//! ## What it is, and what it is not
//!
//! It is a [`Modal`] of the rows this window already draws: a heading, the
//! **exact** command, the model's reason, and four buttons — *Run here*,
//! *Copy*, *Edit…*, *Reject*. No new widget, and no drawing of its own.
//!
//! It is **not** the model call. The call belongs to `emuterra-ai`, and this
//! crate does not depend on it: that crate carries an HTTP client, and a
//! window that linked one would put the whole TLS stack into the GUI's closure
//! for a panel that draws four buttons. So the panel carries the **three
//! facts** the AI crate's `Suggestion` holds and computes none of them — see
//! [`Suggestion`] — and the answer arrives through [`ask_on_a_worker`], which
//! runs whatever work the caller hands it on a thread and returns the
//! receiving half. That is the shape of [`crate::prompt`]'s bridge: the work
//! that can block is on a worker, and the event loop only ever polls.
//!
//! ## Four rules, and each is a decision
//!
//! 1. **The text that runs is the text that is shown**. The panel has a row
//!    whose text is the model's string **byte for byte** — no prefix, no
//!    ellipsis, no trimming — and *Run here* writes those bytes into the
//!    session and nothing else. A test compares the command row with the string
//!    it was given, and another compares the transport's bytes with it.
//! 2. **Nothing runs without a click.** The panel is a question, and opening it
//!    sends the session **zero** bytes. *Reject* is the button the panel opens
//!    on, so a stray `Enter` refuses rather than runs. The rule is the
//!    `selected` index of the buttons row and a test asserts it on the open
//!    panel.
//! 3. **The mark is a warning and not a decision**. A command that changes the
//!    system carries the sentence [`CHANGES_SYSTEM_NOTE_KEY`] **above** it, and
//!    the panel does not compute that itself: the mark is the AI crate's one
//!    pure function over the words, and a second answer here would be the
//!    answer that is wrong. It changes nothing else — the default button is
//!    *Reject* either way.
//! 4. **A command is typed, not executed**. *Run here* writes the text into the
//!    session as **keyboard input** — the same
//!    [`crate::session::Session::write_input`] a paste uses — so the shell's
//!    history and its `sudo` interaction see it. There is no `exec` channel in
//!    this crate, and the person's own `Enter` is what runs it.
//!
//! ## The CLI's half
//!
//! The CLI **prints** a command (`emt ai …`) and never runs one, so *Run
//! here* has no command by definition and *Copy* and *Edit…* are the window's
//! own editing.

use emuterra_session::tr;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow};

/// The panel's title.
pub const TITLE: &str = "ai-panel.title";

/// The title of the panel *Edit…* opens.
pub const EDIT_TITLE: &str = "ai-panel.edit-title";

/// The key of the *Run here* button — type the command into the session.
pub const RUN_HERE: &str = "run-here";
/// The key of the *Copy* button — put the command on the clipboard.
pub const COPY: &str = "copy";
/// The key of the *Edit…* button — open the command in a field.
pub const EDIT: &str = "edit";
/// The key of the *Reject* button — run nothing, and it is the **default**.
pub const REJECT: &str = "reject";

/// The key of the edit panel's field, and the value *Run here* reads.
pub const COMMAND_KEY: &str = "command";

/// The catalogue key that carries the **sentence** the window says when the
/// session a suggestion came from is **gone**.
///
/// The suggestion is refused with it: the command was asked about one session
/// and that session is not there any more, so there is nowhere the command may
/// be typed.
pub const ORIGIN_GONE_KEY: &str = "ai-panel.origin-gone";

/// The catalogue key that carries the **sentence** a command that changes the
/// system is drawn with.
///
/// The English value of this key is that sentence, and the test that pins the
/// two together is `the_mark_is_the_ai_crates_sentence`.
pub const CHANGES_SYSTEM_NOTE_KEY: &str = "ai-panel.changes-system";

/// A **suggestion** — the model's command, its reason and the mark.
///
/// ## Why the mark is a field and not a computation
///
/// Because "does this command change the system" has **one** answer, and it is
/// `emuterra_ai::action::command_changes_system`, a pure function over the
/// words of the command. A panel that worked it out again would be a second
/// answer, and the second answer is the one that is wrong. So the value
/// arrives decided, and this module only draws it.
///
/// The three fields are plain strings because this crate does not depend on
/// `emuterra-ai` — see the module comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// The command, **exactly** as the model wrote it.
    pub command: String,
    /// Why the command is the right one — the model's own sentence.
    pub reason: String,
    /// Whether the command changes the system.
    pub changes_system: bool,
    /// **Where the request came from** — the session and the pane it was made
    /// for.
    ///
    /// The window sets it when the answer arrives (a provider never does), and
    /// *Run here* and the audit line read **it** and not the focused pane: a
    /// focus that changed while the model was answering must not redirect the
    /// command or mis-attribute the line.
    ///
    /// `None` for a suggestion that was not asked for over a session — one the
    /// window opened by itself, with no request behind it.
    pub origin: Option<Origin>,
}

/// The **origin** of a suggestion — the session and the pane the request was
/// made for.
///
/// The two facts travel together because they answer two questions: *which
/// session* is the command about (the audit line) and *which pane* may be
/// typed into (*Run here*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    /// The identity of the **session** the request was gathered from.
    pub session: u64,
    /// The identity of the **pane** that session belongs to.
    pub pane: crate::pane_tree::PaneId,
}

impl Suggestion {
    /// A suggestion of a command, a reason and the mark the caller decided.
    pub fn new(
        command: impl Into<String>,
        reason: impl Into<String>,
        changes_system: bool,
    ) -> Suggestion {
        Suggestion {
            command: command.into(),
            reason: reason.into(),
            changes_system,
            origin: None,
        }
    }

    /// The suggestion **with its origin** — the window's own answer.
    ///
    /// A provider never calls this: the origin is a fact of the **window**,
    /// and the window attaches it to the answer it received.
    pub fn with_origin(mut self, origin: Origin) -> Suggestion {
        self.origin = Some(origin);
        self
    }

    /// The **origin** of the suggestion, when it has one.
    pub fn origin(&self) -> Option<Origin> {
        self.origin
    }
}

/// One answer on its way from the worker to the window.
///
/// A **value and not a callback**, for the reason [`crate::prompt`] gives: a
/// worker that called into the window would run on the worker's thread, and
/// the window would be rebuilt from a thread that owns no GPU state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The model answered with a command.
    Suggestion(Suggestion),
    /// The call failed, with the sentence the person is shown.
    Failed(String),
}

/// The receiving half of [`ask_on_a_worker`].
///
/// It is the worker's answer and the window polls it once a frame; nothing
/// here blocks unless the caller asks it to.
pub struct AnswerChannel(Receiver<Answer>);

impl AnswerChannel {
    /// The answer, if it has arrived — and never a wait.
    pub fn try_recv(&self) -> Option<Answer> {
        match self.0.try_recv() {
            Ok(answer) => Some(answer),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }

    /// The answer, waiting at most `timeout`.
    ///
    /// A caller that asks this on the event loop is the defect the module
    /// exists to prevent; it is here for the tests and for a process that is
    /// shutting down.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Answer, RecvTimeoutError> {
        self.0.recv_timeout(timeout)
    }
}

/// Runs `work` on a **thread of its own** and returns the channel its answer
/// arrives on.
///
/// ## Why a thread and a channel
///
/// A model call is a socket and a socket waits. The window's event loop must
/// not, so the call runs on a worker and the window polls [`AnswerChannel`]
/// once a frame — the shape of [`crate::prompt`]'s bridge. The function
/// returns **at once**; that is what a test asserts by handing it work that
/// cannot finish until the test says so.
///
/// ## Why the work is a closure and not a `Provider`
///
/// Because this crate does not depend on `emuterra-ai`: the caller names what
/// to send and what to do with the answer, and the panel only owns the seam.
pub fn ask_on_a_worker<F>(work: F) -> AnswerChannel
where
    F: FnOnce() -> Result<Suggestion, String> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let answer = match work() {
            Ok(suggestion) => Answer::Suggestion(suggestion),
            Err(reason) => Answer::Failed(reason),
        };
        // A window that went away is not a fault of the worker: the receiver is
        // dropped and there is nobody left to tell.
        let _ = sender.send(answer);
    });
    AnswerChannel(receiver)
}

/// The panel for a suggestion.
///
/// The rows are, in order: the heading, the **mark** when there is one, the
/// command, the reason, and the buttons. The mark is above the command on
/// purpose — it is read before the thing it warns about.
///
/// The command is a row of its own, with **nothing in front of it**, so the
/// text the person reads is the text that will be typed: a `Command: ` prefix
/// would put six characters into the panel that are not in the command, and a
/// test that compares the row with the string would have to strip them.
pub fn modal(suggestion: &Suggestion) -> Modal {
    let mut rows = Vec::with_capacity(5);
    rows.push(ModalRow::Heading(tr!(TITLE)));
    if suggestion.changes_system {
        // The mark is a warning info bar, above the command it warns about.
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!(CHANGES_SYSTEM_NOTE_KEY),
        });
    }
    rows.push(ModalRow::Code(suggestion.command.clone()));
    // The reason is drawn **when there is one**: the model's answer is one
    // text, and a provider that has no separate reason would otherwise draw
    // "Why: " over an empty half. A row of no content is not a row.
    if !suggestion.reason.trim().is_empty() {
        rows.push(ModalRow::Help(why_text(&suggestion.reason)));
    }
    rows.push(ModalRow::Buttons {
        buttons: buttons(),
        // **Reject is the default**: the index of the button the row opens
        // on, and the one a stray `Enter` answers with.
        selected: reject_index(),
    });
    Modal::new(tr!(TITLE), rows).with_help_kind("ai-panel-modal")
}

/// The panel *Edit…* opens: the same command in a field the person can change.
///
/// The mark is drawn here too, because the command may still change the system
/// and a person editing it has the same need to be told.
pub fn edit_modal(suggestion: &Suggestion) -> Modal {
    let mut rows = Vec::with_capacity(5);
    rows.push(ModalRow::Heading(tr!(EDIT_TITLE)));
    if suggestion.changes_system {
        // The mark is a warning info bar, above the command it warns about.
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Warning,
            text: tr!(CHANGES_SYSTEM_NOTE_KEY),
        });
    }
    rows.push(ModalRow::Input {
        key: COMMAND_KEY.to_string(),
        label: tr!("ai-panel.command").to_string(),
        field: Field::with_text(&suggestion.command).multiline(3),
    });
    if !suggestion.reason.trim().is_empty() {
        rows.push(ModalRow::Help(why_text(&suggestion.reason)));
    }
    rows.push(ModalRow::Buttons {
        buttons: buttons().into_iter().filter(|b| b.key != EDIT).collect(),
        selected: reject_index_after_edit(),
    });
    Modal::new(tr!(EDIT_TITLE), rows).with_help_kind("ai-panel-edit-modal")
}

/// The sentence under the command: *Why: …*, ending with its own full stop
/// even when the model's reason already carried one.
fn why_text(reason: &str) -> String {
    let trimmed = reason.trim().trim_end_matches('.');
    tr!("ai-panel.why", "reason" => trimmed)
}

/// The four buttons of the design's panel, in the order it names them.
fn buttons() -> Vec<ModalButton> {
    vec![
        // **Run here** is the action the panel exists for: the accent fill
        // says which button does the work.
        ModalButton::new(RUN_HERE, tr!("ai-panel.run-here")).primary(),
        ModalButton::new(COPY, tr!("button-copy")),
        ModalButton::new(EDIT, tr!("button-edit")),
        ModalButton::new(REJECT, tr!("ai-panel.reject")),
    ]
}

/// Which button the panel opens on: *Reject*, the last of the four.
fn reject_index() -> usize {
    3
}

/// Which button the edit panel opens on: *Reject*, the last of the three.
fn reject_index_after_edit() -> usize {
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_is_the_reject_button() {
        let panel = modal(&Suggestion::new("ls -la", "lists the files", false));
        let Some(ModalRow::Buttons { buttons, selected }) = panel.rows.last() else {
            panic!("the panel ends with its buttons");
        };
        assert_eq!(buttons[*selected].key, REJECT);
    }

    #[test]
    fn there_are_exactly_four_buttons() {
        let keys: Vec<String> = buttons().into_iter().map(|b| b.key).collect();
        assert_eq!(keys, vec![RUN_HERE, COPY, EDIT, REJECT]);
    }
}
