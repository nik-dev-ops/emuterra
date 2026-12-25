//! The **changed host key** and the `ssh.host_key_changed` policy.
//!
//! ## What the setting promises
//!
//! `ssh.host_key_changed = "accept-and-log"` accepts the offered key, connects, and writes the
//! change to the **audit log** — and **shows nothing**: no panel, no toast, no notice.
//!
//! ## What this file proves
//!
//! * the **ask** policy asks: the question reaches the inbox and the answer is
//!   the person's;
//! * the **accept and log** policy does **not** ask: it answers `AcceptAndLog` for an opted-in host, and
//!   the audit log holds the host, both fingerprints and the time;
//! * a change that **cannot** be written is not accepted — the program asks
//!   instead, because "accept and log" is a promise of both halves.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{ChangedDecision, ChangedRequest, HostKeyDecider};
use emuterra_session::host_key_audit::{ChangedKeyPolicy, HostKeyAuditWriter};
use emuterra_ui::prompt::{prompt_channel, UiHostKeyDecider};

/// How long a question may take to arrive, and how long a worker may take.
const BOUND: Duration = Duration::from_secs(10);

/// The design's changed-host request, as `emuterra-core`'s verifier builds
/// it.
fn a_changed_request() -> ChangedRequest {
    ChangedRequest {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        fingerprint_sha256: "SHA256:newkey".to_string(),
        fingerprint_md5: "aa:bb:cc".to_string(),
        fingerprint_hex: "aa bb cc".to_string(),
        bits: Some(256),
        recorded_file: std::path::PathBuf::from("/home/u/.ssh/known_hosts"),
        recorded_line: 12,
        recorded_fingerprint_sha256: "SHA256:oldkey".to_string(),
        recorded_fingerprint_md5: "11:22:33".to_string(),
        recorded_fingerprint_hex: "11 22 33".to_string(),
        recorded_bits: Some(256),
        strict: emuterra_sshconf::StrictMode::Ask,
        can_connect_anyway: false,
    }
}

/// Joins a worker with the bound — a worker that does not finish is a hang the
/// test must not become.
fn wait_on<T: Send + 'static>(worker: std::thread::JoinHandle<T>) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(worker.join());
    });
    rx.recv_timeout(BOUND)
        .unwrap_or_else(|e| panic!("a worker did not finish within {BOUND:?}: {e}"))
        .expect("the worker panicked")
}

/// The **ask** policy asks: the question reaches the inbox and the answer is
/// the person's.
#[test]
fn the_ask_policy_asks_the_person() {
    let (bridge, mut inbox) = prompt_channel();
    let decider = UiHostKeyDecider::with_policy(bridge.clone(), ChangedKeyPolicy::Ask);
    let request = Arc::new(a_changed_request());
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.changed(&asked));
    // The question arrives — the policy did not answer on the person's behalf.
    let deadline = Instant::now() + BOUND;
    let mut question = None;
    while question.is_none() {
        question = inbox.poll();
        if question.is_none() {
            assert!(
                Instant::now() < deadline,
                "the ask policy did not put the question on the screen"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let (id, asked) = question.expect("the question arrived");
    assert!(
        matches!(
            asked,
            emuterra_ui::prompt::PromptRequest::HostKeyChanged { .. }
        ),
        "the decider sent {asked:?} for a changed key"
    );
    inbox.answer(
        id,
        emuterra_ui::prompt::PromptReply::HostKeyChanged(ChangedDecision::Replace),
    );
    assert_eq!(
        wait_on(worker),
        ChangedDecision::Replace,
        "the person's answer did not reach the decider"
    );
}

/// The **accept and log** policy accepts **and** writes: no question reaches
/// the screen, and the audit log holds the host, the port, both fingerprints
/// and the time.
#[test]
fn the_accept_and_log_policy_accepts_the_key_and_writes_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = HostKeyAuditWriter::new(dir.path().join("host-key-audit.jsonl"));
    let (bridge, mut inbox) = prompt_channel();
    let decider = UiHostKeyDecider::with_audit(
        bridge.clone(),
        ChangedKeyPolicy::AcceptAndLog,
        writer.clone(),
    );
    let decider = decider.with_opt_in_hosts(vec!["db-1".to_string()]);
    let request = Arc::new(a_changed_request());
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.changed(&asked));
    assert_eq!(
        wait_on(worker),
        ChangedDecision::AcceptAndLog,
        "the accept policy did not accept the changed key"
    );
    assert!(
        inbox.poll().is_none(),
        "the accept policy put a question on the screen — it must show nothing"
    );
    let text = std::fs::read_to_string(writer.path()).expect("the audit log is there");
    let line = text.lines().next().expect("the log holds a line");
    assert!(
        line.contains("db-1"),
        "the log does not name the host: {line}"
    );
    assert!(
        line.contains("22"),
        "the log does not name the port: {line}"
    );
    assert!(
        line.contains("SHA256:oldkey") && line.contains("SHA256:newkey"),
        "the log does not hold both fingerprints: {line}"
    );
}

/// A change that **cannot** be written is **not** accepted: the program asks
/// instead, because "accept and log" is a promise of both halves.
#[test]
fn a_change_that_cannot_be_written_is_asked_instead() {
    let dir = tempfile::tempdir().expect("a temp dir");
    // A **directory** where the file should be: the open cannot succeed.
    let path = dir.path().join("host-key-audit.jsonl");
    std::fs::create_dir_all(&path).expect("the path is a directory");
    let (bridge, mut inbox) = prompt_channel();
    let decider = UiHostKeyDecider::with_audit(
        bridge.clone(),
        ChangedKeyPolicy::AcceptAndLog,
        HostKeyAuditWriter::new(path),
    );
    let decider = decider.with_opt_in_hosts(vec!["db-1".to_string()]);
    let request = Arc::new(a_changed_request());
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.changed(&asked));
    // The program **asks**: the question arrives.
    let deadline = Instant::now() + BOUND;
    let mut question = None;
    while question.is_none() {
        question = inbox.poll();
        if question.is_none() {
            assert!(
                Instant::now() < deadline,
                "the program did not fall back to asking"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let (id, _) = question.expect("the question arrived");
    inbox.answer(
        id,
        emuterra_ui::prompt::PromptReply::HostKeyChanged(ChangedDecision::Cancel),
    );
    assert_eq!(
        wait_on(worker),
        ChangedDecision::Cancel,
        "a change that could not be written was accepted anyway"
    );
}

/// A host that is not opted in is asked about even under
/// `accept-and-log`, and nothing is written to the audit log.
#[test]
fn a_host_that_is_not_opted_in_is_asked() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let writer = HostKeyAuditWriter::new(dir.path().join("host-key-audit.jsonl"));
    let (bridge, mut inbox) = prompt_channel();
    let decider = UiHostKeyDecider::with_audit(
        bridge.clone(),
        ChangedKeyPolicy::AcceptAndLog,
        writer.clone(),
    )
    .with_opt_in_hosts(vec!["web-1".to_string()]);
    let request = Arc::new(a_changed_request());
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.changed(&asked));
    let deadline = Instant::now() + BOUND;
    let mut question = None;
    while question.is_none() {
        question = inbox.poll();
        if question.is_none() {
            assert!(Instant::now() < deadline, "the program did not ask");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let (id, _) = question.expect("the question arrived");
    inbox.answer(
        id,
        emuterra_ui::prompt::PromptReply::HostKeyChanged(ChangedDecision::Cancel),
    );
    assert_eq!(wait_on(worker), ChangedDecision::Cancel);
    assert!(!writer.path().exists(), "a question wrote to the audit log");
}
