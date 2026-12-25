//! The **fetch and the staging**, as tests.
//!
//! - an **empty URL** checks nothing — and asks the network for nothing;
//! - a **staged** update is swapped **only on the next start**;
//! - an **interrupted** download leaves **no staged file**;
//! - an artefact whose bytes differ by one is **never** staged.
//!
//! ## The fixture is a **real HTTP server on the loopback**
//!
//! The fetch is written over a **seam** ([`emuterra_update::Transport`]), so
//! a test could answer it with a function. This file answers it with a
//! **server**: a `TcpListener` on `127.0.0.1:0` that serves a directory over
//! HTTP/1.1, and a client that speaks the same protocol. The bytes travel
//! over a socket and the manifest is **signed** and **verified** on the way,
//! so the test is not a test of a mock.
//!
//! Nothing here reaches the network beyond the loopback: the port is chosen
//! by the kernel, the address is `127.0.0.1`, and the names in the fixture
//! are the program's own (`emuterra`, a version, a target triple).
//!
//! ## The test key is copied, and that is deliberate
//!
//! The signing helper below is the one `tests/manifest.rs` carries, in a
//! second copy, so that `tests/stage.rs` does not depend on a shared module.
//! The key is a **made-up** one — a byte
//! repeated — and it signs nothing that leaves the test.

use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, Signer, SigningKey};
use emuterra_update::fetch::{
    fetch_artefact, fetch_manifest_with, Check, FetchError, Transport, UpdateSettings,
};
use emuterra_update::manifest::{Artefact, Channel, Version};
use emuterra_update::stage::{StageError, Staging};
use emuterra_update::verify::{sha256_hex, PublicKey, UpdateError};
use emuterra_update::CheckLog;
use emuterra_update::{check, check_with, Decision};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// The target the tests ask for — the name of the artefact the manifest
/// carries.
const TARGET: &str = "x86_64-unknown-linux-gnu";

/// The name of the artefact the fixture publishes.
const ARTEFACT_NAME: &str = "emuterra-1.3.0-x86_64-unknown-linux-gnu.tar.gz";

// ---------------------------------------------------------------------------
// The three claims
// ---------------------------------------------------------------------------

/// **An empty URL checks nothing** — and it asks the network for nothing.
///
/// The rule has two halves, and both are checked here: the answer is *no*
/// (nothing is due, and the check refuses), and **no request is made**. The
/// second half is the one that matters: an updater with no server named that
/// still opened a socket would be a program that phones a stranger, and the
/// test counts the requests to prove it did not.
#[test]
fn an_empty_url_checks_nothing() {
    let transport = Http::new();
    let settings = UpdateSettings::new("", Channel::Stable, true, 24);

    assert!(
        !settings.is_configured(),
        "an empty `update.url` is an updater that is not configured"
    );
    assert!(
        !settings.check_due(None, 1_700_000_000),
        "there is nothing to check, so no check is due"
    );

    let error = check(&transport, &settings, &version("1.2.3"), TARGET)
        .expect_err("an empty URL checks nothing");
    assert_eq!(
        error,
        FetchError::NotConfigured,
        "the refusal has to be the named one"
    );
    assert_eq!(
        transport.requested(),
        Vec::<String>::new(),
        "no request may be made when no server is named"
    );
}

/// **A staged update is swapped only on the next start.**
///
/// The staging is what makes an install safe: the download is written beside
/// the program and **verified**, and the program that is running is **not**
/// touched. The swap happens at the next start — on Windows the program
/// cannot replace its own file while it runs, and that is the whole reason
/// the install is staged.
///
/// The version that was replaced is **kept**: the rollback needs it, and a
/// swap that threw the old build away would make a bad new build permanent.
#[test]
fn a_staged_update_is_swapped_only_on_the_next_start() {
    let dir = TempDir::new();
    let install = dir.path().join("emuterra");
    let staging = Staging::new(dir.path().join("updates"), install.clone());
    fs::write(&install, b"the running build").expect("the program's own file");

    let entry = artefact("the new build");
    let staged = staging
        .stage(&version("1.3.0"), &entry, b"the new build")
        .expect("a verified download is staged");

    assert!(
        staged.path.is_file(),
        "the verified download is a file of its own: {}",
        staged.path.display()
    );
    assert_eq!(
        fs::read(&install).expect("the program's own file"),
        b"the running build",
        "the running program is **not** touched by a staging"
    );
    assert!(
        staging.pending().is_some(),
        "the update waits for the next start"
    );

    // The next start.
    let swapped = staging
        .swap()
        .expect("the swap")
        .expect("something was staged");
    assert_eq!(swapped.version, version("1.3.0"));
    assert_eq!(
        fs::read(&install).expect("the program's own file"),
        b"the new build",
        "the swap puts the staged build in place"
    );
    assert!(
        staging.pending().is_none(),
        "nothing is pending after the swap"
    );

    let previous = staging.previous_path(&entry.name);
    assert_eq!(
        fs::read(&previous).expect("the version that was replaced"),
        b"the running build",
        "the replaced version is kept for the rollback"
    );
}

/// **An interrupted download leaves no staged file.**
///
/// The download is written to a **part file** and verified before it becomes
/// a staged file, so a download that stops half-way leaves nothing that
/// could be mistaken for an install: not the staged file, and not the part
/// file either.
#[test]
fn an_interrupted_download_leaves_no_staged_file() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));
    let entry = artefact("the whole artefact");

    // The download stops half-way: the bytes are short of what the manifest
    // says.
    let error = staging
        .stage(&version("1.3.0"), &entry, b"half of it")
        .expect_err("a half download is refused");
    assert!(
        matches!(error, StageError::Refused(_)),
        "the refusal has to be the updater's own: {error:?}"
    );

    assert!(
        staging.pending().is_none(),
        "a refused download is not a staged update"
    );
    assert!(
        !staging.staged_path(&version("1.3.0"), &entry.name).exists(),
        "the staged file does not exist"
    );
    assert!(
        !staging.part_path(&version("1.3.0"), &entry.name).exists(),
        "the part file does not exist either"
    );
}

/// A download that never arrives leaves nothing behind at all.
///
/// The other half of "an interrupted download": here the **transport** fails,
/// so the bytes are never written — and the staging area is empty, not
/// half-filled.
#[test]
fn a_failed_download_leaves_nothing_behind() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));
    let entry = artefact("the whole artefact");

    let transport = Failing::new("the server is not there");
    let error = fetch_artefact(&transport, &entry).expect_err("the download fails");
    assert!(
        matches!(error, FetchError::Transport { .. }),
        "the refusal has to be the transport's: {error:?}"
    );
    assert!(
        staging.pending().is_none(),
        "nothing is staged when nothing was downloaded"
    );
    assert!(
        !staging.staged_root().exists(),
        "the staging area was never created"
    );
}

// ---------------------------------------------------------------------------
// The fetch, over a real HTTP exchange
// ---------------------------------------------------------------------------

/// The manifest is **fetched over HTTP** and **verified**.
///
/// The fixture serves the manifest and its signature over a real socket, and
/// the fetch asks for **exactly** the two URLs the layout names: the
/// manifest of the channel and the signature beside it.
#[test]
fn the_manifest_is_fetched_over_http_and_verified() {
    let fixture = Fixture::new();
    let key = TestKey::from_seed(3);
    let manifest_bytes = manifest_json(&fixture, "1.3.0", "stable");
    let signature = key.sign(&manifest_bytes);
    fixture.write("stable/manifest.json", &manifest_bytes);
    fixture.write("stable/manifest.json.minisig", signature.as_bytes());

    let settings = UpdateSettings::new(fixture.base_url(), Channel::Stable, true, 24);
    let transport = Http::new();
    let manifest = fetch_manifest_with(&transport, &settings, &public_key_of(&key))
        .expect("the manifest is fetched and verified");

    assert_eq!(manifest.version, version("1.3.0"));
    assert_eq!(manifest.channel, Channel::Stable);
    assert_eq!(
        transport.requested(),
        vec![
            format!("{}/stable/manifest.json", fixture.base_url()),
            format!("{}/stable/manifest.json.minisig", fixture.base_url()),
        ],
        "the fetch asks for the manifest of the channel and the signature beside it"
    );
}

/// A manifest signed by **another key** is refused by the fetch — the
/// verification is not skipped on the way through the network.
#[test]
fn a_manifest_from_another_key_is_refused_by_the_fetch() {
    let fixture = Fixture::new();
    let manifest_bytes = manifest_json(&fixture, "1.3.0", "stable");
    // The manifest is signed by one key and read against another.
    let signature = TestKey::from_seed(3).sign(&manifest_bytes);
    fixture.write("stable/manifest.json", &manifest_bytes);
    fixture.write("stable/manifest.json.minisig", signature.as_bytes());

    let settings = UpdateSettings::new(fixture.base_url(), Channel::Stable, true, 24);
    let transport = Http::new();
    let error = fetch_manifest_with(
        &transport,
        &settings,
        &public_key_of(&TestKey::from_seed(4)),
    )
    .expect_err("a manifest signed by another key is refused");
    assert_eq!(
        error,
        FetchError::Refused(UpdateError::SignatureInvalid),
        "the refusal has to be the updater's own"
    );
}

/// The whole check: the manifest is fetched, read, and **decided** on.
///
/// The decision is the crate's ([`decide`]) and the fetch does not repeat
/// it — so the check answers with the decision the program would act on.
#[test]
fn the_check_fetches_the_manifest_and_decides() {
    let fixture = Fixture::new();
    let key = TestKey::from_seed(5);
    let manifest_bytes = manifest_json(&fixture, "1.3.0", "stable");
    let signature = key.sign(&manifest_bytes);
    fixture.write("stable/manifest.json", &manifest_bytes);
    fixture.write("stable/manifest.json.minisig", signature.as_bytes());

    let settings = UpdateSettings::new(fixture.base_url(), Channel::Stable, true, 24);
    let transport = Http::new();
    let outcome: Check = check_with(
        &transport,
        &settings,
        &version("1.2.3"),
        TARGET,
        &public_key_of(&key),
    )
    .expect("the check reads the manifest");

    assert_eq!(outcome.manifest.version, version("1.3.0"));
    assert_eq!(
        outcome.decision,
        Decision::Update {
            version: version("1.3.0"),
            running: Channel::Stable,
            offered: Channel::Stable,
        },
        "a newer build of this program is an update"
    );
}

/// The **product's own** check refuses a manifest the compiled-in key did not
/// sign — the door takes no key, so a test key buys nothing.
#[test]
fn the_products_own_check_refuses_a_manifest_another_key_signed() {
    let fixture = Fixture::new();
    let manifest_bytes = manifest_json(&fixture, "1.3.0", "stable");
    let signature = TestKey::from_seed(6).sign(&manifest_bytes);
    fixture.write("stable/manifest.json", &manifest_bytes);
    fixture.write("stable/manifest.json.minisig", signature.as_bytes());

    let settings = UpdateSettings::new(fixture.base_url(), Channel::Stable, true, 24);
    let transport = Http::new();
    let error = check(&transport, &settings, &version("1.2.3"), TARGET)
        .expect_err("the product's door refuses a manifest another key signed");
    assert_eq!(
        error,
        FetchError::Refused(UpdateError::SignatureInvalid),
        "the refusal has to be the updater's own"
    );
}

/// An artefact whose bytes differ by one is **never** staged.
///
/// The refusal happens in the fetch — the bytes are not the ones the
/// manifest names — and the staging is empty afterwards, so there is nothing
/// to install.
#[test]
fn an_artefact_with_another_hash_is_never_staged() {
    let fixture = Fixture::new();
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));

    let bytes = b"the whole artefact";
    let mut entry = artefact("the whole artefact");
    entry.url = format!("{}/{}", fixture.base_url(), ARTEFACT_NAME);
    fixture.write(ARTEFACT_NAME, bytes);

    // The download is one byte off.
    let mut damaged = bytes.to_vec();
    damaged[0] = b'T' + 1;
    fixture.write(ARTEFACT_NAME, &damaged);

    let transport = Http::new();
    let error =
        fetch_artefact(&transport, &entry).expect_err("an artefact with another hash is refused");
    assert!(
        matches!(error, FetchError::Refused(UpdateError::HashMismatch { .. })),
        "the refusal has to be the hash one: {error:?}"
    );
    assert!(
        staging.pending().is_none(),
        "nothing is staged when the download was refused"
    );
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// The interval is the one the setting names, and a check that has never run
/// is due.
#[test]
fn the_check_interval_is_the_one_the_setting_names() {
    let settings = UpdateSettings::new("https://example.invalid", Channel::Stable, true, 24);
    assert!(
        settings.check_due(None, 0),
        "the first check is the one that finds out whether there is anything"
    );
    assert!(
        !settings.check_due(Some(0), 23 * 3600),
        "an hour before the interval has passed, no check is due"
    );
    assert!(
        settings.check_due(Some(0), 24 * 3600),
        "when the interval has passed, a check is due"
    );

    let shorter = UpdateSettings::new("https://example.invalid", Channel::Stable, true, 1);
    assert!(
        shorter.check_due(Some(0), 3600),
        "the interval is the setting's, and not a fixed day"
    );
}

/// The check can be **turned off** — it is the one request the program makes
/// on its own.
#[test]
fn the_check_can_be_turned_off() {
    let settings = UpdateSettings::new("https://example.invalid", Channel::Stable, false, 24);
    assert!(
        !settings.check_due(None, 0),
        "a check that is off is never due, not even the first one"
    );
}

/// **Zero hours is never.**
///
/// The schema's floor is one hour, so a zero only ever arrives from a caller
/// that means it: *do not ask on your own*. A rule that turned a zero into "the
/// interval has always passed" would make a window that means never ask on
/// every frame.
#[test]
fn a_zero_interval_never_asks() {
    let never = UpdateSettings::new("https://example.invalid", Channel::Stable, true, 0);
    assert!(
        !never.check_due(None, 1_700_000_000),
        "a program that has never asked still does not, when the interval is zero"
    );
    assert!(
        !never.check_due(Some(0), 1_700_000_000),
        "zero hours is never, and not a moment that has always passed"
    );
}

// ---------------------------------------------------------------------------
// The record of the last check
// ---------------------------------------------------------------------------

/// The record is what makes a check that happened **before this run** count.
///
/// A program that forgets it asked starts a fresh check on every start, and a
/// person who set the interval to a week would find a request every time they
/// opened the window.
#[test]
fn the_record_of_a_check_survives_a_restart() {
    let dir = TempDir::new();
    let path = dir.path().join("update-check");
    let log = CheckLog::new(&path);

    assert_eq!(
        log.last_check(),
        None,
        "a program that never wrote the record never checked"
    );
    assert!(
        log.due_for(
            &UpdateSettings::new("https://example.invalid", Channel::Stable, true, 24),
            1_700_000_000
        ),
        "a check that has never happened is a check that is due"
    );

    log.record(1_000_000_000).expect("the record is written");
    assert_eq!(
        log.last_check(),
        Some(1_000_000_000),
        "the moment the program asked is the moment the next program reads"
    );

    // A **second** opener of the same file — the next start — sees the same
    // answer, which is the whole of surviving a restart.
    let again = CheckLog::new(&path);
    assert_eq!(
        again.last_check(),
        Some(1_000_000_000),
        "the record is read back from the file and not remembered in a process"
    );
    let settings = UpdateSettings::new("https://example.invalid", Channel::Stable, true, 24);
    assert!(
        !again.due_for(&settings, 1_000_000_000 + 23 * 3600),
        "an hour before the interval has passed, the next start asks nobody"
    );
    assert!(
        again.due_for(&settings, 1_000_000_000 + 24 * 3600),
        "and when it has passed, it asks"
    );
}

/// A record that is **not a record** is no check, and a write that cannot
/// happen is a failure the caller is told about rather than a moment lost.
#[test]
fn a_record_that_is_not_a_record_is_no_check() {
    let dir = TempDir::new();
    let path = dir.path().join("update-check");
    fs::write(&path, b"half a file").expect("the garbage file");

    let log = CheckLog::new(&path);
    assert_eq!(
        log.last_check(),
        None,
        "a file that says nothing about a moment is a program that has not asked"
    );

    // The garbage is **replaced** and not merged with: the writer does not
    // append to a file it cannot read.
    log.record(1_000_000_000)
        .expect("the record is written over the garbage");
    assert_eq!(log.last_check(), Some(1_000_000_000));
}

/// The **channel** names the manifest, and the signature is beside it.
#[test]
fn the_channel_names_the_manifest() {
    let stable = UpdateSettings::new("https://example.invalid", Channel::Stable, true, 24);
    assert_eq!(
        stable.manifest_url().as_deref(),
        Some("https://example.invalid/stable/manifest.json")
    );
    assert_eq!(
        stable.signature_url().as_deref(),
        Some("https://example.invalid/stable/manifest.json.minisig")
    );

    let beta = UpdateSettings::new("https://example.invalid", Channel::Beta, true, 24);
    assert_eq!(
        beta.manifest_url().as_deref(),
        Some("https://example.invalid/beta/manifest.json"),
        "the beta channel asks for the beta manifest"
    );
}

/// A trailing slash is not a different server: the base URL is trimmed once,
/// so the two spellings cannot produce two different manifest URLs.
#[test]
fn a_trailing_slash_is_not_a_different_server() {
    let settings = UpdateSettings::new("https://example.invalid/", Channel::Stable, true, 24);
    assert_eq!(
        settings.manifest_url().as_deref(),
        Some("https://example.invalid/stable/manifest.json")
    );
}

// ---------------------------------------------------------------------------
// The staging's own rules
// ---------------------------------------------------------------------------

/// **One** update is ever pending: a second staging removes the first.
///
/// "The next start" must not have two answers, and the version that is
/// staged is the version the person was offered.
#[test]
fn a_second_staging_replaces_the_first() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));

    staging
        .stage(
            &version("1.3.0"),
            &artefact("the 1.3.0 build"),
            b"the 1.3.0 build",
        )
        .expect("the first download is staged");
    staging
        .stage(
            &version("1.4.0"),
            &artefact("the 1.4.0 build"),
            b"the 1.4.0 build",
        )
        .expect("the second download is staged");

    let pending = staging.pending().expect("one update is pending");
    assert_eq!(pending.version, version("1.4.0"));
    assert!(
        !staging.staged_dir(&version("1.3.0")).exists(),
        "the older staged version is gone"
    );
}

/// A swap with nothing staged is **nothing**: the program starts as it always
/// does.
#[test]
fn a_swap_with_nothing_staged_changes_nothing() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));
    let install = dir.path().join("emuterra");
    fs::write(&install, b"the running build").expect("the program's own file");

    let swapped = staging.swap().expect("the swap");
    assert!(
        swapped.is_none(),
        "there was nothing to swap, and that is not a failure"
    );
    assert_eq!(
        fs::read(&install).expect("the program's own file"),
        b"the running build"
    );
}

/// SEC-B-5: the bytes in the staging directory are checked against the record
/// again right before the swap — a file replaced after the download was
/// verified never reaches the program's place.
#[test]
fn a_tampered_staged_file_is_refused_at_swap() {
    let dir = TempDir::new();
    let install = dir.path().join("emuterra");
    let staging = Staging::new(dir.path().join("updates"), install.clone());
    fs::write(&install, b"the running build").expect("the program's own file");
    let entry = artefact("the new build");
    let staged = staging
        .stage(&version("1.3.0"), &entry, b"the new build")
        .expect("a verified download is staged");

    // Same size, other bytes: only the hash can tell.
    fs::write(&staged.path, b"the evil build").expect("the staged file is replaced");

    let error = staging
        .swap()
        .expect_err("a staged file that is not the verified one is refused");
    assert!(
        error.to_string().contains("changed after it was verified"),
        "the error names the reason: {error}"
    );
    assert_eq!(
        fs::read(&install).expect("the program's own file"),
        b"the running build",
        "the program is untouched"
    );
}

/// SEC-B-5: the record's name is one plain file name, never a path.
#[test]
fn a_record_name_with_a_path_is_refused() {
    let dir = TempDir::new();
    let install = dir.path().join("emuterra");
    let staging = Staging::new(dir.path().join("updates"), install.clone());
    fs::write(&install, b"the running build").expect("the program's own file");

    // Staging an entry whose name is a path is refused up front.
    for bad in ["../escape", "a/b", "a\\b", "..", ".", "", "C:evil"] {
        let mut entry = artefact("the new build");
        entry.name = bad.to_string();
        assert!(
            staging
                .stage(&version("1.3.0"), &entry, b"the new build")
                .is_err(),
            "the name {bad:?} is not one plain component"
        );
    }

    // A record that was edited afterwards is no staged update.
    let entry = artefact("the new build");
    staging
        .stage(&version("1.3.0"), &entry, b"the new build")
        .expect("a verified download is staged");
    let staged_root = staging.staged_root();
    fs::write(staged_root.join("escape"), b"the new build").expect("the file the name points to");
    let meta = staging.meta_path(&version("1.3.0"));
    let text = fs::read_to_string(&meta).expect("the record");
    let edited: String = text
        .lines()
        .map(|l| {
            if l.starts_with("name=") {
                "name=../escape".to_string()
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&meta, edited).expect("the record is edited");

    assert!(
        staging.pending().is_none(),
        "a record whose name is a path is not a staged update"
    );
    assert!(staging.swap().expect("the swap").is_none());
    assert_eq!(
        fs::read(&install).expect("the program's own file"),
        b"the running build"
    );
}

/// SEC-B-5: the staging directory is owner-only from the start.
#[test]
fn the_staging_directory_is_owner_only() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));
    staging
        .stage(
            &version("1.3.0"),
            &artefact("the new build"),
            b"the new build",
        )
        .expect("a verified download is staged");
    let staged_dir = staging.staged_dir(&version("1.3.0"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for d in [
            staging.root().to_path_buf(),
            staging.staged_root(),
            staged_dir,
        ] {
            let mode = fs::metadata(&d)
                .expect("the directory")
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "{} is owner-only: {mode:o}", d.display());
        }
    }
    #[cfg(windows)]
    {
        emuterra_fsutil::check_owner_only(&staged_dir)
            .expect("the version directory is owner-only");
        emuterra_fsutil::check_owner_only(staging.root()).expect("the update root is owner-only");
    }
}

/// The staged file is **owner-only**, like every other file this program
/// writes: the name of the temporary file and the permission of the finished
/// one are the tree's contract, and the staging uses it.
#[test]
fn the_staged_file_is_written_the_way_the_tree_writes_files() {
    let dir = TempDir::new();
    let staging = Staging::new(dir.path().join("updates"), dir.path().join("emuterra"));
    let staged = staging
        .stage(
            &version("1.3.0"),
            &artefact("the new build"),
            b"the new build",
        )
        .expect("a verified download is staged");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&staged.path)
            .expect("the staged file")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o600,
            "the staged file is the owner's and nobody else's"
        );
    }
    #[cfg(not(unix))]
    {
        // Windows has no POSIX mode: the permission is the ACL of the
        // directory the file is written into.
        assert!(staged.path.is_file());
    }
}

// ---------------------------------------------------------------------------
// The fixture: a real HTTP server on the loopback
// ---------------------------------------------------------------------------

/// A local HTTP server: the fixture the fetch is made against.
///
/// It serves a directory over HTTP/1.1 and closes every connection, which is
/// what the client asks for (`Connection: close`).
struct Fixture {
    root: TempDir,
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Fixture {
    /// A server on `127.0.0.1`, with an empty directory.
    fn new() -> Fixture {
        let root = TempDir::new();
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port on the loopback");
        let port = listener.local_addr().expect("the address").port();
        listener
            .set_nonblocking(true)
            .expect("the listener is non-blocking, so the thread can be stopped");

        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let directory = root.path().to_path_buf();
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream
                            .set_nonblocking(false)
                            .expect("the connection is blocking again");
                        serve(&stream, &directory);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Fixture {
            root,
            port,
            stop,
            handle: Some(handle),
        }
    }

    /// The base URL of the server.
    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Writes a file the server serves.
    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.root.path().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the fixture's directory");
        }
        fs::write(&path, bytes).expect("the fixture's file");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Answers one request: the file the path names, or a 404.
fn serve(stream: &TcpStream, root: &Path) {
    let mut stream = stream;
    let mut buffer = [0u8; 2048];
    let read = match stream.read(&mut buffer) {
        Ok(read) => read,
        Err(_) => return,
    };
    let request = String::from_utf8_lossy(&buffer[..read]);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();

    // The path is a **relative** one; a path that tries to leave the fixture's
    // directory is refused, because the fixture serves files and not a disk.
    let relative = path.trim_start_matches('/');
    let file = root.join(relative);
    let body = if relative.contains("..") {
        None
    } else {
        fs::read(&file).ok()
    };

    let response = match body {
        Some(bytes) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            );
            let mut out = head.into_bytes();
            out.extend_from_slice(&bytes);
            out
        }
        None => {
            let head = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            head.as_bytes().to_vec()
        }
    };
    let _ = stream.write_all(&response);
    let _ = stream.flush();
}

/// The **client**: the product's HTTP client, in a test.
///
/// The tree's own client (`ureq` over `rustls`) is the product's business;
/// this one speaks the same protocol over the loopback, because the fixture
/// is HTTP and not HTTPS.
struct Http {
    requested: std::sync::Mutex<Vec<String>>,
}

impl Http {
    /// A client that has asked for nothing yet.
    fn new() -> Http {
        Http {
            requested: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The URLs that were asked for, in order.
    fn requested(&self) -> Vec<String> {
        self.requested
            .lock()
            .expect("the client's own lock")
            .clone()
    }
}

impl Transport for Http {
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.requested
            .lock()
            .expect("the client's own lock")
            .push(url.to_string());
        let (authority, path) = split_url(url)?;
        let mut stream = TcpStream::connect(&authority).map_err(|error| FetchError::Transport {
            url: url.to_string(),
            message: error.to_string(),
        })?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .map_err(|error| FetchError::Transport {
                url: url.to_string(),
                message: error.to_string(),
            })?;

        let mut answer = Vec::new();
        stream
            .read_to_end(&mut answer)
            .map_err(|error| FetchError::Transport {
                url: url.to_string(),
                message: error.to_string(),
            })?;

        let (status, body) = split_answer(&answer);
        if !(200..300).contains(&status) {
            return Err(FetchError::Status {
                url: url.to_string(),
                status,
            });
        }
        Ok(body)
    }
}

/// The authority and the path of an `http://` URL.
fn split_url(url: &str) -> Result<(String, String), FetchError> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| FetchError::Transport {
            url: url.to_string(),
            message: "the fixture speaks http only".to_string(),
        })?;
    match rest.find('/') {
        Some(index) => Ok((rest[..index].to_string(), rest[index..].to_string())),
        None => Ok((rest.to_string(), "/".to_string())),
    }
}

/// The status and the body of an HTTP answer.
fn split_answer(answer: &[u8]) -> (u16, Vec<u8>) {
    let text = String::from_utf8_lossy(answer);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    (status, body.as_bytes().to_vec())
}

/// A transport that **always fails** — the "the server is not there" case.
struct Failing {
    message: String,
}

impl Failing {
    /// A transport that fails with a message.
    fn new(message: &str) -> Failing {
        Failing {
            message: message.to_string(),
        }
    }
}

impl Transport for Failing {
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        Err(FetchError::Transport {
            url: url.to_string(),
            message: self.message.clone(),
        })
    }
}

// ---------------------------------------------------------------------------
// The helpers
// ---------------------------------------------------------------------------

/// A temporary directory that removes itself.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// A new temporary directory.
    fn new() -> TempDir {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "emuterra-update-stage-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("the temporary directory");
        TempDir { path }
    }

    /// The directory itself.
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The artefact of the fixture: its name, its URL and its hash.
fn artefact(bytes: &str) -> Artefact {
    Artefact {
        name: ARTEFACT_NAME.to_string(),
        url: format!("https://example.invalid/{ARTEFACT_NAME}"),
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes.as_bytes()),
    }
}

/// The manifest of the fixture: one artefact, on the fixture's own server.
fn manifest_json(fixture: &Fixture, version: &str, channel: &str) -> Vec<u8> {
    let payload = serde_json::json!({
        "version": version,
        "channel": channel,
        "minimum_version": "1.0.0",
        "artefacts": [
            {
                "name": TARGET,
                "url": format!("{}/{}", fixture.base_url(), ARTEFACT_NAME),
                "size": 4,
                "sha256": sha256_hex(b"four"),
            }
        ]
    });
    serde_json::to_vec(&payload).expect("the fixture's own manifest is JSON")
}

/// A version of the tests' own.
fn version(text: &str) -> Version {
    Version::parse(text).expect("the test's own version")
}

/// The public key of a test key, as minisign's text.
fn public_key_of(key: &TestKey) -> PublicKey {
    PublicKey::from_base64(&key.public_key_base64()).expect("the test's own key is a minisign key")
}

/// A **test** key, and the two texts minisign writes for it.
///
/// The secret key is a byte repeated — a key anybody could make, made on
/// purpose, and **never** a real one.
struct TestKey {
    signing: SigningKey,
    key_id: [u8; 8],
}

impl TestKey {
    /// A test key of a seed: the same seed is the same key, every run.
    fn from_seed(seed: u8) -> TestKey {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        let raw = signing.verifying_key().to_bytes();
        let mut hasher = Blake2b512::new();
        hasher.update(raw);
        let digest = hasher.finalize();
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&digest[..8]);
        TestKey { signing, key_id }
    }

    /// The base64 of the public key, as `minisign.pub` holds it.
    fn public_key_base64(&self) -> String {
        let raw = self.signing.verifying_key().to_bytes();
        let mut bin = Vec::with_capacity(42);
        bin.extend_from_slice(b"Ed");
        bin.extend_from_slice(&self.key_id);
        bin.extend_from_slice(&raw);
        base64_encode(&bin)
    }

    /// The signature of some bytes, as a `.sig` file holds it.
    ///
    /// The mode is minisign's **pre-hashed** one (`ED`): the bytes are
    /// hashed with BLAKE2b-512 and the hash is signed, and the trusted
    /// comment is signed with the signature.
    fn sign(&self, content: &[u8]) -> String {
        let mut hasher = Blake2b512::new();
        hasher.update(content);
        let digest = hasher.finalize();
        let signature: Signature = self.signing.sign(&digest);

        let comment = "timestamp:1700000000\tfile:manifest.json";
        let mut global_input = signature.to_bytes().to_vec();
        global_input.extend_from_slice(comment.as_bytes());
        let global: Signature = self.signing.sign(&global_input);

        let mut bin = Vec::with_capacity(74);
        bin.extend_from_slice(b"ED");
        bin.extend_from_slice(&self.key_id);
        bin.extend_from_slice(&signature.to_bytes());

        format!(
            "untrusted comment: signature from minisign secret key\n{}\ntrusted comment: {}\n{}",
            base64_encode(&bin),
            comment,
            base64_encode(&global.to_bytes())
        )
    }
}

/// The base64 of some bytes, as minisign writes it.
fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
