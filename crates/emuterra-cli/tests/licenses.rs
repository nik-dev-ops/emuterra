//! `emt licenses` — where the third-party notices are.
//!
//! ## What is proved here
//!
//! 1. the command says **where** the notices file is and **how many** entries
//!    it holds;
//! 2. a file that is not there is a **named fault**, not a silent success;
//! 3. a file that holds no entries is refused — it is not the notices file;
//! 4. the JSON answer carries the same facts.

use emuterra_cli::cmd_licenses::{output, NOTICES_NAME};
use emuterra_cli::Ctx;

/// A notices file with a few entries in it.
fn notices_file(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join(NOTICES_NAME);
    std::fs::write(
        &path,
        "THIRD-PARTY NOTICES FOR EMUTERRA\n\
         \n\
         crate: ab_glyph 0.2.32 | Apache-2.0\n\
         crate: accesskit 0.25.1 | MIT OR Apache-2.0\n\
         crate: serde 1.0.229 | MIT OR Apache-2.0\n\
         \n\
         asset: DejaVu Sans Mono\n\
         asset: Inter\n",
    )
    .expect("the notices are written");
    path
}

/// The command says where the file is and what is in it.
#[test]
fn the_command_says_where_the_notices_are_and_what_is_in_them() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let path = notices_file(dir.path());

    let out = output(&Ctx::default(), Some(path.as_path()));
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    // The command shows the path the way the rest of the program shows one:
    // relative to the home with `~` ("the path is shown relative to the home,
    // so a person's user name is not in a file they send to somebody else").
    // A temporary directory is under the home on Windows and not on Unix, so
    // the test asks the **product's** own display rule what the answer is and
    // then checks that the command used it.
    let shown = emuterra_session::display_path(&path);
    assert!(
        out.stdout.contains(&shown),
        "the path is named: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("3 crates"),
        "the count of the crates is said: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("2 assets"),
        "the count of the assets is said: {}",
        out.stdout
    );
}

/// A file that is not there is a named fault.
#[test]
fn a_file_that_is_not_there_is_a_fault() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let missing = dir.path().join(NOTICES_NAME);
    let out = output(&Ctx::default(), Some(missing.as_path()));
    assert_ne!(out.code, 0, "a file that is not there is not an answer");
    assert!(
        out.stderr.contains("cannot be read"),
        "the fault says what happened: {}",
        out.stderr
    );
    assert!(
        out.stdout.is_empty(),
        "and nothing is printed as data: {}",
        out.stdout
    );
}

/// A file that holds **no entries** is not the notices file.
#[test]
fn a_file_without_entries_is_refused() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let path = dir.path().join(NOTICES_NAME);
    std::fs::write(&path, "a file that is not the notices\n").expect("the file is written");

    let out = output(&Ctx::default(), Some(path.as_path()));
    assert_ne!(
        out.code, 0,
        "a file with no entries is not the notices file"
    );
    assert!(
        out.stderr.contains("no entries"),
        "the refusal says why: {}",
        out.stderr
    );
}

/// The JSON answer carries the same facts.
#[test]
fn the_json_answer_carries_the_same_facts() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let path = notices_file(dir.path());

    let ctx = Ctx {
        json: true,
        ..Ctx::default()
    };
    let out = output(&ctx, Some(path.as_path()));
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    let value: serde_json::Value = serde_json::from_str(&out.stdout).expect("the answer is JSON");
    assert_eq!(value["crates"], 3);
    assert_eq!(value["assets"], 2);
    assert_eq!(value["total"], 5);
    assert_eq!(value["path"], path.display().to_string());
}
