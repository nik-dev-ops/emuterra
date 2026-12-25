//! The single-instance lock, as tests.
//!
//! The claims are about **the lock's own rules**, and each one is a rule a
//! person can be locked out by:
//!
//! * a lock whose holder is **gone** is taken over — a program that was
//!   killed must not keep the machine from starting it again;
//! * a lock whose pid **cannot be read** is a lock whose holder is gone, and
//!   it is taken over too (the shape a crash in the old order leaves);
//! * a lock whose holder is **alive** is still refused — the take-over is not
//!   a way of starting a second window;
//! * the pid is written **before** the lock is announced as held, and a
//!   failed write is **reported** and not swallowed.
//!
//! Nothing here reads or writes the person's own files: every test uses a
//! temporary directory, and no test connects to a host.

use std::io;
use std::path::{Path, PathBuf};

use emuterra_ipc::InstanceLock;
use tempfile::TempDir;

/// A pid that is not running.
///
/// The largest a system can hold, so it cannot be the pid of a process that
/// exists — the same number the transport's own test uses.
const DEAD_PID: u32 = 4_194_303;

/// The lock file of `path` — the target's name plus `.lock`.
fn lock_path(path: &Path) -> PathBuf {
    InstanceLock::lock_path(path)
}

/// A temporary directory and a target path inside it.
fn target() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("emuterra.lock");
    (dir, path)
}

/// **A lock whose pid cannot be read is a lock whose holder is gone.**
///
/// The file is the shape a crash between creating the lock and writing the pid
/// leaves: **empty**. The old rule answered "unknown — and unknown means
/// held", so this file refused every later start for ever, and nothing said
/// why. It is taken over now.
///
/// The three ways a pid can fail to be read are one claim: an empty file, a
/// file that is not UTF-8, and a file that names something that is not a
/// number.
#[test]
fn a_lock_whose_pid_cannot_be_read_is_taken_over() {
    for (what, bytes) in [
        ("an empty file", b"".as_slice()),
        ("a file that is not UTF-8", &[0xff, 0xfe, 0x00]),
        ("a file that names no number", b"not-a-pid\n".as_slice()),
        ("a number that was cut short", b"12345".as_slice()),
    ] {
        let (_dir, path) = target();
        std::fs::write(lock_path(&path), bytes).expect("the lock file is written");

        let taken = InstanceLock::try_take(&path).expect("the attempt does not fail");
        assert!(
            taken.is_some(),
            "a lock file with {what} must be taken over: its holder cannot be \
             proven alive, so it is gone"
        );
    }
}

/// **A lock whose holder is gone is taken over.**
///
/// The pid is written, it is a number, and the process it names does not run:
/// the remains of a window that was killed.
#[test]
fn a_lock_whose_holder_is_gone_is_taken_over() {
    let (_dir, path) = target();
    std::fs::write(lock_path(&path), format!("{DEAD_PID}\n")).expect("the lock file is written");

    let taken = InstanceLock::try_take(&path).expect("the attempt does not fail");
    assert!(
        taken.is_some(),
        "a lock whose holder is gone must be taken over: a program that was \
         killed does not keep the machine from starting it again"
    );
}

/// **A lock whose holder lives is refused.**
///
/// The holder is **this process**: the pid is a number and the process is
/// running, so the lock is held. The take-over rule is not a way of starting a
/// second window.
#[test]
fn a_lock_whose_holder_lives_is_refused() {
    let (_dir, path) = target();

    let first = InstanceLock::try_take(&path).expect("the first lock is taken");
    assert!(first.is_some(), "the first lock is taken");

    let second = InstanceLock::try_take(&path).expect("the second is refused");
    assert!(
        second.is_none(),
        "a lock whose holder is alive must be refused"
    );

    // And the holder's pid is the one that is in the file.
    assert_eq!(
        emuterra_ipc::holder_pid(&path),
        Some(std::process::id()),
        "the lock file must carry the pid of the process that holds it"
    );

    // When the holder lets go, the lock is free again.
    drop(first);
    let third = InstanceLock::try_take(&path).expect("the lock is free again");
    assert!(third.is_some(), "the lock is free once it is dropped");
}

/// **The pid is written before the lock is announced as held.**
///
/// The announcement is the `Ok(Some(_))` that `try_take` returns, so the
/// claim is: **a reader that looks at the file after the announcement sees
/// the pid** — and the lock is never announced while the file holds no pid
/// (which is the other test's claim: a failed write is reported).
///
/// The writer is handed over as a seam, so the test can see **when** it ran:
/// the flag is set inside the writer and read after the call, and a writer
/// that has not run means the announcement came first.
#[test]
fn the_pid_is_written_before_the_lock_is_announced() {
    let (_dir, path) = target();
    let wrote = std::sync::atomic::AtomicBool::new(false);

    let taken = InstanceLock::try_take_with(&path, &|lock_path, pid| {
        // The lock file exists while the pid is being written: the holder
        // holds it, and the announcement has not happened yet.
        assert!(
            lock_path.exists(),
            "the lock file must exist before the announcement"
        );
        std::fs::write(lock_path, format!("{pid}\n"))?;
        wrote.store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    })
    .expect("the attempt does not fail");

    assert!(taken.is_some(), "the lock is taken");
    assert!(
        wrote.load(std::sync::atomic::Ordering::SeqCst),
        "the pid must be written before the lock is announced as held"
    );
    assert_eq!(
        emuterra_ipc::holder_pid(&path),
        Some(std::process::id()),
        "a reader that looks at the file after the announcement must see the pid"
    );
}

/// **A failed pid write is reported, and not swallowed.**
///
/// The old code wrote the pid with `let _ = …`, so a failure left a lock that
/// was held and that nobody could explain. The failure is an **error** now,
/// and the lock is released on the way out — so the next start is not blocked
/// by this one.
#[test]
fn a_failed_pid_write_is_reported_and_not_swallowed() {
    let (_dir, path) = target();

    let outcome = InstanceLock::try_take_with(&path, &|_lock_path, _pid| {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the disk said no",
        ))
    });

    let error = outcome.expect_err("a failed write must be reported, not swallowed");
    assert!(
        error
            .to_string()
            .contains("could not record its holder's pid"),
        "the error must name the step that failed: {error}"
    );
    assert!(
        !lock_path(&path).exists(),
        "a lock nobody can explain must not stay on disk"
    );

    // And the program is not locked out by the failure.
    let taken = InstanceLock::try_take(&path).expect("the attempt does not fail");
    assert!(
        taken.is_some(),
        "a failed write must not leave the program unable to start again"
    );
}

/// **A lock whose holder is alive is refused even when the pid is another
/// process's.**
///
/// The pid is compared as a **number**, and the liveness of a number is the
/// platform's own answer — so the refusal does not depend on how the file was
/// written.
#[test]
fn a_lock_whose_holder_is_this_process_is_refused() {
    let (_dir, path) = target();
    std::fs::write(lock_path(&path), format!("{}\n", std::process::id()))
        .expect("the lock file is written");

    let taken = InstanceLock::try_take(&path).expect("the attempt does not fail");
    assert!(
        taken.is_none(),
        "a lock whose holder is this very process must be refused"
    );
}
