//! The **row** of a parallel run — what one host's task ended as.
//!
//! ## What a row says
//!
//! A row is **one host**: its alias, the state it ended as, how long it took,
//! what it printed on stdout, what it printed on stderr, and the tokens the
//! substitution could not fill in.
//!
//! ## The states
//!
//! | State | What it means |
//! |---|---|
//! | [`TaskState::Ok`] | the command exited with `0` |
//! | [`TaskState::Failed`] | the command exited with another code |
//! | [`TaskState::Error`] | the task never ran — the host was not reached |
//! | [`TaskState::Timeout`] | the task was **cancelled** at the deadline |
//! | [`TaskState::Cancelled`] | the task was cancelled by the run itself |
//!
//! The three that are not `Ok` are **three different facts**, and a front end
//! must be able to tell them apart without reading English: a command that
//! failed is not a host that could not be reached, and neither is a task that
//! was stopped at the deadline.
//!
//! ## The error is a **kind** and a **sentence**
//!
//! [`RunError`] carries a [`RunErrorKind`] beside its message, so a caller can
//! act on the *kind* (an unknown host key is not a refused password) and a
//! person can read the *message*.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file. A row is data.

use std::fmt;
use std::time::Duration;

use crate::targets::Target;
use crate::tokens::MissingToken;

/// How a task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskState {
    /// The command exited with `0`.
    Ok,
    /// The command exited with this code.
    Failed(u32),
    /// The task never ran — the host was not reached.
    Error(RunError),
    /// The task was **cancelled** at the deadline.
    ///
    /// The channel was closed; the remote command was **not** killed, so
    /// the command may still be running on the host.
    Timeout,
    /// The task was cancelled by the run itself — the person interrupted it,
    /// or another host failed and `parallel.kill_on_failure` said so.
    Cancelled,
}

impl TaskState {
    /// The state as a **word**, for a table and for a test.
    pub fn label(&self) -> &'static str {
        match self {
            TaskState::Ok => "ok",
            TaskState::Failed(_) => "failed",
            TaskState::Error(_) => "error",
            TaskState::Timeout => "timeout",
            TaskState::Cancelled => "cancelled",
        }
    }

    /// Whether the state is one the run counts as a success.
    pub fn is_ok(&self) -> bool {
        matches!(self, TaskState::Ok)
    }
}

impl fmt::Display for TaskState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskState::Ok => write!(f, "ok"),
            TaskState::Failed(code) => write!(f, "failed (exit {code})"),
            TaskState::Error(error) => write!(f, "error: {error}"),
            TaskState::Timeout => write!(f, "timeout"),
            TaskState::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// What kind of failure stopped a task from running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunErrorKind {
    /// The host could not be reached.
    Connection,
    /// The credentials were refused.
    Authentication,
    /// The host key is not trusted.
    HostKey,
    /// There was no credential to offer.
    MissingCredential,
    /// Anything else.
    Other,
}

impl RunErrorKind {
    /// The kind as a **word**.
    pub fn label(self) -> &'static str {
        match self {
            RunErrorKind::Connection => "connection",
            RunErrorKind::Authentication => "authentication",
            RunErrorKind::HostKey => "host key",
            RunErrorKind::MissingCredential => "missing credential",
            RunErrorKind::Other => "error",
        }
    }
}

/// Why a task could not run.
///
/// The **kind** and the **sentence** are both carried: a caller acts on the
/// kind and a person reads the sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunError {
    /// What kind of failure this was.
    pub kind: RunErrorKind,
    /// The sentence the person reads.
    pub message: String,
}

impl RunError {
    /// An error of a kind with a sentence.
    pub fn new(kind: RunErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.label(), self.message)
    }
}

impl std::error::Error for RunError {}

/// The row of one host's task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskResult {
    /// The host the task ran on.
    pub target: Target,
    /// How the task ended.
    pub state: TaskState,
    /// How long the task took.
    ///
    /// A task that never started (cancelled in the queue) took no time at
    /// all, and says so with a zero.
    pub duration: Duration,
    /// What the command printed on stdout — empty when the stdout was not
    /// collected (`parallel.collect_stdout = false`).
    pub stdout: String,
    /// What the command printed on stderr.
    pub stderr: String,
    /// The tokens the substitution could not fill in.
    ///
    /// A host whose command still says `%u` because the host has no user is
    /// a row that says **which** token it could not fill — the command that
    /// ran and the reason it is not the command the person wrote.
    pub missing_tokens: Vec<MissingToken>,
}

impl TaskResult {
    /// The alias of the host — the name the person knows it by.
    pub fn alias(&self) -> &str {
        self.target.alias()
    }
}
