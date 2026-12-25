//! The **audit log** — as tests.
//!
//! - the log holds **the decision and not the content**;
//! - the file is **append-only** — a record is never rewritten;
//! - the audit can be **turned off**, and the reader says so instead of
//!   answering with an empty list;
//! - the **path** is a setting (`ai.audit_path`) and the default comes from
//!   the paths;
//! - the writer reads **no clock**.

use std::path::{Path, PathBuf};

use emuterra_ai::audit::{
    self, AuditListing, AuditRecord, AuditWriter, Decision, MAX_SUMMARY_BYTES,
};
use emuterra_session::paths::Paths;
use emuterra_session::settings::Settings;

/// The marker of the session's text — the thing that must **not** be in the
/// file's bytes.
const MARKER: &str = "MARKER-SESSION-TEXT-9F3A";

/// A writer over a temporary file, and the directory that holds it.
fn writer(enabled: bool) -> (tempfile::TempDir, AuditWriter) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("ai-audit.jsonl");
    (dir, AuditWriter::new(path, enabled))
}

/// A record of a decision that was allowed.
fn record(summary: &str) -> AuditRecord {
    AuditRecord::new(
        "2026-10-22T09:15:00Z",
        "default",
        "explain_output",
        summary,
        Decision::Allowed,
    )
}

/// The bytes of the log.
fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

/// **The log holds the decision and not the content**.
///
/// The session's text is **refused** — it is long and it has line breaks, and
/// a summary that long *is* the content — so the marker of that text is
/// absent from the file's bytes. And the decision that was made about it is
/// **there**: the refusal loses the content and not the decision.
#[test]
fn the_audit_holds_the_decision_and_not_the_content() {
    let (dir, writer) = writer(true);
    let path = writer.path().to_path_buf();

    // The session's text, as a caller that did not think would hand it over.
    let session_text = format!("{MARKER}\nline two of the output\nline three of the output");
    let refused = writer.append(&record(&session_text));
    assert!(refused.is_err(), "the content is refused: {refused:?}");

    // The file was not touched by the refusal — not even created.
    assert!(
        !path.exists(),
        "a refused record leaves no file behind: {}",
        path.display()
    );

    // And the decision about it is written.
    writer
        .append(&record("the last command failed"))
        .expect("the decision is written");

    let text = String::from_utf8(bytes(&path)).expect("the log is text");
    assert!(
        !text.contains(MARKER),
        "the marker of the session's text is absent from the file's bytes: {text}"
    );
    assert!(
        text.contains("allowed"),
        "the decision is in the file: {text}"
    );
    assert!(
        text.contains("explain_output") && text.contains("default"),
        "the tool and the profile are in the file: {text}"
    );
    drop(dir);
}

/// **A record is never rewritten** — the file is append-only.
#[test]
fn a_record_is_never_rewritten() {
    let (dir, writer) = writer(true);
    let path = writer.path().to_path_buf();

    writer
        .append(&record("the first decision"))
        .expect("written");
    let first = bytes(&path);
    assert_eq!(
        String::from_utf8_lossy(&first).lines().count(),
        1,
        "one line so far: {first:?}"
    );

    writer
        .append(&record("the second decision"))
        .expect("written");
    let second = bytes(&path);

    assert!(
        second.starts_with(&first),
        "the first line is byte for byte what it was: {second:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&second).lines().count(),
        2,
        "two records, two lines: {second:?}"
    );
    drop(dir);
}

/// **The path is a setting**, and the default is the program's own log
/// directory.
#[test]
fn the_audit_path_setting_is_honoured() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // The paths of a program whose directories are in the temporary
    // directory: the test must not touch the developer's own configuration
    // directory, not even to look at where it would be.
    let paths = Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    };

    // The default: `<config>/logs/ai-audit.jsonl`.
    let settings = Settings::default();
    let default_path = paths.ai_audit_file(&settings);
    assert_eq!(
        default_path,
        paths.logs_dir().join("ai-audit.jsonl"),
        "the default is the log directory's file"
    );

    // A named file: the setting wins.
    let named = dir.path().join("decisions.jsonl");
    let mut changed = Settings::default();
    changed
        .set("ai.audit_path", named.to_str().expect("a path"))
        .expect("the setting is accepted");
    assert_eq!(
        paths.ai_audit_file(&changed),
        named,
        "the setting names the file"
    );

    // And the writer uses the path the paths gave it.
    let writer = AuditWriter::new(paths.ai_audit_file(&changed), true);
    writer
        .append(&record("a decision at the named path"))
        .expect("written");
    assert!(named.exists(), "the file the setting named is there");
    drop(dir);
}

/// **The audit can be turned off** — and the reader says so.
#[test]
fn the_audit_can_be_turned_off() {
    let (dir, writer) = writer(false);
    let path = writer.path().to_path_buf();

    writer
        .append(&record("a decision that is never written"))
        .expect("nothing is written and nothing fails");
    assert!(
        !path.exists(),
        "a writer that is off creates no file: {}",
        path.display()
    );

    let listing = audit::read(&path, false);
    assert_eq!(listing, AuditListing::Off, "the reader says so");
    assert!(
        listing.sentence().contains("turned off"),
        "and the sentence says why: {}",
        listing.sentence()
    );

    // The setting is the switch: `ai.audit = false` is the same answer.
    let mut settings = Settings::default();
    settings
        .set("ai.audit", "false")
        .expect("the setting is accepted");
    let off = AuditWriter::from_settings(path.clone(), &settings);
    assert!(!off.is_enabled(), "the switch is read out of the settings");
    off.append(&record("nothing")).expect("nothing");
    assert!(!path.exists(), "still no file");
    drop(dir);
}

/// **The listing names the decisions** — the reader gives the records back,
/// with their decisions.
#[test]
fn the_listing_names_the_decisions() {
    let (dir, writer) = writer(true);

    for (summary, decision) in [
        ("the first tool", Decision::Allowed),
        ("the second tool", Decision::Asked),
        ("the third tool", Decision::AllowedAfterApproval),
        ("the fourth tool", Decision::Refused),
    ] {
        writer
            .append(&AuditRecord::new(
                "2026-10-22T09:15:00Z",
                "default",
                "send_input",
                summary,
                decision,
            ))
            .expect("written");
    }

    let listing = audit::read(writer.path(), true);
    assert_eq!(listing.records().len(), 4, "four records");
    let decisions: Vec<&str> = listing
        .records()
        .iter()
        .map(|record| record.decision.as_str())
        .collect();
    assert_eq!(
        decisions,
        vec!["allowed", "asked", "allowed after approval", "refused"],
        "the four decisions, in the order they were made"
    );
    assert!(
        listing.sentence().contains("4"),
        "the sentence counts them: {}",
        listing.sentence()
    );
    drop(dir);
}

/// **The decision vocabulary is named** — a word that is not one of them is
/// refused, not stored as a free word.
#[test]
fn a_decision_that_is_not_one_of_the_words_is_refused() {
    assert_eq!(Decision::ALL.len(), 5, "five decisions");
    for word in Decision::ALL {
        assert!(Decision::parse(word).is_some(), "{word} is a decision");
    }
    for word in ["maybe", "ALLOWED", "allow", "", "allowed after  approval"] {
        assert!(Decision::parse(word).is_none(), "{word} is not a decision");
    }

    // And a line of the log that carries such a word is **not** a record.
    let (dir, writer) = writer(true);
    std::fs::write(
        writer.path(),
        "{\"time\":\"2026-10-22T09:15:00Z\",\"profile\":\"default\",\"tool\":\"x\",\
         \"summary\":\"y\",\"decision\":\"maybe\"}\n",
    )
    .expect("the line is written");
    let listing = audit::read(writer.path(), true);
    assert!(
        listing.records().is_empty(),
        "a line with an unknown decision is not a record"
    );
    assert!(
        listing.sentence().contains("could not be read"),
        "and the sentence says so: {}",
        listing.sentence()
    );
    drop(dir);
}

/// **A missing file is not an empty log** — the reader says there is no
/// record yet, which is not the same as "the audit is off".
#[test]
fn a_missing_file_says_that_no_decision_was_recorded() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("there-is-no-audit.jsonl");

    let listing = audit::read(&path, true);
    assert_eq!(listing, AuditListing::Missing);
    assert!(
        listing.sentence().contains("no decision"),
        "the sentence says what is missing: {}",
        listing.sentence()
    );
    assert!(listing.is_empty(), "and there is no record");
    drop(dir);
}

/// **The file is the person's** — `0600`, and the directory is created when it
/// is not there.
#[test]
fn the_audit_file_is_owner_only() {
    let (dir, writer) = writer(true);
    writer.append(&record("a decision")).expect("written");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(writer.path())
            .expect("the file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the file is owner-only: {mode:o}");
    }
    drop(dir);
}

/// **The writer reads no clock** — the time is an argument.
///
/// The check is on the **source** and not on the behaviour: a writer that
/// read the clock would answer a different time every run, and only the
/// source says so.
#[test]
fn the_writer_reads_no_clock() {
    let source = include_str!("../src/audit.rs");
    for shape in ["SystemTime", "Instant", "std::time::", "now()"] {
        assert!(
            !source.contains(shape),
            "the audit module holds no clock: {shape}"
        );
    }
}

/// **The timestamp is RFC 3339** and it is a pure function of a number.
#[test]
fn the_timestamp_is_rfc3339_and_pure() {
    assert_eq!(audit::rfc3339(0), "1970-01-01T00:00:00Z");
    assert_eq!(audit::rfc3339(1_000_000_000), "2001-09-09T01:46:40Z");
    assert_eq!(
        audit::rfc3339(1_767_225_600),
        "2026-01-01T00:00:00Z",
        "the same second gives the same string"
    );
}

/// **A summary that is the content is refused** — and the refusal is loud.
#[test]
fn a_summary_that_is_the_content_is_refused() {
    let (dir, writer) = writer(true);

    let long = "x".repeat(MAX_SUMMARY_BYTES + 1);
    let error = writer
        .append(&record(&long))
        .expect_err("a summary that long is the content");
    let sentence = error.to_string();
    assert!(
        sentence.contains("200") && sentence.contains("the content"),
        "the refusal says why and names the bound: {sentence}"
    );

    let with_a_break = writer.append(&record("one\ntwo"));
    assert!(
        with_a_break.is_err(),
        "a summary with a line break is refused"
    );

    assert!(
        !writer.path().exists(),
        "a refused record leaves no file behind"
    );
    drop(dir);
}

/// **The record carries no field for the content**.
#[test]
fn the_record_carries_the_five_facts_and_nothing_else() {
    let record = record("a short summary");
    let json = serde_json::to_string(&record).expect("the record is JSON");
    for field in ["time", "profile", "tool", "summary", "decision"] {
        assert!(json.contains(field), "the record carries {field}: {json}");
    }
    // The five fields, and no sixth.
    let value: serde_json::Value = serde_json::from_str(&json).expect("JSON");
    let object = value.as_object().expect("an object");
    assert_eq!(object.len(), 5, "five fields: {json}");
}

/// **The reader is the one the CLI will use** — the path is the one the
/// settings and the paths agree on.
#[test]
fn the_reading_is_through_the_writers_own_listing() {
    let (dir, writer) = writer(true);
    writer.append(&record("a decision")).expect("written");

    let listing = writer.listing();
    assert_eq!(listing.records().len(), 1);
    assert_eq!(listing.records()[0].summary, "a decision");
    drop(dir);
}

/// **The path of the writer is the path it was given** — a writer that
/// decided its own path would be a writer whose file nobody could find.
#[test]
fn the_writers_path_is_the_path_it_was_given() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path: PathBuf = dir.path().join("decisions.jsonl");
    let writer = AuditWriter::new(path.clone(), true);
    assert_eq!(writer.path(), path);
    drop(dir);
}

/// **The suggestion panel's decisions are written like the gate's** — the
/// same record type, the same file, the same fields, and the **tool** field
/// is what says where the decision came from (`palette:<action>`).
///
/// The three words of the panel are `allowed`, `refused` and `dismissed` —
/// the panel that was **closed without an answer** is a decision not to run,
/// and it is a decision the log has to show.
#[test]
fn the_panels_decisions_are_written_in_the_gates_own_format() {
    let (dir, writer) = writer(true);
    let path = writer.path().to_path_buf();

    for decision in [Decision::Allowed, Decision::Refused, Decision::Dismissed] {
        writer
            .append(&audit::panel_record(
                "2026-11-15T10:00:00Z",
                "default",
                "suggest-command",
                22,
                Some(42),
                decision,
            ))
            .expect("the record is written");
    }

    let listing = writer.listing();
    assert_eq!(listing.records().len(), 3, "three decisions, three lines");
    let words: Vec<&str> = listing
        .records()
        .iter()
        .map(|record| record.decision.as_str())
        .collect();
    assert_eq!(words, ["allowed", "refused", "dismissed"]);
    for record in listing.records() {
        assert_eq!(record.tool, "palette:suggest-command");
        assert_eq!(record.summary, "session 42, 22 bytes");
        assert_eq!(record.profile, "default");
    }
    // The **content** is not in the file: the marker of the command the model
    // proposed is absent from the file's bytes.
    assert!(
        !bytes(&path)
            .windows(MARKER.len())
            .any(|w| w == MARKER.as_bytes()),
        "the log holds the decision and not the content"
    );
    drop(dir);
}

/// **The panel's record refuses the content too** — a summary that carries
/// the command is refused by the writer, and the file is not touched.
#[test]
fn the_panels_record_is_refused_when_it_would_carry_the_content() {
    let (dir, writer) = writer(true);
    let path = writer.path().to_path_buf();
    let record = audit::panel_record(
        "2026-11-15T10:00:00Z",
        "default",
        "suggest-command",
        22,
        Some(42),
        Decision::Allowed,
    );
    // The panel's own record is short — and the writer refuses a summary that
    // is long enough to be the content, whatever made it.
    let long = AuditRecord::new(
        record.time.clone(),
        record.profile.clone(),
        record.tool.clone(),
        "x".repeat(MAX_SUMMARY_BYTES + 1),
        Decision::Allowed,
    );
    assert!(writer.append(&long).is_err(), "the long summary is refused");
    assert!(bytes(&path).is_empty(), "and the file is not touched");
    drop(dir);
}
