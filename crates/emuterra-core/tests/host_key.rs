//! The design's table, cell by cell.
//!
//! | Store | `yes` | `ask` | `accept-new` | `no` |
//! |---|---|---|---|---|
//! | **Match** | pass | pass | pass | pass |
//! | **Unknown** | refuse, no dialog | the decider | accept + store | accept + store |
//! | **Changed** | decider: Replace or refuse | decider | decider | decider: **+ Connect anyway** |
//! | **Revoked** | refuse | refuse | refuse | refuse |
//!
//! The store is the **committed fixture** `every_line_kind` — a file with comments,
//! a blank line, a comma list, a bracket port, a `@revoked` line, a
//! `@cert-authority` line, a marker nobody implements and a line that is not an
//! entry — copied into a temporary directory, because several cells write and the
//! fixture must not be one of them. So every assertion below is made against a
//! store that a real user could have.
//!
//! The decider is scripted and **records what it was asked**, which is the only way
//! to test "without asking": an assertion that the connect succeeded does not say
//! whether a dialog was popped up first.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, KnownHostsVerifier, RefusalReason, UnknownDecision,
    UnknownRequest,
};
use emuterra_sshconf::{parse, resolve, ResolvedHost, StrictMode};
use emuterra_sshcore::{
    Certificate, HostKeyContext, HostKeyEntry, HostKeyRejection, HostKeyVerifier, PublicKey,
};

use emuterra_sshcore::AlgorithmProfile;

use crate::support::certificates::Authority;

/// The host each cell connects to. The config's `HostName` is never used: the
/// verifier searches for the name **it is given at verify time**, which is the
/// address russh actually dialled.
const HOST: &str = "test.invalid";

/// Key A — what `host.example.com` and `changed.example.com` are recorded with, and
/// what a "match" is offered.
const KEY_A: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFdAQWWMqKSDWQzdvJgnmNMsMntDyYLXKHT2uiV2PYxS";
/// Key B — the "changed" offer.
const KEY_B: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILnY7NvhOb/5Hwhng2FyYiAgAynPvCLJjzxLJ9woIBz7";
/// Key C — the key on the `@revoked` line, and therefore also the revoked offer.
const KEY_C: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILneNPr4tuFwt5yaXEZe7S/2gGBbsxU3QNA2IDDabVLP";

/// Port 2222: not 22, so every line that gets written is `[host]:port` and a
/// forgotten bracket shows up immediately.
const PORT: u16 = 2222;

/// The three hosts the fixture records, one per row that needs a record.
///
/// They are **not** `HOST`: `known_hosts` is keyed by the name that was connected
/// to, and the fixture holds the names of the case it was built for. A cell that
/// verified `test.invalid` would be testing the Unknown row four times over.
const MATCHED_HOST: &str = "host.example.com";
/// Recorded with KEY_A; offering KEY_B is the design's "known and does not
/// match".
const CHANGED_HOST: &str = "changed.example.com";
/// Recorded on an `@revoked` line with KEY_C.
const REVOKED_HOST: &str = "revoked.example.com";
/// The fixture writes these three without brackets, so they are port 22.
const FIXTURE_PORT: u16 = 22;

fn key(openssh: &str) -> HostKeyEntry {
    HostKeyEntry::new(PublicKey::from_openssh(openssh).expect("the fixture keys parse"))
}

fn key_a() -> HostKeyEntry {
    key(KEY_A)
}
fn key_b() -> HostKeyEntry {
    key(KEY_B)
}
fn key_c() -> HostKeyEntry {
    key(KEY_C)
}

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("emuterra-hk-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a temporary directory");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A copy of the committed fixture, so a test may write it.
fn known_hosts_copy(dir: &TempDir) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("known_hosts")
        .join("every_line_kind");
    let target = dir.path("known_hosts");
    fs::copy(&source, &target).expect("the fixture is copied");
    target
}

/// The config as a string, with `\` turned into `/` for the path.
///
/// The separator is a config **value**, and a value written with Windows
/// separators is one more thing a lexer has to survive for no reason: Windows
/// accepts `/` in a path, so the test writes the form that is correct on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// One path, spelled the way **both** sides spell it.
///
/// The verifier quotes the path as the config named it (`C:/...` on Windows, because
/// that is what a config file says), while `Path::display` prints the platform's
/// separator (`C:\\...`). Comparing the two without this helper fails on Windows only,
/// which is the worst place for a test to be platform-specific.
fn shown(path: &Path) -> String {
    config_value(path)
}

/// The refusal sentence with its separators flattened, so a path inside it can be
/// compared with [`shown`].
fn detail_with_forward_slashes(detail: &str) -> String {
    detail.replace('\\', "/")
}

/// The `ResolvedHost` the verifier is built from: one host block, with whatever
/// policy the cell needs.
fn resolved(known_hosts: &Path, strict: Option<&str>, hashed: bool) -> ResolvedHost {
    let mut src = format!(
        "Host test\n    HostName {HOST}\n    Port {PORT}\n    User tester\n    \
         UserKnownHostsFile {}\n",
        config_value(known_hosts)
    );
    if let Some(strict) = strict {
        src.push_str(&format!("    StrictHostKeyChecking {strict}\n"));
    }
    if hashed {
        src.push_str("    HashKnownHosts yes\n");
    }
    resolve(&parse(&src, Path::new("config")), "test")
}

/// What the decider was asked. The requests are kept whole so a test can assert
/// what a dialog **would have shown**.
#[derive(Clone, Debug)]
enum Ask {
    Unknown(UnknownRequest),
    Changed(ChangedRequest),
}

/// A decider that answers what the test tells it to and remembers what it was asked.
struct ScriptedDecider {
    unknown: UnknownDecision,
    changed: ChangedDecision,
    asked: Mutex<Vec<Ask>>,
}

impl ScriptedDecider {
    fn new(unknown: UnknownDecision, changed: ChangedDecision) -> Arc<Self> {
        Arc::new(Self {
            unknown,
            changed,
            asked: Mutex::new(Vec::new()),
        })
    }

    /// Both answers are the refusing one, so a cell that is not about the decision
    /// cannot pass by accident on a permissive decider.
    fn cancelling() -> Arc<Self> {
        Self::new(UnknownDecision::Cancel, ChangedDecision::Cancel)
    }

    fn asked(&self) -> Vec<Ask> {
        self.asked.lock().expect("the decider's own lock").clone()
    }

    fn count(&self) -> usize {
        self.asked().len()
    }
}

impl emuterra_core::host_key::HostKeyDecider for ScriptedDecider {
    fn unknown(&self, request: &UnknownRequest) -> UnknownDecision {
        self.asked
            .lock()
            .expect("the decider's own lock")
            .push(Ask::Unknown(request.clone()));
        self.unknown
    }

    fn changed(&self, request: &ChangedRequest) -> ChangedDecision {
        self.asked
            .lock()
            .expect("the decider's own lock")
            .push(Ask::Changed(request.clone()));
        self.changed
    }
}

/// The decision a `verify` reached. `verify` returns a future because `sshcore`
/// hands it to russh during the key exchange; nothing here is async, so this runs
/// it on a current-thread runtime rather than pulling a test-only sync wrapper into
/// the crate.
fn decide(
    verifier: &KnownHostsVerifier,
    host: &str,
    port: u16,
    key: &HostKeyEntry,
) -> Result<(), HostKeyRejection> {
    let context = HostKeyContext {
        host,
        port,
        profile: AlgorithmProfile::Modern,
    };
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a current-thread runtime")
        .block_on(verifier.verify(context, key))
}

/// `verify` against `HOST`:`PORT` — the cell's host and the key the cell offers.
fn decide_here(verifier: &KnownHostsVerifier, key: &HostKeyEntry) -> Result<(), HostKeyRejection> {
    decide(verifier, HOST, PORT, key)
}

/// The store as `verify` left it, read back from disk.
fn reread(path: &Path) -> emuterra_core::known_hosts::KnownHosts {
    emuterra_core::known_hosts::KnownHosts::load(std::slice::from_ref(&path.to_path_buf()))
        .expect("the store is readable")
}

/// A line in the store, for "was anything written" assertions.
fn has_entry_for(
    store: &emuterra_core::known_hosts::KnownHosts,
    host: &str,
    port: u16,
    key: &HostKeyEntry,
) -> bool {
    matches!(
        store.lookup(host, port, key),
        emuterra_core::known_hosts::Lookup::Match { .. }
    )
}

/// The design's first row, under every policy, with a decider that is never
/// asked.
#[test]
fn a_known_key_passes_under_every_policy_without_asking() {
    let dir = TempDir::new("match");
    let store = known_hosts_copy(&dir);
    for strict in [
        None,
        Some("ask"),
        Some("yes"),
        Some("accept-new"),
        Some("no"),
    ] {
        let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, strict, false), true, decider.clone());
        assert_eq!(
            decide(&verifier, MATCHED_HOST, FIXTURE_PORT, &key_a()),
            Ok(()),
            "a recorded, matching key passes under StrictHostKeyChecking {strict:?}"
        );
        assert_eq!(
            decider.count(),
            0,
            "an already trusted key passes without asking — a dialog under {strict:?} \
             would make a key people have already trusted impossible to use"
        );
        assert!(
            !verifier.accepted_new_key(),
            "a key that was already recorded and matched is not a newly accepted one \
             "
        );
    }
}

/// The design's third row under `yes`: refuse, and do not ask.
#[test]
fn under_yes_an_unknown_host_is_refused_without_asking() {
    let dir = TempDir::new("yes-unknown");
    let store = known_hosts_copy(&dir);
    let before = fs::read(&store).expect("the store");
    let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("yes"), false), true, decider.clone());

    assert_eq!(
        decide_here(&verifier, &key_a()),
        Err(HostKeyRejection::Untrusted)
    );
    assert_eq!(
        decider.count(),
        0,
        "`StrictHostKeyChecking yes` exists to refuse without a dialog: a program that \
         may still ask has a `yes` that does not mean yes"
    );
    assert_eq!(
        verifier.last_refusal().map(|r| r.reason),
        Some(RefusalReason::Unknown {
            host: HOST.to_string(),
            port: PORT
        })
    );
    assert_eq!(
        fs::read(&store).expect("the store"),
        before,
        "a refused connect must not write to the store"
    );
}

/// The design's fourth row under `ask`: "Do not trust / Trust and remember /
/// Trust only for this session" — all three, and the third one writes nothing.
/// "Do not trust / Trust and remember / Trust only for this session" — all three,
/// and the third one writes nothing.
#[test]
fn under_ask_an_unknown_host_gets_all_three_answers() {
    let dir = TempDir::new("ask-unknown");
    let store = known_hosts_copy(&dir);

    // "Trust and remember": the line is written, and the next connect matches.
    let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Cancel);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    assert_eq!(decide_here(&verifier, &key_a()), Ok(()));
    let written = fs::read_to_string(&store).expect("the store");
    assert!(
        written.contains(&format!("[{HOST}]:{PORT} {KEY_A}")),
        "\"Trust and remember\" must append `[host]:port` for a non-default port: \
         {written}"
    );
    assert!(
        has_entry_for(&reread(&store), HOST, PORT, &key_a()),
        "what was appended must be what the next connect reads"
    );

    // "Trust only for this session": connects, writes nothing.
    let dir = TempDir::new("ask-once");
    let store = known_hosts_copy(&dir);
    let before = fs::read(&store).expect("the store");
    let decider = ScriptedDecider::new(UnknownDecision::ConnectOnce, ChangedDecision::Cancel);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    assert_eq!(decide_here(&verifier, &key_a()), Ok(()));
    assert_eq!(
        fs::read(&store).expect("the store"),
        before,
        "\"Trust only for this session\" is the answer that writes nothing, and a \
         difference in the file is the only way to tell it from the first one"
    );

    // "Do not trust": refuses.
    let dir = TempDir::new("ask-cancel");
    let store = known_hosts_copy(&dir);
    let decider = ScriptedDecider::cancelling();
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    assert_eq!(
        decide_here(&verifier, &key_a()),
        Err(HostKeyRejection::Untrusted)
    );
}

/// The dialog's fields, for the one case where the answer is a decision about a
/// key nobody has recorded: the design names them, and a dialog missing one is a
/// dialog about a different host.
#[test]
fn the_unknown_request_carries_what_the_dialog_has_to_show() {
    let dir = TempDir::new("request");
    let store = known_hosts_copy(&dir);
    let decider = ScriptedDecider::new(UnknownDecision::ConnectOnce, ChangedDecision::Cancel);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    decide_here(&verifier, &key_a()).expect("connect once connects");

    let asked = decider.asked();
    let Ask::Unknown(request) = &asked[0] else {
        panic!("the unknown branch was asked, not the changed one: {asked:?}");
    };
    assert_eq!(request.host, HOST);
    assert_eq!(request.port, PORT);
    assert_eq!(request.algorithm, "ssh-ed25519");
    assert_eq!(request.fingerprint_sha256, key_a().fingerprint_sha256);
    assert!(
        request.fingerprint_md5.len() == 47 && request.fingerprint_md5.contains(':'),
        "the MD5 colon form is shown beside the SHA256 one: {}",
        request.fingerprint_md5
    );
    assert_eq!(request.strict, StrictMode::Ask);
    assert!(request.can_store, "this profile has a writable file");
}

/// `accept-new` and `no` both accept a host nobody has recorded without asking;
/// `accept-new` stores it because its name says so, and `no` stores it with a
/// warning in the log.
#[test]
fn accept_new_and_no_both_accept_an_unknown_host_without_asking() {
    for strict in ["accept-new", "no"] {
        let dir = TempDir::new("auto-unknown");
        let store = known_hosts_copy(&dir);
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::Replace);
        let verifier = KnownHostsVerifier::new(
            &resolved(&store, Some(strict), false),
            true,
            decider.clone(),
        );
        assert_eq!(
            decide_here(&verifier, &key_a()),
            Ok(()),
            "an unknown host is accepted under StrictHostKeyChecking {strict}"
        );
        assert_eq!(
            decider.count(),
            0,
            "{strict} exists so that a known-good host does not have to be confirmed \
             every time; a dialog here would make the policy meaningless"
        );
        assert!(
            has_entry_for(&reread(&store), HOST, PORT, &key_a()),
            "the accepted key must be written, or the next connect asks the same question \
             again ({strict})"
        );
        assert!(
            verifier.accepted_new_key(),
            "the key was new to the store ({strict})"
        );
    }
}

/// The design's second row: a recorded key that the server did not offer is
/// **blocked**, and only "Replace the key" gets past it under the three strict
/// policies.
#[test]
fn a_changed_key_is_refused_without_asking_under_yes_and_accept_new() {
    for strict in ["yes", "accept-new"] {
        let dir = TempDir::new("changed-strict");
        let store = known_hosts_copy(&dir);
        let before = fs::read(&store).expect("the store");
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::Replace);
        let verifier = KnownHostsVerifier::new(
            &resolved(&store, Some(strict), false),
            true,
            decider.clone(),
        );
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Err(HostKeyRejection::Changed),
            "a changed key is refused under {strict}, as OpenSSH does"
        );
        assert_eq!(decider.count(), 0, "no dialog under {strict}");
        assert_eq!(
            fs::read(&store).expect("the store"),
            before,
            "file untouched"
        );
    }
}

/// The design's second row under `ask`: blocked, and "Replace the key" gets
/// past it.
#[test]
fn a_changed_key_is_blocked_and_replace_is_honoured_under_ask() {
    {
        let strict = "ask";
        let dir = TempDir::new("changed-block");
        let store = known_hosts_copy(&dir);

        // Cancelled: refused, and the recorded line is untouched.
        let decider = ScriptedDecider::cancelling();
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, Some(strict), false), true, decider);
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Err(HostKeyRejection::Changed),
            "a changed key blocks, and \"refused\" is the default \
             under {strict}"
        );

        // Replace: that one line, and nothing else, is rewritten.
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::Replace);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, Some(strict), false), true, decider);
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Ok(()),
            "\"Replace the key\" is the answer the dialog offers first, under {strict}"
        );
        let store_after = reread(&store);
        assert!(
            has_entry_for(&store_after, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            "the offered key must now be the recorded one ({strict})"
        );
        let text = fs::read_to_string(&store).expect("the store");
        assert!(
            text.lines().any(|l| l.starts_with("# replaced ")
                && l.contains("(changed host key)")
                && l.contains(CHANGED_HOST)),
            "the old line stays as a dated comment ({strict})"
        );
        assert!(
            !HostKeyVerifier::unconfirmed_key_change(&verifier),
            "an explicit Replace is a confirmed key: secrets may be sent ({strict})"
        );
    }
}

/// `accept-and-log` connects but never makes the key trusted, writes
/// nothing, and blocks password / keyboard-interactive authentication.
#[test]
fn accept_and_log_connects_without_trusting_and_blocks_secret_auth() {
    for strict in ["ask", "no"] {
        let dir = TempDir::new("accept-and-log");
        let store = known_hosts_copy(&dir);
        let before = fs::read(&store).expect("the store");
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::AcceptAndLog);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, Some(strict), false), true, decider);
        assert!(!HostKeyVerifier::unconfirmed_key_change(&verifier));
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Ok(()),
            "{strict}"
        );
        assert!(
            HostKeyVerifier::unconfirmed_key_change(&verifier),
            "no password or keyboard-interactive answer may go to this key ({strict})"
        );
        assert!(
            verifier.accepted_new_key(),
            "so no password is stored either"
        );
        assert_eq!(
            before,
            fs::read(&store).expect("the store"),
            "the unconfirmed key is not written into known_hosts ({strict})"
        );
    }
}

/// OpenSSH parity: the strict policies refuse even `AcceptAndLog`.
#[test]
fn accept_and_log_is_refused_under_the_strict_policies() {
    for strict in ["yes", "accept-new"] {
        let dir = TempDir::new("accept-and-log-strict");
        let store = known_hosts_copy(&dir);
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::AcceptAndLog);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, Some(strict), false), true, decider);
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Err(HostKeyRejection::Changed),
            "{strict}"
        );
    }
}

/// The refusal a person reads: both fingerprints and the `file:line` of the
/// recorded one.
#[test]
fn the_changed_refusal_names_both_fingerprints_and_where_the_old_one_is() {
    let dir = TempDir::new("changed-refusal");
    let store = known_hosts_copy(&dir);
    let decider = ScriptedDecider::cancelling();
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()).expect_err("cancel refuses");

    let refusal = verifier.last_refusal().expect("a refusal is recorded");
    assert_eq!(
        refusal.reason,
        RefusalReason::Changed {
            host: CHANGED_HOST.to_string(),
            port: FIXTURE_PORT,
            fingerprint_sha256: key_b().fingerprint_sha256.clone(),
            recorded_fingerprint_sha256: key_a().fingerprint_sha256.clone(),
            file: store.clone(),
            line: 6,
        }
    );
    for wanted in [&key_a().fingerprint_sha256, &key_b().fingerprint_sha256] {
        assert!(
            refusal.detail.contains(wanted.as_str()),
            "a changed key shows the fingerprint of the old and the \
             new key\", and one of them is missing: {}",
            refusal.detail
        );
    }
    assert!(
        detail_with_forward_slashes(&refusal.detail).contains(&format!("{}:6", shown(&store))),
        "a person comparing fingerprints has to know which file and line to open: {}",
        refusal.detail
    );
}

/// The design's second row under `no`: "Connect anyway" exists here and **only**
/// here. "Connect anyway" exists here and **only** here.
#[test]
fn connect_anyway_is_offered_only_under_no_and_is_refused_elsewhere() {
    // Under `no` the button is offered, and answering it connects.
    let dir = TempDir::new("anyway-no");
    let store = known_hosts_copy(&dir);
    let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::ConnectAnyway);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("no"), false), true, decider.clone());
    assert_eq!(
        decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
        Ok(())
    );
    let asked = decider.asked();
    let Ask::Changed(request) = &asked[0] else {
        panic!("the changed branch was asked, not the unknown one: {asked:?}");
    };
    assert!(
        request.can_connect_anyway,
        "under `no` the dialogue may offer \"Connect anyway\""
    );
    assert_eq!(request.strict, StrictMode::No);
    assert_eq!(
        request.recorded_fingerprint_sha256,
        key_a().fingerprint_sha256,
        "the dialog for a changed key carries the fingerprint of the old key, which \
         is the one a person has to recognise"
    );
    assert_eq!(request.recorded_line, 6, "and where it is");
    assert!(
        has_entry_for(&reread(&store), CHANGED_HOST, FIXTURE_PORT, &key_b()),
        "a key accepted anyway is written, or every connect after it asks again"
    );

    // Everywhere else the answer is refused, even when a decider returns it.
    for strict in ["yes", "ask", "accept-new"] {
        let dir = TempDir::new("anyway-strict");
        let store = known_hosts_copy(&dir);
        let before = fs::read(&store).expect("the store");
        let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::ConnectAnyway);
        let verifier = KnownHostsVerifier::new(
            &resolved(&store, Some(strict), false),
            true,
            decider.clone(),
        );
        assert_eq!(
            decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
            Err(HostKeyRejection::Changed),
            "under {strict} a changed key is refused whatever the decider answers: a \
             button the policy forbids must not be usable by being shown"
        );
        assert_eq!(
            fs::read(&store).expect("the store"),
            before,
            "{strict} writes nothing"
        );
        if strict != "ask" {
            assert_eq!(decider.count(), 0, "{strict} does not ask");
            continue;
        }
        let Ask::Changed(request) = &decider.asked()[0] else {
            panic!("the changed branch was asked");
        };
        assert!(
            !request.can_connect_anyway,
            "under {strict} the dialogue must not be offered \"Connect anyway\" at all"
        );
    }
}

/// `@revoked` is a refusal with no override, in every policy: the line says the key
/// is withdrawn, and no `StrictHostKeyChecking` value turns that into a question.
#[test]
fn a_revoked_key_is_refused_under_every_policy_and_never_connects() {
    for strict in [
        None,
        Some("ask"),
        Some("yes"),
        Some("accept-new"),
        Some("no"),
    ] {
        let dir = TempDir::new("revoked");
        let store = known_hosts_copy(&dir);
        let before = fs::read(&store).expect("the store");
        let decider = ScriptedDecider::new(
            UnknownDecision::TrustAndSave,
            ChangedDecision::ConnectAnyway,
        );
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, strict, false), true, decider.clone());
        let refused = decide(&verifier, REVOKED_HOST, FIXTURE_PORT, &key_c());
        assert!(
            refused.is_err(),
            "a revoked key must never connect, under StrictHostKeyChecking {strict:?}"
        );
        assert_eq!(
            fs::read(&store).expect("the store"),
            before,
            "{strict:?} writes nothing"
        );
        assert_eq!(
            verifier.last_refusal().map(|r| r.reason),
            Some(RefusalReason::Revoked {
                host: REVOKED_HOST.to_string(),
                port: FIXTURE_PORT,
                fingerprint_sha256: key_c().fingerprint_sha256.clone(),
                file: store.clone(),
                line: 11,
            }),
            "the refusal must say it was a revocation and not a change of key ({strict:?}): \
             a status bar that says \"changed\" for a withdrawn key sends the person to \
             the wrong place"
        );
        assert!(
            decider.asked().is_empty(),
            "a revoked key is not a question anybody may answer ({strict:?})"
        );
    }
}

/// The design's last row: `UserKnownHostsFile /dev/null` — the profile identifies
/// nobody. `UserKnownHostsFile /dev/null` — the profile identifies nobody. It is
/// not written, and it changes the **reason** a refusal carries.
#[test]
fn a_null_device_profile_identifies_nobody_and_is_never_written() {
    let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Cancel);
    let resolved = resolved(Path::new("/dev/null"), Some("yes"), false);
    let verifier = KnownHostsVerifier::new(&resolved, true, decider.clone());

    assert!(
        verifier.store_disabled(),
        "`UserKnownHostsFile /dev/null` means known_hosts is not used for this profile"
    );
    assert_eq!(
        verifier.write_file(),
        None,
        "there is nowhere to write a key"
    );
    assert_eq!(
        decide_here(&verifier, &key_a()),
        Err(HostKeyRejection::HostIdentificationDisabled),
        "the refusal must say the profile does not identify hosts, which is the part a \
         person can act on — \"not confirmed\" is not"
    );
    assert_eq!(
        decider.count(),
        0,
        "there is nothing to confirm a key against"
    );
    assert!(
        !fs::symlink_metadata("/dev/null")
            .map(|m| m.is_file())
            .unwrap_or(false),
        "/dev/null must still not be a regular file: an atomic write publishes with \
         `rename`, which would leave one called /dev/null behind"
    );
}

/// Windows' spelling of the same device, from a config a Windows user writes. The
/// rule is a name comparison (as OpenSSH's own `_PATH_DEV_NULL` one is), so it is
/// testable on the platform that cannot run the device.
#[test]
fn the_windows_spelling_of_the_null_device_is_recognised_too() {
    let resolved = resolved(Path::new("NUL"), Some("ask"), false);
    let verifier = KnownHostsVerifier::new(&resolved, true, ScriptedDecider::cancelling());
    assert!(
        verifier.store_disabled(),
        "`UserKnownHostsFile nul` on Windows names the same device as `/dev/null`"
    );
}

/// `ssh.store_known_hosts false`: the key is accepted, and nothing is written. The
/// dialog is told, because a button that cannot do what it says is worse than a
/// sentence that says so.
#[test]
fn store_known_hosts_false_offers_no_storing_and_writes_nothing() {
    let dir = TempDir::new("nostore");
    let store = known_hosts_copy(&dir);
    let before = fs::read(&store).expect("the store");
    let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Cancel);
    let verifier = KnownHostsVerifier::new(
        &resolved(&store, Some("ask"), false),
        false,
        decider.clone(),
    );

    assert_eq!(
        decide_here(&verifier, &key_a()),
        Ok(()),
        "the key is still accepted"
    );
    assert_eq!(
        fs::read(&store).expect("the store"),
        before,
        "`ssh.store_known_hosts false` says not to write"
    );
    let Ask::Unknown(request) = &decider.asked()[0] else {
        panic!("the unknown branch was asked");
    };
    assert!(
        !request.can_store,
        "the dialog must be able to hide a button that cannot work"
    );
    assert_eq!(verifier.write_file(), None);
}

/// `HashKnownHosts yes` decides the form of the line **this client writes**, and a
/// hashed line has to match on the next connect — otherwise hashing would turn the
/// first trust into a permanent "unknown".
#[test]
fn hash_known_hosts_writes_a_hashed_line_that_the_next_connect_matches() {
    let dir = TempDir::new("hashed-write");
    let store = dir.path("known_hosts");
    fs::write(&store, "").expect("an empty store");
    let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Cancel);
    let verifier = KnownHostsVerifier::new(&resolved(&store, Some("ask"), true), true, decider);
    assert_eq!(decide_here(&verifier, &key_a()), Ok(()));

    let written = fs::read_to_string(&store).expect("the store");
    assert!(
        written.starts_with("|1|"),
        "HashKnownHosts yes must hash the host field: {written}"
    );
    assert!(
        has_entry_for(&reread(&store), HOST, PORT, &key_a()),
        "a hashed entry this crate wrote must match on the next connect: {written}"
    );
}

/// The design's rule, as a question a caller can ask: may a password be stored for
/// this session? Only when the host key was **not** already recorded.
#[test]
fn accepted_new_key_is_set_only_for_a_key_that_was_not_already_recorded() {
    // Unknown, accepted → yes.
    let dir = TempDir::new("new-yes");
    let store = known_hosts_copy(&dir);
    let verifier = KnownHostsVerifier::new(
        &resolved(&store, Some("ask"), false),
        true,
        ScriptedDecider::new(UnknownDecision::ConnectOnce, ChangedDecision::Cancel),
    );
    decide_here(&verifier, &key_a()).expect("connect once");
    assert!(
        verifier.accepted_new_key(),
        "a password is never stored when the host key was confirmed only just now"
    );

    // Unknown, refused → no.
    let dir = TempDir::new("new-no");
    let store = known_hosts_copy(&dir);
    let verifier = KnownHostsVerifier::new(
        &resolved(&store, Some("yes"), false),
        true,
        ScriptedDecider::cancelling(),
    );
    decide_here(&verifier, &key_a()).expect_err("yes refuses");
    assert!(
        !verifier.accepted_new_key(),
        "nothing was accepted, so the rule does not apply"
    );

    // Changed, replaced → yes: the person confirmed the host just now.
    let dir = TempDir::new("new-changed");
    let store = known_hosts_copy(&dir);
    let verifier = KnownHostsVerifier::new(
        &resolved(&store, Some("ask"), false),
        true,
        ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::Replace),
    );
    decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()).expect("replace connects");
    assert!(
        verifier.accepted_new_key(),
        "replacing a changed key is a confirmation made now, so no password is stored"
    );
}

/// A `known_hosts` that exists and cannot be read is **not** an empty one. Reading
/// nothing and answering "unknown" would, under `no`, connect to anything — which is
/// `AcceptAnyHostKey` reached by a side door.
#[test]
fn a_store_that_cannot_be_read_refuses_the_connect_and_names_the_file() {
    let dir = TempDir::new("unreadable");
    // A directory where the file should be: readable as a path, unreadable as a file,
    // on every platform.
    let store = dir.path("known_hosts");
    fs::create_dir(&store).expect("a directory named like the store");

    for strict in ["yes", "ask", "accept-new", "no"] {
        let verifier = KnownHostsVerifier::new(
            &resolved(&store, Some(strict), false),
            true,
            ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace),
        );
        assert!(
            decide_here(&verifier, &key_a()).is_err(),
            "a trust store we cannot read must not be treated as empty ({strict})"
        );
        let refusal = verifier.last_refusal().expect("a refusal is recorded");
        assert!(
            matches!(refusal.reason, RefusalReason::StoreUnreadable { .. }),
            "the reason must name the store ({strict}): {:?}",
            refusal.reason
        );
        assert!(
            detail_with_forward_slashes(&refusal.detail).contains(&shown(&store)),
            "the file must be named: {}",
            refusal.detail
        );
    }
}

/// The design reads "the known hosts files we read (in order)": the profile's
/// `UserKnownHostsFile` first, then `GlobalKnownHostsFile`. A host recorded only in
/// the second one is **known**, and the file that has to be written to is the
/// user's — a distribution's trust store is read, never written.
#[test]
fn the_global_file_is_read_after_the_users_and_is_never_written() {
    let dir = TempDir::new("global");
    let user = known_hosts_copy(&dir);
    let global = dir.path("ssh_known_hosts");
    fs::write(&global, format!("global.example.com {KEY_A}\n")).expect("a global store");

    let mut src = format!(
        "Host test\n    HostName {HOST}\n    Port {PORT}\n    User tester\n    \
         UserKnownHostsFile {}\n    GlobalKnownHostsFile {}\n    \
         StrictHostKeyChecking yes\n",
        config_value(&user),
        config_value(&global)
    );
    // The alias the test verifies against is `global.example.com`, so the config
    // needs a block that resolves for it; the block above is matched by pattern.
    src = src.replacen("Host test", "Host *", 1);
    let resolved = resolve(&parse(&src, Path::new("config")), "global.example.com");
    let verifier = KnownHostsVerifier::new(&resolved, true, ScriptedDecider::cancelling());

    assert_eq!(
        verifier.read_files(),
        [user.clone(), global.clone()],
        "the profile's file comes first, then the global one"
    );
    assert_eq!(
        verifier.write_file(),
        Some(user.as_path()),
        "a global file is read, never written — rewriting /etc/ssh/ssh_known_hosts is a \
         different operation and not this one's"
    );
    assert_eq!(
        decide(&verifier, "global.example.com", 22, &key_a()),
        Ok(()),
        "a host recorded in the global file is known"
    );

    // And an unknown host under `yes` still writes to the **user's** file when it
    // is trusted — never to the global one.
    let dir = TempDir::new("global-write");
    let user = known_hosts_copy(&dir);
    let global = dir.path("ssh_known_hosts");
    fs::write(&global, "").expect("a global store");
    let src = format!(
        "Host *\n    UserKnownHostsFile {}\n    GlobalKnownHostsFile {}\n    \
         StrictHostKeyChecking ask\n",
        config_value(&user),
        config_value(&global)
    );
    let resolved = resolve(&parse(&src, Path::new("config")), HOST);
    let verifier = KnownHostsVerifier::new(
        &resolved,
        true,
        ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Cancel),
    );
    assert_eq!(decide_here(&verifier, &key_a()), Ok(()));
    assert!(
        fs::read_to_string(&user)
            .expect("the user's store")
            .contains(&format!("[{HOST}]:{PORT}")),
        "the new key belongs in the user's own file"
    );
    assert!(
        fs::read_to_string(&global)
            .expect("the global store")
            .is_empty(),
        "the global file is read, never written"
    );
}

/// `~/` in a `UserKnownHostsFile` is expanded by the verifier — `HOME` does not
/// exist on Windows, which is why `sshconf::home_dir` is the one source and
/// `std::env::var("HOME")` is not used anywhere near it.
#[test]
fn a_home_relative_known_hosts_file_is_expanded_not_taken_literally() {
    // The home directory is not touched by this test; the assertion is about the
    // path the verifier built, and `~/nonexistent-name` can only be the literal
    // string if nothing expanded it.
    let resolved = resolve(
        &parse(
            "Host test\n    UserKnownHostsFile ~/emuterra-should-not-exist\n",
            Path::new("config"),
        ),
        "test",
    );
    let verifier = KnownHostsVerifier::new(&resolved, true, ScriptedDecider::cancelling());
    let read = verifier.read_files()[0].to_string_lossy().into_owned();
    assert!(
        !read.starts_with("~/"),
        "`~/.ssh/known_hosts` is kept as written by the parser and expanded here, \
         once: {read}"
    );
    assert!(
        read.contains("emuterra-should-not-exist"),
        "the rest of the path must survive: {read}"
    );
}

/// The policy a verifier was built from is the one in the config, and an absent
/// directive is OpenSSH's default — `ask`.
#[test]
fn a_config_that_says_nothing_is_strict_ask() {
    let dir = TempDir::new("default-policy");
    let store = known_hosts_copy(&dir);
    let verifier = KnownHostsVerifier::new(
        &resolved(&store, None, false),
        true,
        ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::Cancel),
    );
    assert_eq!(
        decide_here(&verifier, &key_a()),
        Err(HostKeyRejection::Untrusted),
        "with no `StrictHostKeyChecking` the default is `ask`, so an unknown host is a \
         question the decider refused"
    );
}

/// `off` is OpenSSH's spelling of `no`, and the two must not be different policies.
#[test]
fn off_is_the_same_policy_as_no() {
    let dir = TempDir::new("off");
    let store = known_hosts_copy(&dir);
    let decider = ScriptedDecider::new(UnknownDecision::Cancel, ChangedDecision::ConnectAnyway);
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("off"), false), true, decider.clone());
    assert_eq!(
        decide(&verifier, CHANGED_HOST, FIXTURE_PORT, &key_b()),
        Ok(()),
        "`StrictHostKeyChecking off` is `no` — ssh_config(5) — so it offers the same \
         answer"
    );
    let asked = decider.asked();
    let Ask::Changed(request) = &asked[0] else {
        panic!("the changed branch was asked");
    };
    assert!(request.can_connect_anyway, "`off` offers what `no` offers");
}

// ---------------------------------------------------------------------------
// Certificates: the `@cert-authority` line is a promise, and it is kept
// ---------------------------------------------------------------------------

/// A store with one `@cert-authority` line, for `HOST`:`PORT`.
///
/// The line carries the **port**, because the host-pattern field of a line
/// for a port other than 22 is `[host]:port` — and a line that named only the
/// host would cover port 22 and nothing else.
fn authority_store(dir: &TempDir, tag: &str, authority: &Authority) -> PathBuf {
    let path = dir.path(tag);
    fs::write(
        &path,
        format!("{}\n", authority.line(&format!("[{HOST}]:{PORT}"))),
    )
    .expect("the store is written");
    path
}

/// The entry a server presents when it presents `certificate`.
fn certificate_entry(certificate: &Certificate) -> HostKeyEntry {
    HostKeyEntry::from_certificate(certificate.clone())
}

/// A certificate the file's own authority signed is a **match**: no dialog,
/// and — above all — **nothing is written**.
#[test]
fn a_certificate_the_authority_signed_passes_under_every_policy_without_asking() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(HOST);
    let dir = TempDir::new("cert-match");
    let store = authority_store(&dir, "known_hosts", &authority);
    let before = fs::read(&store).expect("the store");

    for strict in [
        None,
        Some("ask"),
        Some("yes"),
        Some("accept-new"),
        Some("no"),
    ] {
        let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, strict, false), true, decider.clone());
        assert_eq!(
            decide_here(&verifier, &certificate_entry(&certificate)),
            Ok(()),
            "the file trusts this authority for this host, and the authority signed a \
             certificate for this host: it passes under StrictHostKeyChecking {strict:?}"
        );
        assert_eq!(
            decider.count(),
            0,
            "a certificate the file already trusts is not a question for a person \
             (StrictHostKeyChecking {strict:?})"
        );
        assert!(
            !verifier.accepted_new_key(),
            "nobody confirmed anything just now, so the key does not count as new"
        );
    }

    assert_eq!(
        fs::read(&store).expect("the store"),
        before,
        "nothing is written: the key **inside** the certificate must not become a plain \
         host-key line, or a plain key presented later would match that line — a \
         downgrade from \"signed by this authority\" to \"any key at all\""
    );
}

/// The CA-confusion case, under **every** policy: the file trusts one
/// authority and the certificate was signed by another.
#[test]
fn a_certificate_signed_by_another_authority_is_refused_under_every_policy() {
    let authority = Authority::new();
    let other = Authority::new();
    let certificate = other.host_certificate(HOST);
    let dir = TempDir::new("cert-foreign");
    let store = authority_store(&dir, "known_hosts", &authority);
    let before = fs::read(&store).expect("the store");

    for strict in [
        None,
        Some("ask"),
        Some("yes"),
        Some("accept-new"),
        Some("no"),
    ] {
        let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, strict, false), true, decider.clone());
        assert_eq!(
            decide_here(&verifier, &certificate_entry(&certificate)),
            Err(HostKeyRejection::Policy),
            "the file trusts one authority and the certificate was signed by another: \
             that is refused under StrictHostKeyChecking {strict:?}"
        );
        assert_eq!(
            decider.count(),
            0,
            "a refused certificate is not a question for a person either: there is no \
             answer that makes it acceptable"
        );
        let refusal = verifier.last_refusal().expect("a refusal is recorded");
        assert!(
            matches!(refusal.reason, RefusalReason::Certificate { .. }),
            "the reason must be the certificate's: {:?}",
            refusal.reason
        );
        assert!(
            detail_with_forward_slashes(&refusal.detail).contains(&shown(&store)),
            "the file must be named: {}",
            refusal.detail
        );
    }

    assert_eq!(
        fs::read(&store).expect("the store"),
        before,
        "a refused connect must not write to the store"
    );
}

/// An expired certificate is refused like a foreign one: the authority signed
/// it, but the clock is outside its validity window.
#[test]
fn an_expired_certificate_is_refused_under_every_policy() {
    let authority = Authority::new();
    let certificate = authority.expired_certificate(HOST);
    let dir = TempDir::new("cert-expired");
    let store = authority_store(&dir, "known_hosts", &authority);

    for strict in [Some("ask"), Some("yes"), Some("accept-new"), Some("no")] {
        let decider = ScriptedDecider::new(UnknownDecision::TrustAndSave, ChangedDecision::Replace);
        let verifier =
            KnownHostsVerifier::new(&resolved(&store, strict, false), true, decider.clone());
        assert_eq!(
            decide_here(&verifier, &certificate_entry(&certificate)),
            Err(HostKeyRejection::Policy),
            "a certificate that has expired is refused under StrictHostKeyChecking \
             {strict:?}"
        );
        assert_eq!(decider.count(), 0, "and it is not a question either");
    }
}

/// A certificate with **no** covering `@cert-authority` line is not this
/// file's business: the plain-key lookup answers it as it always did.
#[test]
fn a_certificate_without_a_covering_authority_line_takes_the_plain_key_path() {
    let authority = Authority::new();
    let certificate = authority.host_certificate(HOST);
    let dir = TempDir::new("cert-no-line");
    let store = dir.path("known_hosts");
    fs::write(&store, "").expect("the store is written");

    let decider = ScriptedDecider::cancelling();
    let verifier =
        KnownHostsVerifier::new(&resolved(&store, Some("ask"), false), true, decider.clone());
    assert_eq!(
        decide_here(&verifier, &certificate_entry(&certificate)),
        Err(HostKeyRejection::Untrusted),
        "no file has this host and the decider declined: the plain-key row, and not a \
         refusal invented for certificates"
    );
    assert_eq!(
        decider.count(),
        1,
        "the unknown-host question was asked, exactly as it is for a plain key"
    );
}
