//! An error that carries **what was being done** and **over which path**.
//!
//! **Why this exists (M16).** While this crate returned a bare `io::Error`, the
//! message was "Is a directory (os error 21)": nobody knows which file is in
//! question, nor what the program was doing when it fell over. That is why all
//! three writers (`settings.rs`, `bookmarks.rs`, `keyring_index.rs`) and
//! `vault.rs` added their own wording around the same error — four shapes of the
//! same thing, and not one of those messages was part of any test.
//!
//! "Is a directory (os error 21)" is not an action; "cannot publish file
//! `/…/settings.toml`: Is a directory" is — the user sees the file that is in the
//! way and knows the program did not silently skip the write.
//!
//! **`op` is a verb, not a code.** A sequence of `io::ErrorKind` cannot be
//! translated into a message (the same `IsADirectory` means both "the file
//! exists" and "the destination is a directory"), so the operation is carried as
//! an `&'static str` that is written into `Display`. The set of `op` values is
//! part of this crate's contract: the messages are in **English** because the
//! user reads them.
//!
//! **The escape hatch.** `FsError` converts into `io::Error` through `From`, with
//! the **kind preserved**. That made it possible for the consumers (`secrets`,
//! `session`, and through them `cli`) to go unmodified when
//! this type was introduced and still see the path in the message: `io::Error`
//! preserves both the `Display` of the inner error. All of them have since moved
//! to `write_atomic_detailed` / `copy_atomic_detailed` (see the module doc in
//! `lib.rs`), so this conversion is no longer a **step towards** a migration: it
//! remains because `create_owner_only` is still a public `io::Result` (it
//! returns an open file, not an error with a path), and because a `Display` of
//! the error must survive the conversion.

use std::fmt;
use std::io;
use std::path::PathBuf;

/// The `op` of the "lock is held" error. A public constant, not a convention: a
/// caller that maps `FsError` into its own error type
/// (`ConfigError::LockHeld` in `emuterra-session`) must recognise this case
/// rather than distinguishing two separate strings.
pub const OP_LOCK_HELD: &str = "lock is held by another writer";

/// The "lock is held" detail returned from `io::Error::get_ref`.
///
/// Carries the wait time as a **struct**, not as part of the message, so that a
/// caller can take it over without parsing text (`ConfigError::LockHeld` shows
/// it to the user). The message a human reads is still in English.
#[derive(Debug)]
struct LockHeldDetail {
    waited_ms: u64,
}

impl fmt::Display for LockHeldDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "still held after waiting {} ms", self.waited_ms)
    }
}

impl std::error::Error for LockHeldDetail {}

/// An error of this crate: operation + path + the system error that caused it.
///
/// Three fields, no more: `op` (what was being done), `path` (over what),
/// `source` (what the system answered). Everything else — `kind`
/// (`io::ErrorKind`) — is extracted from `source`, so it cannot happen that
/// `kind` says one thing and `source` another.
#[derive(Debug)]
pub struct FsError {
    /// What was being done, in English and in the infinitive
    /// (`"cannot publish file"`), because it is part of the message.
    pub op: &'static str,
    /// The path in question: the **target**, not the temporary one, when the
    /// operation had both (`publish` reports `target`, `acquire_with` reports
    /// the target file and not `….lock`).
    ///
    /// Always the **full** path: a programmatic consumer gets the real path, and
    /// `~/…` is only the display form for a human. `Display` does the shortening
    /// via `with_home`.
    ///
    /// `source` must not contain a path: `source` is turned into text where the
    /// error arose, and `with_home` comes **later**, so a path in it would
    /// permanently be outside the `~` rule (`lock.rs`, the
    /// `create_new`/`remove_file` error).
    pub path: PathBuf,
    /// The system error that caused this one.
    pub source: io::Error,
    /// The caller's home directory, when the caller supplies it (`with_home`).
    ///
    /// A field rather than `dirs::home_dir()` inside `Display`: this crate must
    /// stay dependency-free (`tests/no_dependencies.rs`), and `dirs::home_dir()`
    /// is the only source that on Unix has both the `HOME` and the
    /// `/etc/passwd` fallback. A caller that already has that dependency
    /// (`emuterra-session`, `emuterra-secrets`) supplies it once, and from then
    /// on `FsError` writes the path in **every** `io::Error` the error converts
    /// into (`From<FsError> for io::Error` carries the whole type).
    home: Option<PathBuf>,
}

impl FsError {
    /// A new error: operation, path and system cause.
    pub fn new(op: &'static str, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self {
            op,
            path: path.into(),
            source,
            home: None,
        }
    }

    /// "Lock is held" — the only case that is **not** a system error but an
    /// expiry of the wait budget.
    ///
    /// Returned as an `FsError` because `FileLock::acquire_with` is already typed
    /// as `Result<_, FsError>`; `emuterra-session` maps it into
    /// `ConfigError::LockHeld` via `is_lock_held`/`waited_ms`.
    pub fn lock_held(path: impl Into<PathBuf>, waited_ms: u64) -> Self {
        Self {
            op: OP_LOCK_HELD,
            path: path.into(),
            source: io::Error::new(io::ErrorKind::WouldBlock, LockHeldDetail { waited_ms }),
            home: None,
        }
    }

    /// Whether this is exactly "lock is held" — the only case that is **not** a
    /// disk fault, and so the only one a caller displays differently.
    pub fn is_lock_held(&self) -> bool {
        self.op == OP_LOCK_HELD
    }

    /// How long it actually waited before "lock is held". `None` for every other
    /// error.
    pub fn waited_ms(&self) -> Option<u64> {
        self.source
            .get_ref()
            .and_then(|d| d.downcast_ref::<LockHeldDetail>())
            .map(|d| d.waited_ms)
    }

    /// The system error kind (`io::ErrorKind`), from `source`.
    pub fn kind(&self) -> io::ErrorKind {
        self.source.kind()
    }

    /// Supply the caller's home directory, so the path in `Display` follows the
    /// `~` rule.
    ///
    /// The caller (`dirs::home_dir().as_deref()`) is the only one that knows
    /// home: this crate has no dependencies, and on Unix `dirs` has both the
    /// `HOME` and the `/etc/passwd` fallback — so `std::env::var("HOME")` here
    /// would be a **second** source of the same value, which is exactly what one
    /// implementation of the rule removes.
    ///
    /// `None` means the same as "did not supply it": the path stays full, which
    /// is the old form of the message. An error that arose **inside** this crate
    /// cannot supply home on its own, so this is a boundary that stays recorded:
    /// until the caller calls `with_home`, `Display` prints the full path.
    pub fn with_home(mut self, home: Option<&std::path::Path>) -> Self {
        self.home = home.map(std::path::Path::to_path_buf);
        self
    }

    /// The home directory supplied for path display, if the caller gave one.
    pub fn home(&self) -> Option<&std::path::Path> {
        self.home.as_deref()
    }
}

impl fmt::Display for FsError {
    /// "What was being done + path + what the system answered".
    ///
    /// The path goes through `display_path` — the **same** rule that
    /// `emuterra_session::display_path` uses. While this was `self.path.display()`,
    /// the same fault (`settings.toml` under `~/.config/emuterra`) had two
    /// messages: `~/…/settings.toml` from `emuterra-session` and the full path
    /// from this crate, depending on which module wrote it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}: {}",
            self.op,
            crate::display_path(&self.path, self.home.as_deref()),
            self.source
        )
    }
}

impl std::error::Error for FsError {
    /// The cause is a system error, so `source()` is never `None`: a type without
    /// a source would rob the caller of the `ErrorKind` access that is already
    /// extracted.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

impl From<FsError> for io::Error {
    /// The kind is **preserved** (`io::Error::new(self.kind(), self)`), and the
    /// message reads as the `Display` of the inner error — so a caller that is
    /// still on `io::Error` sees the complete message with the path, and their
    /// `e.kind()` checks keep working.
    fn from(e: FsError) -> Self {
        io::Error::new(e.kind(), e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn home() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\Users\tester")
        } else {
            PathBuf::from("/home/tester")
        }
    }

    fn error(p: &std::path::Path) -> FsError {
        FsError::new(
            "cannot publish file",
            p,
            io::Error::from(io::ErrorKind::PermissionDenied),
        )
    }

    /// **`Display` really goes through the `~` rule, and not past it.**
    ///
    /// The test is here to cover exactly that shape of falsely-green claim which
    /// this file began by fixing: the caller (`emuterra-session`) printed the
    /// path by the `display_path` rule, while this type's `Display` printed
    /// `Path::display()`. A test on the caller's side would have stayed green
    /// even on code that ignores the rule, because it does not touch `Display` —
    /// so what is checked is the very message a human reads.
    ///
    /// Without a home directory supplied the message stays full: that is the
    /// documented default form, not a defect.
    #[test]
    fn display_goes_through_the_rule_and_not_past_it() {
        let h = home();
        let p = h.join("Documents").join("settings.toml");

        let with_home_dir = error(&p).with_home(Some(&h)).to_string();
        assert!(
            with_home_dir.contains("~/Documents/settings.toml"),
            "`Display` must print the path by the `~` rule, not the full path: \
             {with_home_dir}"
        );
        assert!(
            !with_home_dir.contains(&h.display().to_string()),
            "the message still carries the full path next to `~` — the same path \
             is written twice: {with_home_dir}"
        );
        assert!(
            with_home_dir.contains("cannot publish file"),
            "the message must still name what was being done: {with_home_dir}"
        );

        let without_home_dir = error(&p).to_string();
        assert!(
            without_home_dir.contains(&p.display().to_string()),
            "without a supplied home directory the path stays full (the documented \
             default state), but it must contain it: {without_home_dir}"
        );
    }
}
