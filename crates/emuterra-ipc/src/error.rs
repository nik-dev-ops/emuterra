//! The errors of the IPC transport.
//!
//! # Why the transport has its own error type
//!
//! The protocol's [`FrameError`](crate::protocol::FrameError) says what is
//! wrong with a **frame**; this says what is wrong with the **journey** — the
//! socket that cannot be reached, the peer that is not us, the window that does
//! not answer in time.
//!
//! The two are kept apart because the callers act on them differently. A
//! `FrameError::TooLarge` closes the connection and nothing else: the peer is
//! speaking a protocol this build refuses. An [`IpcError::Timeout`] is a
//! **sentence a person can read** — "the window at `/run/user/1000/emuterra.sock`
//! did not answer within 2000 ms" — because a command that hangs with no
//! message is the failure a person cannot act on.
//!
//! Every variant carries the **kind** of the fault, so a caller never has to read
//! the English of a message to decide what to do.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crate::protocol::FrameError;

/// What went wrong in the transport.
#[derive(Debug)]
pub enum IpcError {
    /// The system refused something.
    Io(io::Error),
    /// The frame was not one this protocol speaks.
    Frame(FrameError),
    /// The peer did not answer in time.
    ///
    /// The message is a **sentence**: the endpoint, the budget and the fact
    /// that nobody answered. A timeout with no sentence is a hang with extra
    /// steps.
    Timeout {
        /// Where the peer should have been.
        endpoint: String,
        /// How long was waited.
        waited: Duration,
    },
    /// The peer's identity is not ours.
    ///
    /// The peer is **not** answered: a connection from another user is closed
    /// without a word, because an answer would tell that user that something
    /// is listening.
    PeerRefused {
        /// The peer's identity — a numeric uid on Unix, a SID on Windows.
        peer: String,
    },
    /// Somebody else is already listening there.
    AlreadyRunning {
        /// Where the other one is.
        endpoint: String,
    },
    /// The answer does not answer the question.
    ///
    /// The id of the answer is not the id of the request: the stream is not
    /// carrying this conversation.
    Mismatch {
        /// The id that was asked.
        expected: u64,
        /// The id that came back.
        got: u64,
    },
    /// The single-instance lock is held by somebody else.
    LockHeld {
        /// Where the lock is.
        path: PathBuf,
    },
    /// Something the transport could not describe any better.
    Other(String),
}

impl IpcError {
    /// Whether this is a **timeout** — the fault a caller retries.
    pub fn is_timeout(&self) -> bool {
        matches!(self, IpcError::Timeout { .. })
    }

    /// The sentence a person reads.
    ///
    /// Every variant has one, and none of them is empty: an error with no
    /// message is a fault the person has to guess at.
    pub fn message(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IpcError::Io(e) => write!(f, "the IPC transport failed: {e}"),
            IpcError::Frame(e) => write!(f, "the IPC frame was refused: {e}"),
            IpcError::Timeout { endpoint, waited } => write!(
                f,
                "the window at {endpoint} did not answer within {} ms",
                waited.as_millis()
            ),
            IpcError::PeerRefused { peer } => {
                write!(
                    f,
                    "the peer {peer} is not this user, so it was not answered"
                )
            }
            IpcError::AlreadyRunning { endpoint } => {
                write!(f, "another instance is already listening on {endpoint}")
            }
            IpcError::Mismatch { expected, got } => write!(
                f,
                "the answer carries the id {got} and the request carried {expected}"
            ),
            IpcError::LockHeld { path } => {
                write!(f, "another instance holds the lock at {}", path.display())
            }
            IpcError::Other(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for IpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            IpcError::Io(e) => Some(e),
            IpcError::Frame(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for IpcError {
    fn from(e: io::Error) -> Self {
        IpcError::Io(e)
    }
}

impl From<FrameError> for IpcError {
    fn from(e: FrameError) -> Self {
        IpcError::Frame(e)
    }
}
