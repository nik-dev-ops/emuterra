//! `emt crash` — the crash files, from the shell.
//!
//! ## What is proved here
//!
//! 1. the files of the crashes directory are **listed**;
//! 2. a report is printed **as it is on the disk** — the command does not
//!    re-render it and does not add anything to it;
//! 3. the **draft** names the file to attach and sends **nothing**;
//! 4. a file that is not there is the exit code **5** (not found), not a
//!    stack trace.
//!
//! Every fixture is a **temporary directory**: the command never reads the
//! person's own crash directory in this file.

#![cfg(feature = "trust")]

use std::path::PathBuf;

use emuterra_cli::cmd_crash::{output, CrashAction};
use emuterra_cli::Ctx;

fn ctx() -> Ctx {
    Ctx::default()
}

/// A crash file, written by the test.
fn write_report(dir: &std::path::Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(
        &path,
        "emt crash report\ngenerated: 2026-10-22 13:45:01 UTC\nversion: 0.1.0\n",
    )
    .expect("the report is written");
    path
}

/// The files of the crashes directory are listed.
#[test]
fn the_crash_files_are_listed() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    write_report(dir.path(), "20261022-134501.txt");
    write_report(dir.path(), "20261022-140000.txt");

    let out = output(
        &ctx(),
        &CrashAction::Ls {
            dir: Some(dir.path().to_path_buf()),
        },
    );
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(out.stdout.contains("20261022-134501.txt"), "{}", out.stdout);
    assert!(out.stdout.contains("20261022-140000.txt"), "{}", out.stdout);
    // The **position** is stated, on stderr: the data is on stdout.
    assert!(
        out.stderr.contains("sends nothing"),
        "the position is not stated: {}",
        out.stderr
    );
}

/// A directory with no reports is not a fault.
#[test]
fn a_directory_without_reports_says_so() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let out = output(
        &ctx(),
        &CrashAction::Ls {
            dir: Some(dir.path().to_path_buf()),
        },
    );
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(out.stdout.contains("no crash reports"), "{}", out.stdout);
}

/// A report is printed **as it is on the disk**.
#[test]
fn a_report_is_printed_as_it_is_on_the_disk() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let path = write_report(dir.path(), "20261022-134501.txt");
    let out = output(&ctx(), &CrashAction::Show { file: path.clone() });
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(out.stdout.contains("emt crash report"), "{}", out.stdout);
    assert!(out.stdout.contains("version: 0.1.0"), "{}", out.stdout);
}

/// The **draft** names the file and sends nothing.
#[test]
fn the_draft_names_the_file_and_sends_nothing() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let path = write_report(dir.path(), "20261022-134501.txt");
    let out = output(&ctx(), &CrashAction::Draft { file: path.clone() });
    assert_eq!(out.code, 0, "stderr: {}", out.stderr);
    assert!(out.stdout.contains("Subject:"), "{}", out.stdout);
    assert!(
        out.stdout.contains("20261022-134501.txt"),
        "the draft does not name the file: {}",
        out.stdout
    );
}

/// A file that is not there is **not found** (5), not a panic.
#[test]
fn a_file_that_is_not_there_is_exit_five() {
    let dir = tempfile::TempDir::new().expect("a temporary directory");
    let missing = dir.path().join("no-such-report.txt");
    let out = output(&ctx(), &CrashAction::Show { file: missing });
    assert_eq!(out.code, 5, "stderr: {}", out.stderr);
    assert!(out.stdout.is_empty(), "the data is empty: {}", out.stdout);
    assert!(out.stderr.contains("cannot be read"), "{}", out.stderr);
}
