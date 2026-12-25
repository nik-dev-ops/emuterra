//! The window's crash report carries the commit the window was built from, not
//! `unknown`.

use emuterra_core::crash::{CrashReport, Redactor};

#[test]
fn a_window_crash_report_names_the_build_s_commit() {
    let sha = emuterra_ui::build_info::GIT_SHA;
    let report = CrashReport::new("boom", None, "", emuterra_ui::build_info::crash_build())
        .render(&Redactor::new());
    assert!(
        report.contains(&format!("git-sha: {sha}\n")),
        "the report was: {report}"
    );
    // The checkout this runs in is a git repository, so the build script found
    // a commit; `unknown` would be the old bug.
    if std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.git")
        .exists()
    {
        assert_ne!(sha, "unknown", "the window build did not read the commit");
        assert!(sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
