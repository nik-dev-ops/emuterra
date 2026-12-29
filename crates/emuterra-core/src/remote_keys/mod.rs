//! **Remote authorized keys**: view, add and remove the public keys a server
//! account accepts, for one host or for the hosts of a folder.
//!
//! ## What is guaranteed
//!
//! * An edit touches **only the lines the person picked**. Every other byte of
//!   the file is written back as it was ([`parse`], [`edit`]).
//! * The file is **re-read and compared** with what the person saw before it is
//!   written; a difference refuses the edit ([`remote::apply_edit`]).
//! * A backup is taken, the replacement is atomic (temporary file, `0600`,
//!   `chown` when root, `rename`), the result is read back and, if it differs
//!   from what was computed, the backup is restored.
//! * Removals that could lock the person out are **refused** ([`lockout`]).
//! * Text from the server is **untrusted**: sanitised for display, never put
//!   into a command. Commands are fixed strings; every variable goes through
//!   standard input or a validated, quoted argument ([`accounts::sh_quote`]).
//!
//! ## One failure type
//!
//! [`RemoteKeysError`] names the step that failed, what kind of failure it was
//! (a value, not a sentence) and what the server's file holds now.

use std::fmt;

pub mod accounts;
pub mod audit;
pub mod edit;
pub mod group;
pub mod host;
pub mod lockout;
pub mod parse;
pub mod remote;
pub mod service;
#[cfg(test)]
pub(crate) mod test_sh;

/// The step an operation was in when it stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Opening the connection.
    Connect,
    /// Reading identity, accounts or files.
    Read,
    /// Checks before any write: freshness, refusals, lock-out.
    Check,
    /// Copying the current file to a backup.
    Backup,
    /// Writing the replacement.
    Write,
    /// Reading the result back.
    Verify,
}

impl Step {
    /// The name the CLI prints and the tests read.
    pub fn as_str(self) -> &'static str {
        match self {
            Step::Connect => "connect",
            Step::Read => "read",
            Step::Check => "check",
            Step::Backup => "backup",
            Step::Write => "write",
            Step::Verify => "verify",
        }
    }
}

/// What the server's file holds after a failed or finished edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFileState {
    /// Nothing was written.
    Unchanged,
    /// The edit was written and read back identical.
    ChangedAndVerified,
    /// The write did not verify and the backup was put back.
    RestoredFromBackup,
    /// The write did not verify and the file could not be put back: the backup
    /// is still on the server.
    ChangedNotRestored,
    /// The connection failed during the write; what the file holds is not known.
    Unknown,
}

impl ServerFileState {
    /// The name the CLI prints in `--json`.
    pub fn as_str(self) -> &'static str {
        match self {
            ServerFileState::Unchanged => "unchanged",
            ServerFileState::ChangedAndVerified => "changed-and-verified",
            ServerFileState::RestoredFromBackup => "restored-from-backup",
            ServerFileState::ChangedNotRestored => "changed-not-restored",
            ServerFileState::Unknown => "unknown",
        }
    }

    fn sentence(self) -> &'static str {
        match self {
            ServerFileState::Unchanged => "the file on the server is unchanged",
            ServerFileState::ChangedAndVerified => "the file on the server was changed and verified",
            ServerFileState::RestoredFromBackup => {
                "the file on the server was restored from the backup"
            }
            ServerFileState::ChangedNotRestored => {
                "the file on the server may be changed and could not be restored; the backup is on the server"
            }
            ServerFileState::Unknown => {
                "the state of the file on the server is not known; check it before trying again"
            }
        }
    }
}

/// A refusal that is a rule of this program and not a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Another account can only be edited as root.
    NotRoot,
    /// The account name does not pass the strict check, so it is listed but
    /// never edited.
    AccountName,
    /// The file is outside the account's home and we are not root.
    OutsideHome,
    /// `authorized_keys` or its directory is a symbolic link.
    Symlink,
    /// The file is larger than this program reads.
    TooLarge,
    /// The keys come from an `AuthorizedKeysCommand`: read-only.
    ManagedByCommand,
    /// A path or name that cannot be passed safely.
    UnsafeArgument,
    /// The planned edit did not pass its own check (a bug); nothing was written.
    PlanInvariant,
}

impl Refusal {
    fn sentence(&self) -> &'static str {
        match self {
            Refusal::NotRoot => "only root can edit the keys of another account",
            Refusal::AccountName => "this account name cannot be edited safely",
            Refusal::OutsideHome => "this file is outside the account's home and needs root",
            Refusal::Symlink => "the file or its directory is a symbolic link; it is not replaced",
            Refusal::TooLarge => "the file is larger than the limit",
            Refusal::ManagedByCommand => "the keys are managed by a command and are read-only",
            Refusal::UnsafeArgument => "a path contains characters that cannot be passed safely",
            Refusal::PlanInvariant => "the planned edit failed its own check",
        }
    }
}

/// What kind of failure it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The server could not be reached.
    Connect,
    /// A command on the server failed or answered something unexpected.
    Server,
    /// The file changed on the server since the person looked at it.
    Changed,
    /// A rule of this program refused the operation.
    Refused(Refusal),
    /// The lock-out protection refused the removal.
    LockOut(lockout::Refusal),
    /// The edit cannot be planned (key already present, key not present).
    Edit(edit::EditError),
    /// The edit was written but did not read back identical.
    VerifyFailed,
}

impl ErrorKind {
    /// A stable machine name, for `--json`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorKind::Connect => "connect",
            ErrorKind::Server => "server",
            ErrorKind::Changed => "changed",
            ErrorKind::Refused(_) => "refused",
            ErrorKind::LockOut(_) => "lock-out",
            ErrorKind::Edit(_) => "edit",
            ErrorKind::VerifyFailed => "verify-failed",
        }
    }
}

/// Why an operation stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteKeysError {
    /// The step that stopped.
    pub step: Step,
    /// The kind of failure.
    pub kind: ErrorKind,
    /// Detail text, **already sanitised** for display (it may come from the
    /// server).
    pub detail: String,
    /// What the server's file holds now.
    pub server_state: ServerFileState,
}

impl RemoteKeysError {
    /// An error with its detail sanitised for display.
    pub fn new(
        step: Step,
        kind: ErrorKind,
        detail: impl AsRef<str>,
        server_state: ServerFileState,
    ) -> Self {
        Self {
            step,
            kind,
            detail: parse::sanitise_for_display(detail.as_ref(), 400),
            server_state,
        }
    }

    pub(crate) fn refused(step: Step, refusal: Refusal) -> Self {
        Self::new(
            step,
            ErrorKind::Refused(refusal),
            "",
            ServerFileState::Unchanged,
        )
    }

    pub(crate) fn server(step: Step, detail: impl AsRef<str>) -> Self {
        Self::new(step, ErrorKind::Server, detail, ServerFileState::Unchanged)
    }
}

impl fmt::Display for RemoteKeysError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match &self.kind {
            ErrorKind::Connect => "the server could not be reached".to_string(),
            ErrorKind::Server => "the server did not do what was asked".to_string(),
            ErrorKind::Changed => {
                "the file changed on the server since you opened it; reload and try again"
                    .to_string()
            }
            ErrorKind::Refused(refusal) => refusal.sentence().to_string(),
            ErrorKind::LockOut(refusal) => refusal.to_string(),
            ErrorKind::Edit(error) => error.to_string(),
            ErrorKind::VerifyFailed => "the written file did not read back as planned".to_string(),
        };
        write!(f, "server keys, step {}: {what}", self.step.as_str())?;
        if !self.detail.is_empty() {
            write!(f, " ({})", self.detail)?;
        }
        write!(f, "; {}", self.server_state.sentence())
    }
}

impl std::error::Error for RemoteKeysError {}
