//! The **host-key audit log** — the record of a changed key the program
//! accepted without asking.
//!
//! ## What the setting promises
//!
//! `ssh.host_key_changed = "accept-and-log"` accepts the new key, connects, and
//! writes the change to the log — **and shows nothing**. So the log is the
//! **only** record, and a change that could not be written down is a change
//! that must not be accepted.

use emuterra_session::host_key_audit::{accept_changed_key, ChangedKeyPolicy, HostKeyAuditWriter};

/// The writer, over a file in a temporary directory.
fn a_writer(dir: &std::path::Path) -> HostKeyAuditWriter {
    HostKeyAuditWriter::new(dir.join("host-key-audit.jsonl"))
}

/// The **ask** policy never accepts and never writes.
#[test]
fn the_ask_policy_never_accepts_and_never_writes() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = a_writer(dir.path());
    assert!(
        !accept_changed_key(
            ChangedKeyPolicy::Ask,
            &everyone(),
            &writer,
            "web-1",
            22,
            "SHA256:old",
            "SHA256:new"
        ),
        "the ask policy accepted a changed key on its own"
    );
    assert!(
        !writer.path().exists(),
        "the ask policy wrote to the audit log"
    );
}

/// The **accept and log** policy accepts **and** writes: the host, both
/// fingerprints and the time.
#[test]
fn the_accept_policy_writes_the_host_and_both_fingerprints() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = a_writer(dir.path());
    assert!(
        accept_changed_key(
            ChangedKeyPolicy::AcceptAndLog,
            &everyone(),
            &writer,
            "web-1",
            2222,
            "SHA256:old",
            "SHA256:new"
        ),
        "the accept policy did not accept the changed key"
    );
    let text = std::fs::read_to_string(writer.path()).expect("the log is there");
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 1, "the log holds {} lines", lines.len());
    let line = lines[0];
    assert!(
        line.contains("web-1"),
        "the log does not name the host: {line}"
    );
    assert!(
        line.contains("2222"),
        "the log does not name the port: {line}"
    );
    assert!(
        line.contains("SHA256:old") && line.contains("SHA256:new"),
        "the log does not hold both fingerprints: {line}"
    );
    assert!(
        line.contains("accept-and-log"),
        "the log does not name the decision: {line}"
    );
    // The **time**: an RFC 3339 stamp in its own field.
    assert!(
        line.contains("\"time\":\"") && line.contains('T') && line.contains('Z'),
        "the log has no RFC 3339 time: {line}"
    );
}

/// The log is **append-only**: a second change is a second line, and the first
/// one is still there.
#[test]
fn the_log_is_append_only() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = a_writer(dir.path());
    for host in ["web-1", "web-2"] {
        assert!(accept_changed_key(
            ChangedKeyPolicy::AcceptAndLog,
            &everyone(),
            &writer,
            host,
            22,
            "SHA256:old",
            "SHA256:new"
        ));
    }
    let text = std::fs::read_to_string(writer.path()).expect("the log is there");
    assert_eq!(
        text.lines().filter(|line| !line.trim().is_empty()).count(),
        2,
        "the log did not keep both records"
    );
    assert!(text.contains("web-1") && text.contains("web-2"));
}

/// A change that **cannot** be written is **not** accepted: "accept and log"
/// is a promise of both halves, and a change nobody can read is a change that
/// happened in silence.
#[test]
fn a_change_that_cannot_be_written_is_not_accepted() {
    let dir = tempfile::tempdir().expect("a temp dir");
    // A **directory** where the file should be: the open cannot succeed.
    let path = dir.path().join("host-key-audit.jsonl");
    std::fs::create_dir_all(&path).expect("the path is a directory");
    let writer = HostKeyAuditWriter::new(path);
    assert!(
        !accept_changed_key(
            ChangedKeyPolicy::AcceptAndLog,
            &everyone(),
            &writer,
            "web-1",
            22,
            "SHA256:old",
            "SHA256:new"
        ),
        "a change that could not be written was accepted anyway"
    );
}

/// The **schema's** default is *ask*, and an unknown value is the safe one.
#[test]
fn the_default_is_ask_and_an_unknown_value_is_ask_too() {
    let spec = emuterra_session::defaults::spec_for("ssh.host_key_changed")
        .expect("the key is in the schema");
    assert_eq!(spec.default, "ask");
    assert_eq!(
        spec.allowed,
        Some(&["ask", "accept-and-log"][..]),
        "the schema's own list of the answers"
    );
    assert_eq!(ChangedKeyPolicy::parse(spec.default), ChangedKeyPolicy::Ask);
    assert_eq!(
        ChangedKeyPolicy::parse("accept-and-log"),
        ChangedKeyPolicy::AcceptAndLog
    );
    assert_eq!(ChangedKeyPolicy::parse("yes"), ChangedKeyPolicy::Ask);
}

fn everyone() -> Vec<String> {
    vec!["web-1".to_string(), "web-2".to_string()]
}

/// `accept-and-log` is an opt-in **per host**. A host that is not in
/// `ssh.accept_and_log_hosts` is asked about, whatever the policy says, and
/// nothing is written to the log.
#[test]
fn accept_and_log_needs_the_host_to_be_opted_in() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = a_writer(dir.path());
    assert!(
        !accept_changed_key(
            ChangedKeyPolicy::AcceptAndLog,
            &[],
            &writer,
            "web-1",
            22,
            "SHA256:old",
            "SHA256:new"
        ),
        "an empty opt-in list accepted a changed key"
    );
    assert!(
        !accept_changed_key(
            ChangedKeyPolicy::AcceptAndLog,
            &["db-1".to_string()],
            &writer,
            "web-1",
            22,
            "SHA256:old",
            "SHA256:new"
        ),
        "a host that is not listed was accepted"
    );
    assert!(!writer.path().exists(), "a refusal wrote to the log");
}

#[test]
fn the_opt_in_list_parses_commas_and_spaces_and_matches_case_blind() {
    use emuterra_session::host_key_audit::{host_is_opted_in, parse_opt_in_hosts};
    let hosts = parse_opt_in_hosts("Web-1, db-1  lab.example.com,,");
    assert_eq!(hosts, ["Web-1", "db-1", "lab.example.com"]);
    assert!(host_is_opted_in(&hosts, "web-1"));
    assert!(host_is_opted_in(&hosts, "LAB.example.com"));
    assert!(
        !host_is_opted_in(&hosts, "web-10"),
        "exact names only, no globs"
    );
    assert!(!host_is_opted_in(&hosts, "*"));
}
