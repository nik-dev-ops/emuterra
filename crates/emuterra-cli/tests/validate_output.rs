//! `emt validate` — the **bytes** are a contract.
//!
//! A move that changed a byte would break every script that reads the output,
//! so this file **pins** the bytes: the exact lines of the human form and the
//! exact document of the JSON form, for a fixture config with faults in it and
//! in the file it includes.
//!
//! The fixture is written here: example hosts (`web-1`, `db-1`) and RFC 5737
//! addresses, and never a real `~/.ssh/config`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn cli() -> Command {
    crate::test_profile::cli()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// A config with faults in it **and** in the file it includes.
fn fixture(dir: &Path) -> PathBuf {
    std::fs::write(dir.join("extra.conf"), "Include no-such-file.conf\n").unwrap();
    let path = dir.join("config");
    std::fs::write(
        &path,
        "Include extra.conf\n\
         \n\
         Host web-1\n\
         HostName 192.0.2.10\n\
         Frobnicate yes\n",
    )
    .unwrap();
    path
}

/// The one line the command prints for one finding.
///
/// The **same four keys** and the same values the command has always printed —
/// `file`, `kind`, `line`, `message` — and the line is written out here so
/// that a change of a key's name or of the order is a **failing test** and not
/// a new contract.
fn expected_line(file: &Path, kind: &str, line: Option<usize>, message: &str) -> String {
    format!(
        "  {{\"file\":{},\"kind\":{},\"line\":{},\"message\":{}}}",
        serde_json::json!(file.display().to_string()),
        serde_json::json!(kind),
        serde_json::json!(line),
        serde_json::json!(message)
    )
}

#[test]
fn the_human_output_is_the_same_bytes_it_was() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture(d.path());
    let o = cli()
        .args(["validate", cfg.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&o), 8, "a config with problems exits 8");

    let mut expected = format!(
        "✗ {} — 2 problems in 2 files\n\n",
        emuterra_session::display_path(&cfg)
    );
    // The order is by file and then by line: the main file's own fault first
    // (`config` before `extra.conf`), and the fault of the **included** file
    // second — with the included file as its own origin.
    expected.push_str(&expected_line(
        &cfg,
        "unknown-directive",
        Some(5),
        "unknown directive `Frobnicate`",
    ));
    expected.push('\n');
    expected.push_str(&expected_line(
        &d.path().join("extra.conf"),
        "missing-include",
        Some(1),
        "include target not found: no-such-file.conf",
    ));
    expected.push('\n');
    assert_eq!(stdout(&o), expected);
}

#[test]
fn the_json_output_is_the_same_document_it_was() {
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture(d.path());
    let o = cli()
        .args(["validate", cfg.to_str().unwrap(), "--json"])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&o), 8);

    let v: serde_json::Value = serde_json::from_str(&stdout(&o)).expect("valid JSON");
    assert_eq!(v["config"], cfg.display().to_string());
    assert_eq!(v["files_loaded"], 2);
    assert_eq!(v["hosts"], 1);
    let diags = v["diagnostics"].as_array().expect("the diagnostics");
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0]["kind"], "unknown-directive");
    assert_eq!(diags[0]["line"], 5);
    assert_eq!(diags[0]["file"], cfg.display().to_string());
    assert_eq!(diags[0]["message"], "unknown directive `Frobnicate`");
    assert_eq!(diags[1]["kind"], "missing-include");
    assert_eq!(diags[1]["line"], 1);
    assert_eq!(
        diags[1]["file"],
        d.path().join("extra.conf").display().to_string()
    );
    assert_eq!(
        diags[1]["message"],
        "include target not found: no-such-file.conf"
    );
}

#[test]
fn a_clean_config_says_so_and_exits_zero() {
    let d = tempfile::tempdir().unwrap();
    let cfg = d.path().join("config");
    std::fs::write(&cfg, "Host web-1\n  HostName 192.0.2.10\n").unwrap();
    let o = cli()
        .args(["validate", cfg.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .arg("--config")
        .arg(crate::an_absent_settings_file())
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&o), 0);
    assert_eq!(
        stdout(&o),
        format!(
            "✓ {} — 1 file, 1 host, no problems\n",
            emuterra_session::display_path(&cfg)
        )
    );
}

#[test]
fn the_command_and_the_shared_collection_agree() {
    // The claim the move rests on: the window's panel and the command read the
    // **same** collection, so the panel cannot show a different list.
    let d = tempfile::tempdir().unwrap();
    let cfg = fixture(d.path());
    let report = emuterra_session::config_report::collect(&cfg);
    assert_eq!(report.files, 2);
    assert_eq!(report.hosts, 1);
    assert_eq!(report.problem_count(), 2);

    let o = cli()
        .args(["validate", cfg.to_str().unwrap()])
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");
    let printed = stdout(&o);
    for finding in &report.findings {
        let line = expected_line(&finding.file, finding.kind, finding.line, &finding.message);
        assert!(
            printed.contains(&line),
            "the command does not print the finding the collection holds: {line}\n{printed}"
        );
    }
}
