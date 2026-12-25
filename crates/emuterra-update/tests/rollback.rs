//! The **rollback**, as tests.
//!
//! - a version that **never draws** is rolled back;
//! - a version that **draws** keeps the previous one **once**.
//!
//! ## What the fixture is
//!
//! A **directory** with a file in it that stands for the program, and the
//! **staging** that swaps it — so the tests use the real swap and the real
//! `previous/` the rollback restores from. Nothing here reaches the network,
//! and no file outside the fixture's own directory is touched.
//!
//! The names are the program's own (`emuterra`) and the versions are the
//! fixture's (`1.2.3`, `1.3.0` and `1.4.0`).

use emuterra_update::manifest::{Artefact, Version};
use emuterra_update::rollback::{Outcome, Rollback};
use emuterra_update::stage::{Staging, Swapped};
use emuterra_update::verify::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The name the artefact is published under.
const ARTEFACT_NAME: &str = "emuterra-1.3.0-x86_64-unknown-linux-gnu.tar.gz";

/// The bytes of the build that is running.
const OLD_BUILD: &[u8] = b"the running build";

/// The bytes of the build the update brings.
const NEW_BUILD: &[u8] = b"the new build";

/// The bytes of a build that is newer still.
const NEWER_BUILD: &[u8] = b"a newer build";

// ---------------------------------------------------------------------------
// The two claims
// ---------------------------------------------------------------------------

/// **A version that never draws is rolled back**.
///
/// The build that is in place never wrote the marker, so it never came up —
/// and the version the swap replaced goes back over the program. The bytes
/// of the program are checked, because an answer that says "rolled back" and
/// leaves the broken build in place is a lie.
#[test]
fn a_version_that_never_draws_is_rolled_back() {
    let fixture = Fixture::new();

    fixture.swap("1.3.0", NEW_BUILD);
    assert_eq!(
        fs::read(&fixture.install).expect("the program's own file"),
        NEW_BUILD,
        "the new build is the program now"
    );

    let rollback = fixture.rollback(true);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    assert!(
        rollback.pending().is_some(),
        "a swap that happened is a rollback that is waiting"
    );
    assert!(
        !rollback.drew(),
        "the new build never drew, so there is no marker"
    );

    let outcome = rollback.resolve().expect("the rollback answers");
    assert!(
        outcome.rolled_back(),
        "a build that never drew is rolled back, not kept: {outcome}"
    );
    assert_eq!(
        outcome,
        Outcome::RolledBack {
            version: version("1.3.0"),
            restored: fixture.previous_path(),
        },
        "the answer names the version and the file it was restored from"
    );
    assert_eq!(
        fs::read(&fixture.install).expect("the program's own file"),
        OLD_BUILD,
        "the program is the build it was before the update"
    );
    assert!(
        rollback.pending().is_none(),
        "a rollback that happened is not waiting for an answer again"
    );
}

/// **A version that draws keeps the previous one once.**
///
/// The marker is there — the window came up — so the build is kept and the
/// previous version stays where the swap put it. **Once**: the answer is
/// given one time, and a second start does not answer the same question
/// again, because the record is gone.
#[test]
fn a_version_that_draws_keeps_previous_once() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);

    let rollback = fixture.rollback(true);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    assert!(
        rollback.mark_first_frame().expect("the marker is written"),
        "the marker is written while a rollback is waiting"
    );
    assert!(rollback.drew(), "the marker is there");

    let outcome = rollback.resolve().expect("the rollback answers");
    assert_eq!(
        outcome,
        Outcome::Kept {
            version: version("1.3.0")
        },
        "a build that drew is kept: {outcome}"
    );
    assert!(
        fixture.previous_path().is_file(),
        "the previous version is kept — it is the fallback of the next update"
    );

    let again = rollback.resolve().expect("the rollback answers again");
    assert_eq!(
        again,
        Outcome::Nothing,
        "the answer is given once, and the next start has nothing to answer"
    );
}

// ---------------------------------------------------------------------------
// The rules around the two claims
// ---------------------------------------------------------------------------

/// **The marker of an earlier run does not keep a build that crashes.**
///
/// The marker has to mean *"this run drew"*. A marker left over from a run
/// that worked would keep a build that crashes on its first frame — which is
/// exactly the case the rollback exists for.
#[test]
fn the_marker_of_an_earlier_run_does_not_keep_a_build_that_crashes() {
    let fixture = Fixture::new();
    let rollback = fixture.rollback(true);

    // A first update: it draws, and the marker is left where it is.
    fixture.swap("1.3.0", NEW_BUILD);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    rollback.mark_first_frame().expect("the marker is written");
    assert_eq!(
        rollback.resolve().expect("the rollback answers"),
        Outcome::Kept {
            version: version("1.3.0")
        }
    );
    assert!(
        rollback.drew(),
        "the marker of the run that worked is still there"
    );

    // A second update: it is armed again, and the old marker must not count.
    fixture.swap("1.4.0", NEWER_BUILD);
    rollback
        .arm(&version("1.4.0"), ARTEFACT_NAME)
        .expect("the rollback is armed again");
    assert!(
        !rollback.drew(),
        "the marker of the earlier run says nothing about this one"
    );

    let outcome = rollback.resolve().expect("the rollback answers");
    assert!(
        outcome.rolled_back(),
        "the build that never drew is rolled back even though an earlier run drew: {outcome}"
    );
    assert_eq!(
        fs::read(&fixture.install).expect("the program's own file"),
        NEW_BUILD,
        "the program is the build the second update replaced"
    );
}

/// **The marker is written only while a rollback is waiting.**
///
/// A program that was never swapped into place has nothing to prove, and a
/// marker nobody asked for is a file nobody has to look at.
#[test]
fn the_marker_is_written_only_while_a_rollback_is_waiting() {
    let fixture = Fixture::new();
    let rollback = fixture.rollback(true);

    assert!(
        !rollback.mark_first_frame().expect("nothing to write"),
        "there is no rollback to prove anything to"
    );
    assert!(
        !rollback.marker_path().exists(),
        "no marker is written when no rollback is waiting"
    );
}

/// **A build that never drew and has nothing to go back to says so.**
///
/// The answer must not claim a rollback that did not happen: there is no
/// older build to put back, and the person is told that.
#[test]
fn a_build_that_never_drew_and_has_nothing_to_go_back_to_says_so() {
    let fixture = Fixture::new();
    let rollback = fixture.rollback(true);

    // Armed, but the replaced build was never kept — there was no file to
    // replace when the swap happened.
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");

    let outcome = rollback.resolve().expect("the rollback answers");
    assert_eq!(
        outcome,
        Outcome::NoPrevious {
            version: version("1.3.0")
        },
        "the answer is honest about there being nothing to go back to: {outcome}"
    );
    assert!(
        !outcome.rolled_back(),
        "nothing was rolled back, and the answer does not say it was"
    );
}

/// **A person who does not want the previous version kept gets no
/// rollback.**
///
/// `update.keep_previous` is off: the replaced build is removed when the
/// rollback is armed, so there is nothing to go back to — and the answer says
/// that instead of pretending.
#[test]
fn a_person_who_does_not_want_the_previous_version_kept_gets_no_rollback() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);

    let rollback = fixture.rollback(false);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    assert!(
        !fixture.previous_path().exists(),
        "the replaced build is not kept when the person does not want it kept"
    );

    let outcome = rollback.resolve().expect("the rollback answers");
    assert_eq!(
        outcome,
        Outcome::NoPrevious {
            version: version("1.3.0")
        },
        "there is nothing to go back to, and the answer says so: {outcome}"
    );
}

/// **A build that draws takes the replaced build with it, when the person
/// does not want it kept.**
///
/// The setting is about the disk, not about the answer: the previous version
/// is removed once the new build has proved itself.
#[test]
fn a_build_that_draws_takes_the_replaced_build_with_it() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);

    let rollback = fixture.rollback(false);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    rollback.mark_first_frame().expect("the marker is written");

    assert_eq!(
        rollback.resolve().expect("the rollback answers"),
        Outcome::Kept {
            version: version("1.3.0")
        }
    );
    assert!(
        !fixture.previous_path().exists(),
        "the replaced build is gone when the person did not want it kept"
    );
}

/// **A second update replaces the kept build.**
///
/// The `previous/` directory holds **one** build: the one the last swap
/// replaced. A rollback that restored an older build would put back a build
/// that is older than the one the person had.
#[test]
fn a_second_update_replaces_the_kept_build() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);
    assert_eq!(
        fs::read(fixture.previous_path()).expect("the kept build"),
        OLD_BUILD,
        "the build the first swap replaced is kept"
    );

    // The next update: the build that is in place now is the one that is
    // kept.
    fixture.swap("1.4.0", NEWER_BUILD);
    assert_eq!(
        fs::read(fixture.previous_path()).expect("the kept build"),
        NEW_BUILD,
        "the kept build is the one the swap replaced"
    );
    assert_eq!(
        fs::read(&fixture.install).expect("the program's own file"),
        NEWER_BUILD,
        "the program is the newest build"
    );
}

/// **The rollback writes nothing outside the update directory.**
///
/// The program file is the program's own, and everything else the rollback
/// writes is under the root it was given.
#[test]
fn the_rollback_writes_nothing_outside_the_update_directory() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);

    let rollback = fixture.rollback(true);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    rollback.mark_first_frame().expect("the marker is written");
    rollback.resolve().expect("the rollback answers");

    let mut entries: Vec<String> = fs::read_dir(fixture.dir.path())
        .expect("the fixture's own directory")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec!["emuterra".to_string(), "updates".to_string()],
        "the rollback wrote nothing beside the program and the update area"
    );
}

/// **A record that cannot be read is not a pending rollback.**
///
/// A half-written record must not name a rollback that is not there: the
/// program says nothing about it and the build in place stays.
#[test]
fn a_record_that_cannot_be_read_is_not_a_pending_rollback() {
    let fixture = Fixture::new();
    let rollback = fixture.rollback(true);

    fs::create_dir_all(rollback.root()).expect("the update directory");
    fs::write(rollback.pending_path(), b"version=not-a-version\n").expect("the damaged record");

    assert!(
        rollback.pending().is_none(),
        "a record that does not parse is not a pending rollback"
    );
    assert_eq!(
        rollback.resolve().expect("the rollback answers"),
        Outcome::Nothing,
        "there is nothing to roll back, and the answer says so"
    );
}

/// **The answer says what it did, in a sentence.**
///
/// The launcher tells the person what happened, and the sentence names the
/// version — a person is not left with a code to decode.
#[test]
fn the_answer_says_what_it_did_in_a_sentence() {
    let fixture = Fixture::new();

    let outcome = Outcome::RolledBack {
        version: version("1.3.0"),
        restored: fixture.previous_path(),
    };
    assert!(
        outcome.reason().contains("1.3.0"),
        "the sentence names the version: {}",
        outcome.reason()
    );

    let kept = Outcome::Kept {
        version: version("1.3.0"),
    };
    assert!(
        kept.reason().contains("1.3.0"),
        "the sentence names the version: {}",
        kept.reason()
    );
}

/// SEC-B-5: the kept build is checked against the hash taken when the
/// rollback was armed, so a file planted in `previous/` is never copied over
/// the program.
#[test]
fn a_tampered_previous_build_is_refused_at_rollback() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);
    let rollback = fixture.rollback(true);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");

    fs::write(fixture.previous_path(), b"an evil build").expect("the kept build is replaced");

    let error = rollback
        .resolve()
        .expect_err("a kept build that is not the recorded one is refused");
    assert!(
        error.to_string().contains("changed after it was kept"),
        "the error names the reason: {error}"
    );
    assert_eq!(
        fs::read(&fixture.install).expect("the program's own file"),
        NEW_BUILD,
        "the program is untouched"
    );
}

/// SEC-B-5: a rollback record whose name is a path names no rollback.
#[test]
fn a_rollback_record_name_with_a_path_is_refused() {
    let fixture = Fixture::new();
    fixture.swap("1.3.0", NEW_BUILD);
    let rollback = fixture.rollback(true);
    rollback
        .arm(&version("1.3.0"), ARTEFACT_NAME)
        .expect("the rollback is armed");
    fs::write(rollback.pending_path(), "version=1.3.0\nname=../emuterra\n")
        .expect("the record is edited");

    assert!(
        rollback.pending().is_none(),
        "a record whose name is a path is not a pending rollback"
    );
    assert!(
        rollback.arm(&version("1.3.0"), "../x").is_err(),
        "arming under a path is refused"
    );
}

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// The fixture: a directory, the program in it, and the staging that swaps
/// it.
struct Fixture {
    dir: TempDir,
    install: PathBuf,
    staging: Staging,
}

impl Fixture {
    /// A new fixture: a program file and an update area beside it.
    fn new() -> Fixture {
        let dir = TempDir::new();
        let install = dir.path().join("emuterra");
        fs::write(&install, OLD_BUILD).expect("the program's own file");
        let root = dir.path().join("updates");
        Fixture {
            dir,
            install: install.clone(),
            staging: Staging::new(root, install),
        }
    }

    /// The file the replaced build is kept in.
    fn previous_path(&self) -> PathBuf {
        self.staging.previous_path(ARTEFACT_NAME)
    }

    /// A rollback over the fixture's staging.
    fn rollback(&self, keep_previous: bool) -> Rollback {
        Rollback::new(self.staging.clone(), keep_previous)
    }

    /// Stages a build and swaps it in — the next start.
    fn swap(&self, text: &str, bytes: &[u8]) -> Swapped {
        let entry = Artefact {
            name: ARTEFACT_NAME.to_string(),
            url: format!("https://example.invalid/{ARTEFACT_NAME}"),
            size: bytes.len() as u64,
            sha256: sha256_hex(bytes),
        };
        self.staging
            .stage(&version(text), &entry, bytes)
            .expect("a verified download is staged");
        self.staging
            .swap()
            .expect("the swap answers")
            .expect("there was something to swap")
    }
}

/// A version of the tests' own.
fn version(text: &str) -> Version {
    Version::parse(text).expect("the test's own version")
}

/// A temporary directory that goes away with the test.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// A new temporary directory.
    fn new() -> TempDir {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "emuterra-update-rollback-{}-{}",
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
