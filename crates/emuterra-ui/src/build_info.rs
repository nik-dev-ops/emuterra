//! **What this window build is** — the commit and the version its crash reports
//! carry, and the one line `emuterra-gui --version` prints.
//!
//! `crates/emuterra-ui/build.rs` compiles `EMUTERRA_GIT_SHA` in (the same shared
//! `build_support.rs` the command line program uses), so a window crash report
//! names the same commit as `emt version`. It was `option_env!("GIT_SHA")`,
//! a variable nobody sets, so every window report said `git-sha: unknown`.
//!
//! The **one line** is composed by that same shared build script
//! (`EMUTERRA_VERSION_DETAIL`), so the window and the command line program
//! cannot say different things about one build — and `ci/stamp-check.sh` can
//! read the commit out of `emuterra-gui --version` before a native capture
//! launches this binary: a picture of a window stamped with another tree's
//! commit is not a picture of this tree.

/// The version of this window — the crate's own version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit this window was built from — `unknown` when there is none.
pub const GIT_SHA: &str = env!("EMUTERRA_GIT_SHA");

/// The **one line** of the version, without the program's name: the version,
/// the commit, the build date, the `russh` version and the settings schema,
/// composed by `build_support.rs` — the same text `emt version` prints
/// after its own name.
pub const VERSION_DETAIL: &str = env!("EMUTERRA_VERSION_DETAIL");

/// The one line `emuterra-gui --version` prints: the name the person typed and
/// the facts the build compiled in.
pub fn version_line() -> String {
    format!("emuterra-gui {VERSION_DETAIL}")
}

/// The build facts a window crash report carries.
pub fn crash_build() -> emuterra_core::crash::BuildInfo {
    emuterra_core::crash::BuildInfo::new(env!("CARGO_PKG_VERSION"), GIT_SHA)
}

#[cfg(test)]
mod tests {
    //! The window's own build claims.

    use super::*;

    /// The line names **this binary** and carries the commit and the version.
    ///
    /// The `sha ` spelling is the machine contract `ci/stamp-check.sh` parses,
    /// and it is the shared build script's (`build_support.rs`, the `detail`
    /// line) — this test is what pins that the composition the capture gate
    /// reads stays the composition the build script writes.
    #[test]
    fn the_version_line_names_the_window_and_carries_the_facts() {
        let line = version_line();
        assert!(
            line.starts_with("emuterra-gui "),
            "the line names the binary the person typed: {line}"
        );
        assert!(!GIT_SHA.is_empty(), "the commit is never an empty string");
        for fact in [VERSION, GIT_SHA] {
            assert!(
                line.contains(fact),
                "the version line must carry `{fact}`: {line}"
            );
        }
        assert!(
            line.contains("sha "),
            "the stamp check reads `sha `: {line}"
        );
    }
}
