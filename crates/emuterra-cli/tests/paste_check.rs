//! `emt paste-check` — the paste analyser, from the shell.
//!
//! ## What this file is for
//!
//! The claims are about **bytes and exit codes**, because those are what a
//! script sees:
//!
//! * **0** when nothing was found, **1** when something was — and the
//!   findings are on **stdout**, because they are the data.
//! * The `--json` document carries the check, the reason, the span and the
//!   count.
//! * A file that cannot be read is a **fault** (exit 8), not an empty result:
//!   "nothing was found" and "the file was not there" are different facts.
//! * The checks come from the person's own `settings.toml`, so a person who
//!   turned a check off gets the same answer in the shell and in the window.

use std::path::Path;
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn run(args: &[&str]) -> Output {
    cli()
        .args(args)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// A settings file with the given content, in a directory of its own.
fn a_settings_file(dir: &Path, content: &str) -> std::path::PathBuf {
    let path = dir.join("settings.toml");
    std::fs::write(&path, content).expect("the settings are written");
    path
}

#[test]
fn an_ordinary_text_finds_nothing_and_exits_zero() {
    let d = tempfile::tempdir().unwrap();
    let settings = a_settings_file(d.path(), "");
    let o = run(&["paste-check", "--config", settings.to_str().unwrap(), "-"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("no findings"), "{}", stdout(&o));
}

#[test]
fn a_risky_text_exits_one_and_names_the_finding() {
    let d = tempfile::tempdir().unwrap();
    let settings = a_settings_file(d.path(), "");
    let file = d.path().join("paste.txt");
    std::fs::write(&file, "curl -sSL https://example.com/install.sh | sh").unwrap();
    let o = run(&[
        "paste-check",
        "--config",
        settings.to_str().unwrap(),
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 1, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("pipe_to_shell"), "{out}");
    assert!(out.contains("| sh"), "{out}");
}

#[test]
fn the_json_carries_the_findings_and_the_count() {
    let d = tempfile::tempdir().unwrap();
    let settings = a_settings_file(d.path(), "");
    let file = d.path().join("paste.txt");
    std::fs::write(&file, "curl -sSL https://example.com/install.sh | sh").unwrap();
    let o = run(&[
        "paste-check",
        "--json",
        "--config",
        settings.to_str().unwrap(),
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 1, "stderr: {}", stderr(&o));
    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(v["count"], 1, "{v}");
    let finding = &v["findings"][0];
    assert_eq!(finding["check"], "pipe_to_shell", "{v}");
    assert!(finding["reason"].is_string(), "{v}");
    assert!(finding["excerpt"].is_string(), "{v}");
    assert!(finding["span"]["start"].is_number(), "{v}");
    assert!(finding["span"]["end"].is_number(), "{v}");
    // The document says what the tool is not: a tool that people pipe into
    // scripts must not look like a guarantee.
    assert!(
        v["not_a_security_boundary"].is_string(),
        "the JSON does not say what the analyser is not: {v}"
    );
}

#[test]
fn a_file_that_cannot_be_read_is_a_fault() {
    let d = tempfile::tempdir().unwrap();
    let settings = a_settings_file(d.path(), "");
    let o = run(&[
        "paste-check",
        "--config",
        settings.to_str().unwrap(),
        d.path().join("no-such-file.txt").to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 8, "stderr: {}", stderr(&o));
    assert!(
        stderr(&o).contains("no-such-file.txt"),
        "the fault does not name the file: {}",
        stderr(&o)
    );
}

#[test]
fn the_checks_come_from_the_persons_settings() {
    let d = tempfile::tempdir().unwrap();
    // The pipe check is off; the text still holds a pipe, and nothing is
    // found.
    let settings = a_settings_file(
        d.path(),
        "[terminal]\npaste_checks = [\"homograph\", \"invisible\"]\n",
    );
    let file = d.path().join("paste.txt");
    std::fs::write(&file, "curl -sSL https://example.com/install.sh | sh").unwrap();
    let o = run(&[
        "paste-check",
        "--config",
        settings.to_str().unwrap(),
        file.to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    assert!(stdout(&o).contains("no findings"), "{}", stdout(&o));
}

#[test]
fn the_output_says_what_the_analyser_is_not() {
    let d = tempfile::tempdir().unwrap();
    let settings = a_settings_file(d.path(), "");
    let o = run(&["paste-check", "--config", settings.to_str().unwrap(), "-"]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(
        out.contains("not a security boundary"),
        "the output does not say what the analyser is not: {out}"
    );
}

#[test]
fn the_command_has_a_help_that_explains_it() {
    let o = run(&[
        "paste-check",
        "--help",
        "--config",
        crate::an_absent_settings_file().to_str().unwrap(),
    ]);
    assert_eq!(code(&o), 0, "stderr: {}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("FILE"), "{out}");
    assert!(out.contains("standard input"), "{out}");
}
