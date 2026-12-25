//! The seven `log.*` settings — the reader that was missing.
//!
//! ## What is proved here
//!
//! Every one of the seven keys is read, and the reader is the same one the
//! program uses: `emuterra_session::logging::LogConfig::from_settings`. One
//! test per key, because a key that is read by one test and by another is a
//! key whose reading is a coincidence.
//!
//! ## What is not proved here
//!
//! That the file is **written**: that is the writer's own claim, and it lives
//! in `emuterra-core` (`emuterra_core::logging`), which owns the subscriber.

use emuterra_session::logging::{LogConfig, LogLevel};
use emuterra_session::Settings;

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set(key, value)
        .expect("the schema takes the value");
    settings
}

/// `log.level` — the lowest level that is written.
#[test]
fn the_level_is_read_from_the_settings() {
    assert_eq!(
        LogConfig::from_settings(&settings_with("log.level", "debug")).level,
        LogLevel::Debug,
        "the reader takes the level the settings name"
    );
    assert_eq!(
        LogConfig::from_settings(&settings_with("log.level", "error")).level,
        LogLevel::Error,
        "and the level that is not the default"
    );
}

/// `log.file` — whether the log is written to a file at all.
#[test]
fn the_file_is_written_or_it_is_not() {
    assert!(
        !LogConfig::from_settings(&settings_with("log.file", "false")).to_file,
        "the file is not written when the settings say so"
    );
    assert!(
        LogConfig::from_settings(&settings_with("log.file", "true")).to_file,
        "and it is written when they say the other thing"
    );
}

/// `log.max_size_mb` — how large the file may grow.
#[test]
fn the_size_is_read_from_the_settings() {
    assert_eq!(
        LogConfig::from_settings(&settings_with("log.max_size_mb", "3")).max_size_bytes,
        3 * 1024 * 1024,
        "the reader takes the size the settings name"
    );
}

/// `log.max_files` — how many files are kept.
#[test]
fn the_number_of_files_is_read_from_the_settings() {
    assert_eq!(
        LogConfig::from_settings(&settings_with("log.max_files", "2")).max_files,
        2,
        "the reader takes the number the settings name"
    );
}

/// `log.redact_secrets` — whether the lines go through the redactor.
#[test]
fn the_redaction_is_read_from_the_settings() {
    assert!(
        !LogConfig::from_settings(&settings_with("log.redact_secrets", "false")).redact,
        "the reader takes the answer the settings give"
    );
    assert!(
        LogConfig::from_settings(&settings_with("log.redact_secrets", "true")).redact,
        "and the other answer"
    );
}

/// `log.profile_events` — whether the latency and the throughput of every
/// transfer are recorded.
#[test]
fn the_profile_events_are_read_from_the_settings() {
    assert!(
        LogConfig::from_settings(&settings_with("log.profile_events", "true")).profile_events,
        "the reader takes the answer the settings give"
    );
    assert!(
        !LogConfig::from_settings(&settings_with("log.profile_events", "false")).profile_events,
        "and the other answer"
    );
}

/// `log.max_binary_mb` — how large the program's own binary may be.
#[test]
fn the_binary_bound_is_read_from_the_settings() {
    assert_eq!(
        LogConfig::from_settings(&settings_with("log.max_binary_mb", "30")).max_binary_bytes,
        30 * 1024 * 1024,
        "the reader takes the bound the settings name"
    );
}
