//! The user's home directory — the **one** place in this crate that reads it.
//!
//! `HOME` **does not exist on Windows**: there it is `USERPROFILE`, and with
//! network profiles (`\\server\profiles\name`) even that one is not set —
//! `HOMEDRIVE` and `HOMEPATH` exist. The old code read `env::var_os("HOME")` with
//! a fallback to `"/"` in both places in this crate, and that **silently** gave
//! wrong paths:
//!
//! | Place | Consequence on Windows |
//! |---|---|
//! | `resolve::ResolveOpts::default` | `Include ~/.ssh/config.d/*` → `\.ssh\config.d\*` |
//! | `include::TokenCtx::from_env` | the `%d` token and `~` give `/` |
//!
//! Proof — a real Windows binary, `emt hosts` against a fixture with
//! `Include ~/.ssh/config.d/*`, with exit **0**:
//!
//! ```text
//! 1 host from 1 file(s) — C:\temp\w1-home\.ssh\config
//!   w1-main   10.0.0.1   22   w1   —
//! ```
//!
//! `w1-from-config-d`, the only host from `config.d/`, **is not there** and
//! `hosts` says nothing. `validate` is the only one that reports it, and with a
//! path that does not exist on any platform — `include target not found:
//! //.ssh/config.d/*` — that is `"/"` + `"/.ssh/config.d/*"` instead of
//! `C:\temp\w1-home\.ssh\config.d\*`. On Unix the same fault cannot be seen —
//! `HOME` is always present — so it went through all of M0 and two reviews.
//!
//! Deliberately **without `dirs`**: this crate has no dependency at all and that
//! is an executed test (`crates/emuterra-fsutil/tests/no_dependencies.rs` reads
//! the manifest), so the sources are read through a `#[cfg]` branch instead of a
//! library that would read them differently on each platform.

use std::ffi::OsStr;
use std::path::PathBuf;

use crate::defaults::NO_HOME_DIR_NAME;

/// The user's home directory, or `None` if it **does not exist**.
///
/// `None` is a serious answer, not an excuse: an empty `USERPROFILE` on a network
/// profile means the value does not exist, not that the directory is empty. A
/// fallback to `PathBuf::new()` or `PathBuf::from(".")` there would silently join
/// into a **relative** path (`.ssh/config`), which is exactly what the Windows
/// binary would otherwise do.
///
/// It reads the environment, so it is not a pure function; the pure part (the
/// order of the sources and the rule "empty is not an answer") is separated and
/// is tested on **every** platform, not only the one where it matters.
#[cfg(windows)]
pub fn home_dir() -> Option<PathBuf> {
    let userprofile = std::env::var_os("USERPROFILE");
    let homedrive = std::env::var_os("HOMEDRIVE");
    let homepath = std::env::var_os("HOMEPATH");
    // `HOME` is **not** read on Windows: Git Bash / MSYS set it to
    // `/home/name`, which does not exist on Windows. That is not an additional
    // source but a value that would take us to the wrong place.
    windows_choice(
        userprofile.as_deref(),
        homedrive.as_deref(),
        homepath.as_deref(),
    )
}

#[cfg(not(windows))]
pub fn home_dir() -> Option<PathBuf> {
    unix_choice(std::env::var_os("HOME").as_deref())
}

/// The Windows choices, by priority: `USERPROFILE`, then `HOMEDRIVE` +
/// `HOMEPATH`.
///
/// It is compiled on Unix **on purpose**: this is exactly the place where a
/// wrong path is silently returned on Windows, and the Linux tests would
/// otherwise not even compile it, so a mistake in the order or in the rule
/// "empty is an answer" would stay unnoticed until it appears on a real
/// machine.
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_choice(
    userprofile: Option<&OsStr>,
    homedrive: Option<&OsStr>,
    homepath: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(v) = non_empty(userprofile) {
        return Some(PathBuf::from(v));
    }
    // A network profile has no `USERPROFILE`, but it has **both halves** of
    // the path. Only one of them is not a path: `HOMEPATH` without `HOMEDRIVE`
    // is relative and would silently read from the working directory.
    match (non_empty(homedrive), non_empty(homepath)) {
        (Some(d), Some(p)) => Some(PathBuf::from(d).join(p)),
        _ => None,
    }
}

/// The Unix choice: only `HOME`. A symlinked `HOME` is not a fault - `ssh` does
/// not resolve it either, and neither do we.
///
/// It does not exist on Windows, but it is compiled so that the Unix rule has
/// the **same** name as the Windows rule: two platforms, two functions, one
/// order of reading.
#[cfg_attr(windows, allow(dead_code))]
fn unix_choice(home: Option<&OsStr>) -> Option<PathBuf> {
    non_empty(home).map(PathBuf::from)
}

fn non_empty(v: Option<&OsStr>) -> Option<&OsStr> {
    v.filter(|s| !s.is_empty())
}

/// The directory used **when the home is not known**.
///
/// ## Why this exists at all (a documented exception)
///
/// The project rule is "do not guess silently" — in the CLI that is why
/// `resolve_ssh_config` returns a `Result` and the user gets a message. Here
/// there is **no** channel: `Default` and `from_env` are infallible constructors
/// in the middle of a resolution, and nobody asks them for anything. That is why
/// the deviation is written down here, at the place where it was created.
///
/// What the fallback **must not** be:
///
/// - `"/"` — on Windows there is no drive prefix, so `/.ssh` becomes `\.ssh`,
///   a relative path. That is, absolute on Unix and silently relative on
///   Windows.
/// - `"."` — relative on every platform.
/// - `""` — `PathBuf::new().join(".ssh")` is `.ssh`, relative.
///
/// Instead: an absolute path that **cannot exist**. The name
/// [`NO_HOME_DIR_NAME`] is never created, so an `Include` that resolves to it
/// gives a `MissingInclude` — a **loud** diagnostic that by its own name says
/// that the home is not known. That is the closest thing to a message this
/// crate can send without a `Result`: it does not silently read a wrong file.
///
/// Why `current_dir()`: `env::temp_dir()` on Unix reads `TMPDIR`, which some
/// tools set **relatively**; `current_dir()` is absolute by contract, and the
/// name we append does not exist anyway, so the choice of the base is safe.
pub(crate) fn fallback_home() -> PathBuf {
    let base = std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir());
    base.join(NO_HOME_DIR_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn s(v: &str) -> Option<&OsStr> {
        Some(OsStr::new(v))
    }

    /// The order is part of the contract: `USERPROFILE` wins when **both**
    /// sources are set, because it is complete while `HOMEDRIVE`/`HOMEPATH` are
    /// only a remedy for a network profile.
    #[test]
    fn userprofile_wins_over_the_network_pair() {
        assert_eq!(
            windows_choice(s(r"C:\Users\user"), s("C:"), s(r"\Users\user")),
            Some(PathBuf::from(r"C:\Users\user"))
        );
    }

    /// An empty `USERPROFILE` on a network profile means "there is no answer",
    /// not "the home is empty". If it were accepted, we would get a relative
    /// path — exactly what the Windows binary did.
    #[test]
    fn an_empty_userprofile_falls_to_the_network_pair_and_not_to_an_empty_directory() {
        let obtained = windows_choice(s(""), s(r"\\server\share"), s(r"\profiles\user"));
        let path = obtained
            .expect("`HOMEDRIVE` + `HOMEPATH` are a complete source when `USERPROFILE` is empty")
            .to_string_lossy()
            .into_owned();
        // `PathBuf::from("…")` is not filled in as an expectation: `join`
        // inserts the **host** separator, so the full path on Linux would be
        // `\\server\share/\profiles\user` and the test would fail on a
        // correct value. Here **both halves, in that order** are claimed — that
        // is the property that interests us, not the separator.
        assert!(
            path.starts_with(r"\\server\share"),
            "a network profile must begin with `HOMEDRIVE`: {path}"
        );
        assert!(
            path.ends_with(r"\profiles\user"),
            "a network profile must end with `HOMEPATH`: {path}"
        );
    }

    /// Only one of the two halves of a network path is **not** a path:
    /// `HOMEPATH` without `HOMEDRIVE` is relative and would read from the
    /// working directory.
    #[test]
    fn one_half_of_a_network_path_is_not_an_answer() {
        assert_eq!(windows_choice(None, None, s(r"\profiles\user")), None);
        assert_eq!(windows_choice(None, s(r"\\server\share"), None), None);
        assert_eq!(windows_choice(None, s(""), s(r"\profiles\user")), None);
    }

    /// If there is nothing — `None`, and not the root. `None` is what `Default`
    /// and `from_env` turn into a visible fault through [`fallback_home`].
    #[test]
    fn with_no_source_at_all_there_is_no_answer() {
        assert_eq!(windows_choice(None, None, None), None);
        assert_eq!(unix_choice(None), None);
    }

    #[test]
    fn an_empty_home_is_not_an_answer_on_unix() {
        assert_eq!(
            unix_choice(s("")),
            None,
            "an empty `HOME` is an exception in the environment and not a directory"
        );
        assert_eq!(
            unix_choice(s("/home/user")),
            Some(PathBuf::from("/home/user"))
        );
    }

    #[test]
    fn the_fallback_is_absolute_and_neither_root_nor_dot_nor_empty() {
        let f = fallback_home();
        assert!(
            f.is_absolute(),
            "the fallback must be absolute so that it does not become relative: {f:?}"
        );
        assert_ne!(f.as_os_str(), OsStr::new("/"));
        assert_ne!(f.as_os_str(), OsStr::new("."));
        assert_ne!(f.as_os_str(), OsStr::new(""));
        assert_eq!(f.file_name(), Some(OsStr::new(NO_HOME_DIR_NAME)));
    }

    /// The fallback has to be **visible** in the message, not look like a valid
    /// directory.
    #[test]
    fn the_fallback_names_itself_in_the_diagnostic() {
        let f = fallback_home();
        assert!(f.to_string_lossy().contains(NO_HOME_DIR_NAME));
        assert!(
            !f.exists(),
            "this directory is never created: if it existed, an `Include` in it \
             would silently read a wrong file: {f:?}"
        );
    }
}
