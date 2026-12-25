//! **What this build is** — the version, the commit, the date and the SSH
//! stack's version.
//!
//! The three build values are **compiled in** by the crate's build script
//! ([`build.rs`](../build.rs)), and the rules are the reproducible-builds.org
//! ones:
//!
//! * the **date** is `SOURCE_DATE_EPOCH` and **nothing else** — the clock is
//!   never read, so two builds of the same commit produce the same binary;
//! * the **commit** is `git rev-parse HEAD`, and it **degrades to
//!   `unknown`** in a release tarball (there is no `.git` there) — never to an
//!   empty string and never to a hash that is not the commit;
//! * the **`russh` version** is the resolved one out of `Cargo.lock` — the SSH
//!   stack's version is a fact a person needs when they report a problem.
//!
//! ## Why the window has the same three
//!
//! `crates/emuterra-ui/build.rs` includes the **same** shared file, so the two
//! builds cannot disagree about what a build is. The window reads them in its
//! *Help → About* panel.

/// The version of this program — the crate's own version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit this program was built from — `unknown` when there is none.
pub const GIT_SHA: &str = env!("EMUTERRA_GIT_SHA");

/// The date of the build — `unknown` when `SOURCE_DATE_EPOCH` was not set.
pub const BUILD_DATE: &str = env!("EMUTERRA_BUILD_DATE");

/// The version of the SSH stack (`russh`) this program was built with.
pub const RUSSH_VERSION: &str = env!("EMUTERRA_RUSSH_VERSION");

/// The version of the **settings schema** — the version `settings.toml` should
/// carry.
///
/// It is `SETTINGS_SCHEMA_VERSION` and **not** `SCHEMA_VERSION`: the second is
/// the bookmarks file's own version, and the two files migrate on their own
/// schedule. `the_version_line's schema is the number a settings file carries`
/// below is what keeps the two from parting again.
pub const SCHEMA: u32 = emuterra_session::SETTINGS_SCHEMA_VERSION;

/// The version of the settings schema **as the build compiled it in**.
///
/// It is read out of the session crate's own source by the build script, and
/// the two must be the same number — the test at the bottom of this file says
/// so, and a change of the source line that breaks the read is a red test
/// and not a wrong version.
pub const SCHEMA_COMPILED_IN: &str = env!("EMUTERRA_SCHEMA_VERSION");

/// The **one line** of the version, without the program's name.
///
/// It is a `&'static str` because that is what clap's `version` takes, and it
/// is composed by the build script so that `--version` and `emt version`
/// cannot say different things.
pub const VERSION_DETAIL: &str = env!("EMUTERRA_VERSION_DETAIL");

/// The four facts of a build, without the program's name.
///
/// `emt --version` prints the name **and** this, and the `version`
/// subcommand prints the name and this — so the two doors say the same thing.
pub fn version_detail() -> String {
    VERSION_DETAIL.to_string()
}

/// The one line `emt --version` and `emt version` print.
///
/// The four facts are the four a bug report needs: which version, which
/// commit, which build date and which SSH stack.
pub fn version_line() -> String {
    format!("emt {VERSION_DETAIL}")
}

/// The same four facts as a **JSON document** — a stable contract for a
/// script.
pub fn version_json() -> serde_json::Value {
    serde_json::json!({
        "name": "emuterra",
        "version": VERSION,
        "git_sha": GIT_SHA,
        "build_date": BUILD_DATE,
        "russh": RUSSH_VERSION,
        "schema": SCHEMA,
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    })
}

#[cfg(test)]
mod tests {
    //! The build's own claims, as tests.

    use super::*;

    /// The schema's version the build compiled in is the one the session
    /// crate holds.
    ///
    /// The build script reads the number out of the session crate's **source**
    /// (a build script cannot ask a crate for a value), and this test is what
    /// says that the read still works: a change of the line that breaks it is a
    /// red test and not a version that lies.
    #[test]
    fn the_compiled_in_schema_is_the_session_crates_own() {
        assert_eq!(
            SCHEMA_COMPILED_IN,
            SCHEMA.to_string(),
            "the build compiled in a schema version the session crate does not have"
        );
    }

    /// The number the version line calls `schema` is the number **a settings
    /// file this build writes** carries.
    ///
    /// This is the meaning the field's own doc claims, and it is the thing that
    /// was wrong: the version line printed the bookmarks file's version (1)
    /// while `settings.toml` said `schema = 2`. A bug report or a script that
    /// reads `emt version --json`'s `schema` to decide whether a settings
    /// file is from this build was told the wrong number, and nothing in the
    /// suite noticed, because the two constants were both alive and one of them
    /// was simply the wrong one to ask.
    #[test]
    fn the_version_lines_schema_is_the_number_a_settings_file_carries() {
        assert_eq!(
            SCHEMA,
            emuterra_session::Settings::default().schema,
            "the version line must print the settings schema, not another file's"
        );
        assert_eq!(
            SCHEMA,
            emuterra_session::SETTINGS_SCHEMA_VERSION,
            "and it is the settings constant, not `SCHEMA_VERSION` (the bookmarks file)"
        );
    }

    /// The one line carries **all four** facts.
    #[test]
    fn the_version_line_carries_the_four_facts() {
        let line = VERSION_DETAIL;
        for fact in [VERSION, GIT_SHA, BUILD_DATE, RUSSH_VERSION] {
            assert!(
                line.contains(fact),
                "the version line must carry `{fact}`: {line}"
            );
        }
    }
}
