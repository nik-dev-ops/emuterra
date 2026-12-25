//! The **suggestion panel's audit seam**.
//!
//! ## What it is
//!
//! The window's **suggestion panel** has three answers of its own. The MCP
//! **gate** writes its line; the panel wrote nothing, and a decision that is
//! not in the log is a decision nobody can read.
//!
//! So the panel **reports** its decision here, and the **AI side writes the
//! line**: the seam is a callback beside the [`crate::ai_request::Provider`]
//! seam, and the binary that installs the provider installs this one too —
//! the same division the provider makes, for the same reason: this crate
//! does not depend on `emuterra-ai` and must not (the closure).
//!
//! ## What crosses the seam
//!
//! **Facts and nothing else**: the palette's action, the decision, the **byte
//! count** of the suggestion and the **identity** of the session the panel
//! was opened over. **Never** the command the model proposed, never the
//! prompt and never the key — the same privacy rule the gate's line obeys. A
//! seam that carried the text would put the text into every audit log the
//! product writes.
//!
//! ## The three words
//!
//! * `Allowed` — *Run here*: the command was typed into the session.
//! * `Refused` — *Reject*: the panel was answered and the command did not
//!   run.
//! * `Dismissed` — the panel was **closed without running the command**:
//!   `Escape`, the `✕`, a click outside, or the *Copy* button. A closed
//!   panel is a decision **not** to run, and it is visible in the log.
//!
//! ## Why *Dismissed* and not *Refused* for a closed panel
//!
//! Because they are different facts. *Refused* is the gate's word: the tool
//! was proposed and the person said **no**. A panel that was closed proposed
//! nothing to refuse — the suggestion was never run, and the panel simply
//! went away. The MCP gate's own close (the window's **confirmation** panel)
//! stays `refused`, because there the tool *was* proposed.

use std::sync::Arc;

/// What the person decided about the model's suggestion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// *Run here* — the command was typed into the session.
    Allowed,
    /// *Reject* — the panel was answered and the command was **not** run.
    Refused,
    /// The panel was **closed without running the command** — a decision not
    /// to run, and a decision the log has to show.
    Dismissed,
}

/// The **facts** of one decision — and nothing else.
///
/// There is **no field** for the command: the panel's suggestion is the
/// content, and the content does not go into the audit log (see the module's
/// header).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The palette's **action** — its slug, the name the log carries after
    /// `palette:`.
    pub action: String,
    /// The decision itself.
    pub outcome: Outcome,
    /// How many **bytes** the suggested command was.
    ///
    /// A fact about the size of the answer, and not the answer: a reader can
    /// see that a long command was proposed without reading it.
    pub bytes: usize,
    /// The identity of the **session** the panel was opened over, when there
    /// was one.
    pub session: Option<u64>,
}

/// The **auditor** — the caller's way to hear about a decision.
///
/// A closure and not a trait, for the same reason [`crate::ai_request::Provider`]
/// is one: the window's library must not name the AI crate, and the binary
/// that links both is the one that writes the line.
pub type Auditor = Arc<dyn Fn(Facts) + Send + Sync>;
