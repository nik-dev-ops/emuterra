//! The **log** — the settings that say what is written, where, and how much
//! of it is kept.
//!
//! ## Why this module exists
//!
//! Because the seven `log.*` settings were a promise without a reader: the
//! schema named them, the Settings page showed them, the generated reference
//! described them — and nothing in the program read them. There was no
//! subscriber, no log file and no rotation.
//!
//! ## What is here and what is not
//!
//! Here is the **configuration**: the seven keys, read once, out of the
//! settings. The reader that *writes* the log is `emuterra-core`'s
//! (`emuterra_core::logging`), because the writing is a `tracing` subscriber
//! and this crate must not depend on the tracing stack.
//!
//! So the split is the one the codebase uses everywhere: **the settings are
//! read here**, and the **decision** is taken by the crate that owns the
//! thing being decided.

use crate::settings::Settings;

/// The **levels** the log knows.
///
/// The five words are the schema's own (`log.level`), and they are ordered
/// from the most talkative to the least — the order is what the filter
/// compares, so a level of `warn` lets `warn` and `error` through and stops
/// the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    /// Everything, including the tracing of the protocol itself.
    Trace,
    /// The decisions the program takes and why.
    Debug,
    /// The ordinary life of the program.
    Info,
    /// The things that are not right but are not broken.
    Warn,
    /// The things that are broken.
    Error,
}

impl LogLevel {
    /// The level a word names.
    ///
    /// An unknown word is the **default** and not an error: the schema drops
    /// an invalid enum value with a warning and the program carries on with
    /// the default, so this is where that default is applied.
    pub fn parse(word: &str) -> LogLevel {
        match word.trim() {
            "trace" => LogLevel::Trace,
            "debug" => LogLevel::Debug,
            "warn" => LogLevel::Warn,
            "error" => LogLevel::Error,
            _ => LogLevel::Info,
        }
    }

    /// The level's own word — the one the schema and the log file use.
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

/// The **configuration** of the log — the seven `log.*` settings.
///
/// ## Why one struct
///
/// Because they travel **together**: the level decides what is written, the
/// file decides whether it is written at all, the two sizes decide how much
/// of it is kept, and the two flags decide what the lines may carry. A
/// caller that took them one by one could pair the level of one run with the
/// size of another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogConfig {
    /// The lowest level that is written (`log.level`).
    pub level: LogLevel,
    /// Whether the log is written to a file at all (`log.file`).
    pub to_file: bool,
    /// How large the file may grow before it is rotated (`log.max_size_mb`),
    /// in **bytes**.
    pub max_size_bytes: u64,
    /// How many files are kept (`log.max_files`).
    pub max_files: u32,
    /// Whether the lines go through the redactor (`log.redact_secrets`).
    pub redact: bool,
    /// Whether the latency and the throughput of every transfer are recorded
    /// (`log.profile_events`).
    pub profile_events: bool,
    /// How large the program's own binary may be (`log.max_binary_mb`), in
    /// **bytes**.
    pub max_binary_bytes: u64,
}

/// A megabyte, in bytes — the unit the two size settings are given in.
const MEGABYTE: u64 = 1024 * 1024;

impl LogConfig {
    /// The configuration the settings describe.
    ///
    /// Every one of the seven keys is read here, and nothing else is: the
    /// defaults come from the schema (`emuterra_session::defaults`), so there
    /// is no second copy of a number here.
    pub fn from_settings(settings: &Settings) -> LogConfig {
        LogConfig {
            level: LogLevel::parse(settings.str_or_default("log.level")),
            to_file: settings.bool_or_default("log.file"),
            max_size_bytes: (settings.int_or_default("log.max_size_mb").max(1) as u64) * MEGABYTE,
            max_files: settings.int_or_default("log.max_files").max(1) as u32,
            redact: settings.bool_or_default("log.redact_secrets"),
            profile_events: settings.bool_or_default("log.profile_events"),
            max_binary_bytes: (settings.int_or_default("log.max_binary_mb").max(1) as u64)
                * MEGABYTE,
        }
    }

    /// The schema's own defaults.
    pub fn defaults() -> LogConfig {
        LogConfig::from_settings(&Settings::default())
    }
}
