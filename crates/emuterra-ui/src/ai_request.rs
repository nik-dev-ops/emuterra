//! The window's **model-call seam**.
//!
//! ## What it is
//!
//! The palette chooses an action; this module is the **request** the window
//! gathers for it, and [`Provider`] is the caller's way to answer it. The
//! window itself makes **no network call**: the client, the profile, the key
//! and the provider belong to `emuterra-ai`, and the binary hands a
//! [`Provider`] in — the same division [`crate::prompt`] makes for a
//! question and [`crate::connect`] makes for a host.
//!
//! ## Why the request is text and not the grid
//!
//! Because «what leaves the machine» must be a value a caller can inspect and
//! redact, and a grid is not. The request carries the **last
//! `ai.context_lines_default` lines**, the selection (when the context menu
//! opened the palette over one) and the last command's text — the same three
//! inputs `emuterra_ai::Context::build` takes. A provider that built its own
//! context from the grid would be a second answer to what is sent.
//!
//! ## Why the answer is the panel's `Suggestion`
//!
//! Because the panel is the window's and the crate still does not depend on
//! `emuterra-ai`: the provider maps the model's answer (and the mark the AI
//! crate computes) into [`Suggestion`]. A window that read the AI crate's
//! answer type would put the whole TLS closure into the library's edge for a
//! panel that draws four buttons.

use std::sync::Arc;

use crate::ai_palette::Action;
use crate::ai_panel::Suggestion;

/// The **facts** the window hands a provider, gathered from the pane and the
/// palette.
///
/// The three text fields are the three inputs of
/// `emuterra_ai::Context::build` — nothing is analysed here and nothing is
/// sent by this type. `lines` is **newest last**, so the provider can hand it
/// straight to the builder, which reads the **last** N of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The action the person chose in the palette.
    pub action: Action,
    /// The selection the context menu opened the palette over, when it did.
    ///
    /// `None` when the palette was opened by the chord — the same `None` the
    /// window holds in `ai_palette_context`.
    pub selection: Option<String>,
    /// The text of the last command the shell marks record, when there is
    /// one. It is the **screen's** text, not a history entry: the person
    /// edited the command while typing it.
    pub last_command: Option<String>,
    /// The last `ai.context_lines_default` rows of the pane, newest last.
    pub lines: Vec<String>,
}

/// The reason a provider answers with when **no AI profile is set up**: the window
/// answers it with the "no AI profile" panel instead of a status-strip sentence.
pub const NO_PROFILE: &str = "\u{0}no-ai-profile";

/// The caller's answer to a [`Request`] — a [`Suggestion`] or a sentence.
///
/// The closure is `Send + Sync` because the window runs it on a **worker**
/// thread ([`crate::ai_panel::ask_on_a_worker`]) and the window's thread must
/// draw while it waits. It is a closure and not a trait so that the binary
/// can hand over the AI crate's own call without the library naming it.
pub type Provider = Arc<dyn Fn(Request) -> Result<Suggestion, String> + Send + Sync>;
