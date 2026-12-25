//! SCP browsing support: the shell quoting of a remote name and the
//! parser of an `ls -la` listing. Both are **pure** — no I/O, no clock.

pub mod files;
pub mod ls;
pub mod mode;
pub mod run;
pub mod transfer;

pub use files::{ConnectionRunner, ExecOutput, ExecRunner, ScpFiles};
pub use mode::{choose, SftpMode, Way};
pub use transfer::ScpBackend;

/// [`sh_quote`] with a refusal turned into the browser's fault, for the SCP modules.
///
/// `files` and `transfer` each had their own copy of this wrapper; there is one.
/// (The `"`-quoting helpers in `emuterra-session`'s shell integration are a **different**
/// rule — double quotes for an rc-file line — and stay separate on purpose.)
pub(crate) fn quote_path(path: &str) -> Result<String, crate::sftp::SftpFault> {
    sh_quote(path.as_bytes()).map_err(|reason| {
        crate::sftp::SftpFault::Other(format!("the name cannot be sent to a shell: {reason:?}"))
    })
}

/// Why a name was refused by [`sh_quote`]. The catalogue text comes with the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteRefusal {
    /// The name is not valid UTF-8; it would have to be converted lossily.
    NotUtf8,
    /// The name contains a NUL byte, which no shell command line can carry.
    Nul,
}

/// Quote one name for a POSIX shell: single quotes, every `'` becomes `'\''`.
///
/// The result always starts with `'`, so a leading `-` is harmless (callers
/// still put `--` before paths). A name that is not UTF-8 or holds a NUL is
/// refused, never converted.
pub fn sh_quote(name: &[u8]) -> Result<String, QuoteRefusal> {
    if name.contains(&0) {
        return Err(QuoteRefusal::Nul);
    }
    let text = std::str::from_utf8(name).map_err(|_| QuoteRefusal::NotUtf8)?;
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    Ok(out)
}
