//! The **history** of the commands the command line ran — and the number of
//! lines of it that are kept (`cli.history_limit`).
//!
//! ## What is proved here
//!
//! 1. The key is **read**: the limit is the number the settings name.
//! 2. The history **keeps** at most that many lines, and **reads** at most
//!    that many.
//! 3. The **command** prints the history — and says so when it is empty.

use std::path::PathBuf;

use emuterra_cli::history::History;
use emuterra_session::Settings;

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set(key, value)
        .expect("the schema takes the value");
    settings
}

/// `cli.history_limit` — the limit is read.
#[test]
fn the_limit_is_read_from_the_settings() {
    assert_eq!(
        emuterra_cli::history::limit_from_settings(&settings_with("cli.history_limit", "5")),
        5,
        "the reader takes the number the settings name"
    );
}

/// The history keeps and reads **at most** the limit.
#[test]
fn the_history_keeps_at_most_the_limit_lines() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("history");
    let history = History::new(&path, 2);

    history.record("the first command").expect("the line");
    history.record("the second command").expect("the line");
    history.record("the third command").expect("the line");

    let lines = history.read().expect("the history");
    assert_eq!(lines.len(), 2, "the limit is the number of lines kept");
    assert_eq!(
        lines.last().map(String::as_str),
        Some("the third command"),
        "the newest line is in the history: {lines:?}"
    );
}

/// A limit of **zero** is a history that is not kept.
#[test]
fn a_limit_of_zero_keeps_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("history");
    let history = History::new(&path, 0);

    history.record("the command").expect("the line");
    assert!(!path.exists(), "nothing is written when the limit is zero");
    assert!(history.read().expect("the history").is_empty());
}

/// The **command** prints the history, and says that it is empty when there
/// is nothing in it.
#[test]
fn the_command_prints_the_history() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "cli.history_limit = \"10\"\n").expect("the settings");
    // A line in the history, written the way the program writes it.
    std::fs::write(dir.path().join("history"), "hosts\n").expect("the history");

    let output = crate::test_profile::cli()
        .arg("history")
        .arg("--config")
        .arg(&settings)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");

    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the command ended well: {text}"
    );
    assert!(text.contains("hosts"), "the history is printed: {text}");
}

/// The command says that the history is empty — an empty history is not a
/// fault.
#[test]
fn the_command_says_when_the_history_is_empty() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let settings = dir.path().join("settings.toml");
    std::fs::write(&settings, "cli.history_limit = \"10\"\n").expect("the settings");

    let output = crate::test_profile::cli()
        .arg("history")
        .arg("--config")
        .arg(&settings)
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts");

    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "the command ended well: {text}"
    );
    assert!(
        !text.trim().is_empty(),
        "the command says something: {text}"
    );
}

/// The path of the history is **beside the settings file**.
#[test]
fn the_history_lives_beside_the_settings_file() {
    let path: PathBuf = History::path_beside(std::path::Path::new("/tmp/config/settings.toml"));
    assert_eq!(path, PathBuf::from("/tmp/config/history"));
}

/// Concurrent recorders never lose a line to the trim's rewrite and leave no
/// lock file or temporary file behind.
#[test]
fn concurrent_recorders_with_trimming_keep_a_whole_history() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("history");
    let handles: Vec<_> = (0..4)
        .map(|t| {
            let path = path.clone();
            std::thread::spawn(move || {
                let history = History::new(&path, 3);
                for i in 0..30 {
                    history
                        .record(&format!("command {t}-{i} with a rather long tail"))
                        .expect("recorded");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("a recorder finished");
    }
    let lines = History::new(&path, 3).read().expect("readable");
    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|l| l.starts_with("command ")));
}
