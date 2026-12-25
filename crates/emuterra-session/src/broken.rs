//! A config file that cannot be read is **kept**, never lost.
//!
//! The helpers shared by `settings.toml` and `bookmarks.toml`: a timestamped copy named
//! `<file>.broken-<YYYYMMDD-HHMMSS>` beside the file, and a one-line summary of a TOML
//! parse error that keeps the line and column.

use crate::ConfigError;
use std::path::{Path, PathBuf};

/// The moment, as `YYYYMMDD-HHMMSS` in UTC — the shape every set-aside name uses.
pub fn stamp() -> String {
    crate::layout::stamp_now()
}

/// The name a broken copy of `path` gets: `<file>.broken-<stamp>`, with a counter when the
/// name is taken, so two copies in the same second do not collide.
pub fn broken_name(path: &Path) -> PathBuf {
    let stamp = stamp();
    let mut candidate = with_suffix(path, &format!(".broken-{stamp}"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = with_suffix(path, &format!(".broken-{stamp}-{counter}"));
        counter += 1;
    }
    candidate
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Copies `path` to a fresh `<file>.broken-<stamp>` beside it and returns the new name. The
/// original is left where it is: the caller decides what happens to it next.
pub fn keep_copy(path: &Path) -> Result<PathBuf, ConfigError> {
    let to = broken_name(path);
    emuterra_fsutil::copy_atomic_detailed(path, &to).map_err(ConfigError::from)?;
    Ok(to)
}

/// The parse error in one line: where (`line L, column C`) and what, without the source
/// excerpt the TOML parser prints between them.
pub fn summarise(error: &str) -> String {
    let mut lines = error.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or_default().to_string();
    let first = first
        .strip_prefix("TOML parse error at ")
        .map(str::to_string)
        .unwrap_or(first);
    let what = error.lines().map(str::trim).rfind(|l| {
        !l.is_empty()
            && !l.starts_with("TOML parse error")
            && !l.starts_with('|')
            && !l.chars().next().is_some_and(|c| c.is_ascii_digit())
            && !l.starts_with('^')
    });
    match what {
        Some(what) if what != first => format!("{first}: {what}"),
        _ => first,
    }
}
