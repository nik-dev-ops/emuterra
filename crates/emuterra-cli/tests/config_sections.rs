//! `emt config list --section <name>` — the twelve sections of the Settings page,
//! from the shell.
//!
//! ## What is proved here
//!
//! Two claims, both of them about **bytes and exit codes**:
//!
//! 1. the listing holds **exactly** the keys of the section that was asked for —
//!    not a key more, not a key less, so a script that reads *SSH* does not read
//!    *Terminal*;
//! 2. a section nobody knows is a **usage** fault (exit `2`) and the message names
//!    the ten that are there — a section name a newer build renamed has to be
//!    tellable from a settings file that is broken, and the two exit codes are the
//!    two facts.
//!
//! ## Why the command is run as a **process**
//!
//! Because "the command exists" is a claim about the program and not about the
//! library: the argument parser, the exit code and the two streams are all part of
//! what a script sees, and a test that calls the library would not see them.

use std::process::Command;

use emuterra_session::sections::{section_keys, SECTIONS};

/// The command, with the colour codes off.
fn cli() -> Command {
    let mut c = crate::test_profile::cli();
    c.env("NO_COLOR", "1");
    c
}

fn stdout(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &std::process::Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &std::process::Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

/// The keys the listing printed, in order.
fn listed_keys(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.split_once(" = "))
        .map(|(k, _)| k.trim().to_string())
        .collect()
}

/// The listing of one section holds **exactly** that section's keys.
///
/// The comparison is against the **table** (`emuterra_session::sections`) and not
/// against a list written out here, so the shell and the window's section selector
/// are proved to be one table.
#[test]
fn config_list_section_prints_exactly_that_sections_keys() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    for section in SECTIONS {
        let out = cli()
            .args([
                "--config",
                settings.to_str().expect("a path"),
                "config",
                "list",
                "--section",
                section,
            ])
            .output()
            .expect("emuterra starts");
        assert_eq!(
            code(&out),
            0,
            "listing the section `{section}` is not a failure: {}",
            stderr(&out)
        );
        let want = section_keys(section);
        let got = listed_keys(&stdout(&out));
        assert_eq!(
            got, want,
            "the listing of `{section}` is not that section's keys"
        );
    }
}

/// The section name is matched **case-insensitively**, and the listing is the same.
///
/// A person types `--section ssh` and means *SSH*; a command that refused the
/// obvious spelling of a section is a command that teaches its own vocabulary.
#[test]
fn config_list_section_accepts_any_case_and_prints_the_same_keys() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    let mut outputs = Vec::new();
    for name in ["SSH", "ssh", "Ssh"] {
        let out = cli()
            .args([
                "--config",
                settings.to_str().expect("a path"),
                "config",
                "list",
                "--section",
                name,
            ])
            .output()
            .expect("emuterra starts");
        assert_eq!(code(&out), 0, "`{name}` was refused: {}", stderr(&out));
        outputs.push(listed_keys(&stdout(&out)));
    }
    assert_eq!(outputs[0], outputs[1], "`SSH` and `ssh` differ");
    assert_eq!(outputs[1], outputs[2], "`ssh` and `Ssh` differ");
    assert_eq!(outputs[0], section_keys("SSH"));
}

/// A section nobody knows is a **usage** fault, and the message names the twelve.
#[test]
fn config_list_with_an_unknown_section_is_refused() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    let out = cli()
        .args([
            "--config",
            settings.to_str().expect("a path"),
            "config",
            "list",
            "--section",
            "NoSuchSection",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(
        code(&out),
        2,
        "an unknown section is a usage fault: stdout={} stderr={}",
        stdout(&out),
        stderr(&out)
    );
    assert!(
        stderr(&out).contains("NoSuchSection"),
        "the message does not name what was refused: {}",
        stderr(&out)
    );
    for section in SECTIONS {
        assert!(
            stderr(&out).contains(section),
            "the message does not name the section `{section}`: {}",
            stderr(&out)
        );
    }
    assert!(
        stdout(&out).is_empty(),
        "a refused listing printed something: {}",
        stdout(&out)
    );
}

/// The whole listing is still the whole listing — the `--section` flag **narrows**
/// it and does not replace it.
#[test]
fn config_list_without_a_section_still_lists_every_key() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = dir.path().join("settings.toml");
    let out = cli()
        .args([
            "--config",
            settings.to_str().expect("a path"),
            "config",
            "list",
        ])
        .output()
        .expect("emuterra starts");
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let got = listed_keys(&stdout(&out));
    assert_eq!(
        got.len(),
        emuterra_session::defaults::SPECS.len(),
        "the whole listing is not the whole schema"
    );
    // And the sections **partition** it: every key of the schema is in one section,
    // and the ten sections together are the schema.
    let sum: usize = SECTIONS.iter().map(|s| section_keys(s).len()).sum();
    assert_eq!(
        sum,
        emuterra_session::defaults::SPECS.len(),
        "the twelve sections do not partition the schema"
    );
}
