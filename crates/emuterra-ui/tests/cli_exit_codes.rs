//! `emuterra-gui`'s own exit codes, measured on the **real binary**.
//!
//! ## Why a process and not `parse_args`
//!
//! Because the defect this file exists for was never in the parser. `parse_args` returned
//! the usage text for `-h`/`--help` and `main` mapped **every** `Err` to
//! `ExitCode::FAILURE`, so `emuterra-gui --help` printed the right text on the wrong
//! stream and then reported failure — and no unit test on `parse_args` could see that,
//! because the exit code was decided two calls away. `main.rs`'s own tests cover the
//! split; these run the process, because a script that writes
//! `emuterra-gui --help > /dev/null` and checks `$?` is the thing that was broken.
//!
//! One binary is built here and it is the one the person types: `main.rs` is the
//! `[[bin]] emuterra-gui` of `crates/emuterra-ui/Cargo.toml`.

use std::path::Path;
use std::process::{Command, Output};

/// Run the shipped binary with `args` and wait for it.
fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_emuterra-gui"))
        .args(args)
        .output()
        .expect("emuterra-gui runs")
}

#[test]
fn help_is_a_success_and_an_unknown_option_is_a_fault() {
    // `--help`, `-h`: the usage text on **stdout**, exit **0**.
    for flag in ["--help", "-h"] {
        let out = run(&[flag]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "`emuterra-gui {flag}` printed the usage text and then exited {}; asking a \
             program a question is not a failure",
            out.status
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("USAGE:") && stdout.contains("emuterra-gui [OPTIONS]"),
            "`{flag}` printed to stderr instead: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stderr.is_empty(),
            "`{flag}` wrote to stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // An unknown option is still a fault: non-zero, and the **reason on stderr** so it
    // is not lost in a shell that only keeps stdout.
    let bad = run(&["--nope"]);
    assert_eq!(
        bad.status.code(),
        Some(1),
        "an unknown option is a fault and stays one: {}",
        bad.status
    );
    let stderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        stderr.contains("`--nope` is not an option of `emuterra-gui`"),
        "and it says which option and which binary: {stderr}"
    );
    assert!(
        bad.stdout.is_empty(),
        "the refusal is not mixed into stdout: {}",
        String::from_utf8_lossy(&bad.stdout)
    );
}

/// A flag that takes a value and is handed none is a fault on the same terms — the second
/// kind of `Err` the old `main` mapped to failure, and the one that must **not** have
/// been fixed by making every `Err` a success.
#[test]
fn a_flag_with_no_value_is_still_a_fault() {
    let out = run(&["--frames"]);
    assert_eq!(out.status.code(), Some(1), "{}", out.status);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("--frames needs a number"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `--version`: the build line on **stdout**, exit **0**, nothing on stderr, and the
/// process ends — it never opens a window. `ci/stamp-check.sh` reads this line before a
/// native capture launches the binary, so the answer has to be a script's answer: one
/// line, the right stream, a clean exit.
#[test]
fn version_is_a_success_and_prints_one_build_line() {
    let out = run(&["--version"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "`emuterra-gui --version` must answer and leave: {}",
        out.status
    );
    assert!(
        out.stderr.is_empty(),
        "the version line goes to stdout, not to the failure stream: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(
        stdout.lines().count() == 1,
        "the build line is one line for a script to read: {stdout:?}"
    );
    assert!(
        stdout.starts_with("emuterra-gui "),
        "the line names the binary the person typed: {stdout}"
    );
    assert!(
        stdout.contains("sha ") && stdout.contains("built ") && stdout.contains("russh "),
        "the line carries the facts of the build: {stdout}"
    );
}

/// The **gate's** claim, measured on the real binary: the commit `emuterra-gui
/// --version` names is the commit the tree is at.
///
/// A shared `CARGO_TARGET_DIR` can hand this checkout a binary that another tree's
/// build stamped, and `--version` is where `ci/stamp-check.sh` reads it from before a
/// capture launches the window. This test is the same assertion on the **dev** route —
/// the one `cargo test` itself builds — so the class is caught here and not only in the
/// capture script.
///
/// The honest limit, stated with the claim: the test reads the binary cargo built **for
/// this run**; a `dist` artifact in the shared store is the gate's subject, not this
/// test's, and only the stamp check in front of a capture looks at it.
#[test]
fn the_version_line_names_the_commit_the_tree_is_at() {
    let out = run(&["--version"]);
    assert!(out.status.success(), "{}", out.status);
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stamped = commit_after("sha ", &line).unwrap_or_else(|| panic!("no commit in: {line}"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tree = git_head(&root);
    match tree {
        Some(head) => assert_eq!(
            stamped, head,
            "STAMP MISMATCH: `emuterra-gui --version` names {stamped}, but this tree is \
             at {head} — the shared CARGO_TARGET_DIR handed this checkout another tree's \
             artifact. Force the stamp to move and rebuild: `touch \
             crates/emuterra-ui/build.rs crates/emuterra-cli/build.rs`, then rebuild the \
             binary before running any capture or proof against it."
        ),
        // No git to ask (a tarball, a machine without git): the build could not have
        // named this tree either, and `unknown` or a well-formed commit is the honest
        // answer — never an empty string, never a fragment.
        None => assert!(
            stamped == "unknown"
                || (stamped.len() == 40 && stamped.bytes().all(|b| b.is_ascii_hexdigit())),
            "a build that cannot ask git must say `unknown`, else a full commit: {stamped:?}"
        ),
    }
}

/// The token after `marker` up to the next separator — `sha <hex>, built …`.
fn commit_after(marker: &str, line: &str) -> Option<String> {
    let rest = line.split(marker).nth(1)?;
    let token: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    (!token.is_empty()).then_some(token)
}

/// `git rev-parse HEAD` at `root`, or `None` when there is no git or no checkout.
fn git_head(root: &Path) -> Option<String> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let head = text.trim();
    (head.len() == 40 && head.chars().all(|c| c.is_ascii_hexdigit())).then(|| head.to_string())
}
