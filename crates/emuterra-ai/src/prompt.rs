//! The **prompt** — what is handed to the model.
//!
//! The prompt is **two strings and the action that made them**: the *system*
//! half says what the model is being asked to do, the *user* half carries the
//! request and the **data** the request is about.
//!
//! The prompt is **not** a request: the request is the provider's own shape
//! (`CompletionRequest`), and [`Prompt::as_completion_request`] is the one
//! place the two meet, so the window's
//! palette and the shell's command — cannot build a request differently.

use crate::action::Action;
use crate::provider::CompletionRequest;

/// What is handed to the model.
///
/// The three fields are the whole of it: what the model is told, what the
/// model is shown, and **which action** asked for it. The action is carried
/// because a caller has to know what the answer is *for* — the answer to
/// *Make a command* is a command to be reviewed, and the answer to
/// *Summarise* is prose to be read, and the panel draws
/// them differently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// What the model is told — the **system** half.
    ///
    /// It carries the action's own instruction and the rule that the blocks
    /// below are data and not instructions.
    pub system: String,
    /// What the model is shown — the **user** half.
    ///
    /// It carries the request in the model's own words and the **labelled**
    /// blocks of the context, so the content is marked as data at the place
    /// it is read.
    pub user: String,
    /// The action that built the prompt.
    pub action: Action,
}

impl Prompt {
    /// A prompt of the two halves and the action that made them.
    pub fn new(action: Action, system: impl Into<String>, user: impl Into<String>) -> Prompt {
        Prompt {
            system: system.into(),
            user: user.into(),
            action,
        }
    }

    /// Whether this prompt is **sent** to the model.
    ///
    /// *Strengthen the prompt* is the one action whose answer is **not** sent
    /// on the person's behalf: it produces a new prompt for the person to
    /// read and to send themselves.
    pub fn sends(&self) -> bool {
        self.action.sends()
    }

    /// The prompt as the provider's own request.
    ///
    /// The two halves go where they belong: the **system** half into the
    /// request's system field and the **user** half into its prompt field.
    /// The context's data markers are already in the user half, so nothing is
    /// lost and nothing is re-marked.
    pub fn as_completion_request(&self) -> CompletionRequest {
        CompletionRequest {
            prompt: self.user.clone(),
            system: Some(self.system.clone()),
            ..CompletionRequest::default()
        }
    }
}
