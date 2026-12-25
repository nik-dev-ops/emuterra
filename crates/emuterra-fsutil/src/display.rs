//! Path display rule: `~/…` for a path under the home directory, the full path
//! otherwise.
//!
//! **Why here and not in a caller.** The rule used to live in `emuterra-session`
//! (`display_path`), while `FsError` in this crate printed `Path::display()` — the
//! full path. The same fault therefore rendered differently depending on which
//! module wrote it: the `settings.toml` message said `~/…` while the message for
//! the very same `write_atomic` failure out of `emuterra-secrets` said `/home/…`.
//! This crate is shared by every file writer, so this is where the rule belongs.
//!
//! **Why `home` arrives from the caller and not from this crate.**
//! `emuterra-fsutil` must stay **dependency-free** (`tests/no_dependencies.rs`
//! proves that by execution), while `dirs::home_dir()` — the only source with
//! both the `HOME` and `/etc/passwd` fallback on Unix, and
//! `USERPROFILE`/`SHGetFolderPath` on Windows — lives in `dirs`. So the caller,
//! which already has that dependency, **hands over** home; this crate does not
//! look it up. Reading `std::env::var("HOME")` by hand would be a
//! "dependency-free solution" that **diverges** from `dirs::home_dir()` — that
//! is, it would reinstate duplicated knowledge in exactly the other place from
//! the one this file exists to remove.

use std::path::Path;

/// The path as it is shown to the user.
///
/// `home` is `None` (or empty) when the caller does not know it — the path then
/// stays full, which is the **old** form and cannot be worse than it.
///
/// Why `~` for subdirectories and not only for `~/.config/emuterra`: the user
/// sees `~/…/settings.toml` and immediately knows which file is meant (two paths
/// differing only in the middle are the same message to a reader), and `~` is
/// exactly what they would have typed on a command line to open the file.
///
/// A path **outside** the home directory stays full, because `~` means nothing
/// there: the user either typed `--config`, or `TMPDIR`/`XDG_*` led to someone
/// else's path, and shortening would make the message useless.
pub fn display_path(path: &Path, home: Option<&Path>) -> String {
    // An empty home is treated as no home at all: `dirs::home_dir()` returns an
    // empty path in some environments, and `strip_prefix("")` would match
    // **every** path — the message would silently become `~/…` for
    // `/var/lib/emuterra`, which does not identify a file.
    if let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) {
        if let Ok(rest) = path.strip_prefix(home) {
            let mut out = String::from("~/");
            if !rest.as_os_str().is_empty() {
                // `\` → `/` so the message is identical on both platforms.
                out.push_str(&rest.to_string_lossy().replace('\\', "/"));
            }
            return out;
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A home directory appropriate to the platform. Paths are built with `join`
    /// (not by concatenating strings), so one test covers both Unix and Windows —
    /// and the `\` → `/` replacement in the rule exists precisely because the
    /// message is read on both platforms.
    fn home() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\Users\tester")
        } else {
            PathBuf::from("/home/tester")
        }
    }

    /// A path **outside** the home directory, on the same platform.
    fn out_of_range() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\ProgramData\emuterra\settings.toml")
        } else {
            PathBuf::from("/var/lib/emuterra/settings.toml")
        }
    }

    /// A path under the home directory: `~/Documents/settings.toml`.
    #[test]
    fn path_under_home_is_shown_with_a_tilde() {
        let h = home();
        let p = h.join("Documents").join("settings.toml");

        assert_eq!(
            display_path(&p, Some(&h)),
            "~/Documents/settings.toml",
            "the user sees `~/…`, not `/home/…`: what they would have typed on a \
             command line themselves"
        );
    }

    /// The home directory itself is `~/` — neither an empty string nor `//`.
    #[test]
    fn home_itself_is_shown_as_a_tilde_slash() {
        let h = home();
        assert_eq!(display_path(&h, Some(&h)), "~/");
    }

    /// A path outside the home directory stays full: `~` means nothing there, so
    /// shortening would make the message useless.
    #[test]
    fn path_outside_home_is_shown_in_full() {
        let h = home();
        let p = out_of_range();

        assert_eq!(
            display_path(&p, Some(&h)),
            p.display().to_string(),
            "`~` outside the home directory means nothing, so the message keeps \
             the full path"
        );
    }

    /// A null home must not shorten **every** path to `~/…`: without a known home
    /// the rule has no basis, and a silent `~/` in place of the full path is a
    /// message that does not identify a file.
    #[test]
    fn without_home_the_path_stays_full() {
        let h = home();
        let p = h.join("Documents").join("settings.toml");

        assert_eq!(
            display_path(&p, None),
            p.display().to_string(),
            "without a home directory there is nothing to shorten"
        );
        assert_eq!(
            display_path(&p, Some(Path::new(""))),
            p.display().to_string(),
            "an empty home (`dirs::home_dir()` can return an empty path) is the \
             same as no home: otherwise `strip_prefix(\"\")` would match any path"
        );
    }
}
