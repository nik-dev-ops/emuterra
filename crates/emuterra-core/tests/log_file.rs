//! The **log file** — the writer, the rotation and the redaction.
//!
//! ## What is proved here
//!
//! 1. The line is **written** — the file holds it, and the file is where the
//!    paths say it is.
//! 2. The file is **rotated** when it grows past `log.max_size_mb`, and the
//!    oldest file is dropped when there are more than `log.max_files`.
//! 3. The lines go through the **redactor** when `log.redact_secrets` is on —
//!    the person's home directory is not in the log.
//!
//! ## Why the writer and not the subscriber
//!
//! Because the subscriber is **global**: `tracing` lets one subscriber be
//! installed in a process, and a test that installed it would own the whole
//! test binary. The writer is the half that decides what a line becomes, and
//! it is the half the settings decide.

use emuterra_core::logging::write_line;
use emuterra_session::logging::LogConfig;
use emuterra_session::Settings;

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set(key, value)
        .expect("the schema takes the value");
    settings
}

/// The line is written to the file.
#[test]
fn the_line_is_written_to_the_log_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("logs").join("emuterra.log");
    let config = LogConfig::from_settings(&Settings::default());

    write_line(
        &config,
        &path,
        "2026-11-13T10:00:00Z INFO emuterra the line",
    );

    let text = std::fs::read_to_string(&path).expect("the log file");
    assert!(text.contains("the line"), "the line is in the file: {text}");
    assert!(
        text.ends_with('\n'),
        "the line ends the way a line ends: {text:?}"
    );
}

/// The file is **rotated** when it grows past the bound, and the oldest file
/// is dropped when there are more than `log.max_files`.
#[test]
fn the_file_is_rotated_and_the_oldest_is_dropped() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("emuterra.log");
    // A bound of **one** byte and **two** files: every line after the first
    // rotates, and the third file is never there.
    let config = LogConfig::from_settings(&settings_with("log.max_size_mb", "1"));
    let small = LogConfig {
        max_size_bytes: 1,
        max_files: 2,
        ..config
    };

    write_line(&small, &path, "the first line");
    write_line(&small, &path, "the second line");
    write_line(&small, &path, "the third line");

    let first = std::fs::read_to_string(&path).expect("the log file");
    assert!(
        first.contains("the third line"),
        "the newest line is in the file: {first}"
    );
    let rotated =
        std::fs::read_to_string(dir.path().join("emuterra.log.1")).expect("the rotated file");
    assert!(
        rotated.contains("the second line"),
        "the line before it is in the rotated file: {rotated}"
    );
    assert!(
        !dir.path().join("emuterra.log.2").exists(),
        "there are two files and not three: the oldest is dropped"
    );
}

/// The lines go through the **redactor** when `log.redact_secrets` is on.
#[test]
fn the_redactor_hides_the_home_directory() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("emuterra.log");
    let home = emuterra_sshconf::home_dir().expect("the home directory");
    let config = LogConfig::from_settings(&settings_with("log.redact_secrets", "true"));

    write_line(
        &config,
        &path,
        &format!("the file is at {}", home.join("secret.txt").display()),
    );

    let text = std::fs::read_to_string(&path).expect("the log file");
    assert!(
        !text.contains(&home.to_string_lossy().into_owned()),
        "the home directory is not in the log: {text}"
    );
}
