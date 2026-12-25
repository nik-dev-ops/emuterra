//! Concurrent settings write: two writers of the same file must not erase each
//! other.
//!
//! Every test carries the same shape of claim: **what is written to disk after
//! `Settings::update` must contain all the changes**, regardless of which one
//! was first. `Settings::update` therefore holds an exclusive lock (`FileLock`
//! from `emuterra-fsutil`, re-exported here as `emuterra_session::FileLock`)
//! around the whole read-modify-write.
//!
//! The plan prescribed five tests; this file has fourteen. Besides 4b, 8, 9, 10,
//! 11 and 12 there is also **5b** (`a_write_under_a_foreign_lock_is_rejected`) —
//! the new public surface `save_under_lock` carries a claim of its own. The two
//! from the plan (`two_sequential_updates_do_not_overwrite_each_other` and
//! `an_invalid_key_does_not_create_a_file`) **do not fail on the old logic**,
//! and that is written in their comments — they pin the contract, not a bug; the
//! second part of test 5 still distinguishes "validation before the lock" from
//! "lock, then validation".

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::{lock_options, ConfigError, FileLock, LockOptions, Settings};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn tmp() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// The lock policy from the schema, with a **shortened** wait: the values are
/// read from the schema, not from numbers written in the test. The argument
/// shortens only the waiting — the thing the test must not wait for; the
/// threshold value still waits from the schema.
fn lock_opts(wait_ms: u64) -> LockOptions {
    LockOptions {
        wait_ms,
        ..lock_options(&Settings::default())
    }
}

/// An error from `emuterra-fsutil` as a `ConfigError` — the same conversion
/// `Settings::update` does with `?`.
///
/// Why a call is needed here instead of `unwrap_err()`: `FileLock::acquire_with`
/// returns `FsError` (that crate knows neither the schema nor the CLI), while the
/// claim of this file is a `ConfigError::LockHeld` — **exit 8**, "retry". A test
/// that claimed about `FsError` would cover nothing the user sees.
fn lock_error(r: Result<FileLock, emuterra_fsutil::FsError>) -> Result<FileLock, ConfigError> {
    r.map_err(ConfigError::from)
}

fn int_of(s: &Settings, key: &str) -> i64 {
    s.get(key)
        .and_then(|v| v.as_integer())
        .unwrap_or_else(|| panic!("key `{key}` is not an int: {:?}", s.get(key)))
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn leftovers(dir: &Path) -> Vec<String> {
    names_in(dir)
        .into_iter()
        .filter(|n| n.ends_with(".tmp") || n.ends_with(".lock"))
        .collect()
}

/// Moves the file modification time into the past — the old lock is made by a
/// process that disappeared (`SIGKILL`), not by another live process.
fn backdate(path: &Path, by: Duration) {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("this test created the lock");
    let older = std::time::SystemTime::now() - by;
    f.set_times(std::fs::FileTimes::new().set_modified(older))
        .expect("mtime is changeable (system file, unix permissions 0600)");
}

/// Whether a diagnostic **names** `path`.
///
/// A path inside the user's home is abbreviated to `~/...` by `display_path`, and on
/// Windows `tempfile::tempdir()` is inside home (`~/AppData/Local/Temp/...`) while on
/// Linux `/tmp` is not. Demanding the full path is therefore a statement about the
/// **platform**: this test failed on a real Windows machine against a message that
/// did name the file.
///
/// Named `names_the_file` rather than `names`, because this file already has two
/// unrelated `names` (`names_in`, and one over a `BookmarkStore`) and a third
/// meaning of a common word is how the wrong one gets called.
fn names_the_file(msg: &str, path: &std::path::Path) -> bool {
    msg.contains(path.to_string_lossy().as_ref())
        || msg.contains(&emuterra_session::display_path(path))
}
/// **Test 1.** The contract: two **sequential** `update` calls do not overwrite
/// each other — after the second call both values are on disk.
///
/// This test deliberately **does not fail on the old logic**: the old
/// `load` → `set` → write worked correctly for sequential calls (the second
/// `load` sees the first write), so it does not distinguish the old from the new
/// `update` except that the old version has no `Settings::update` at all. The
/// discriminators are tests 2, 3, 4, 6 and 7.
#[test]
fn two_sequential_updates_do_not_overwrite_each_other() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    Settings::update(&p, "transfer.max_files", "16").unwrap();
    Settings::update(&p, "transfer.max_channels", "16").unwrap();

    let s = Settings::load(&p).unwrap();
    assert_eq!(int_of(&s, "transfer.max_files"), 16, "first update");
    assert_eq!(
        int_of(&s, "transfer.max_channels"),
        16,
        "the second update must not erase the first"
    );
}

/// **Test 2.** The second writer changes the file **between** the first writer's
/// read and write. Without a lock the first writer ends up overwriting the file
/// with the state it read before the foreign change, so the second writer's
/// change vanishes without an error and without a trace.
///
/// The scene is given, not provoked: the main thread holds the lock (it is
/// "process A" at the moment it holds the file), in a second thread
/// `Settings::update` runs ("process B"), and meanwhile the first writer writes
/// its own key and releases the lock. The claim is twofold: while the lock is
/// foreign, B **writes nothing**, and after A's write B's change must survive on
/// disk.
///
/// The file is immediately given a larger wait budget because B waits under
/// that condition: with the default 5 s this test would depend on disk speed
/// under parallel test runs.
#[test]
fn update_stays_atomic_when_the_file_changes_in_between() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    std::fs::write(&p, "[general]\nlock_wait_ms = 20000\n").unwrap();

    // 5 000 ms is the default value of `general.lock_wait_ms` — the `acquire`
    // that stood here read `Settings::default()`, not the file the test is
    // writing right now.
    let lock =
        FileLock::acquire_with(&p, lock_opts(5_000)).expect("the first writer holds the lock");
    // A reads the file before B's change — this is the state the old logic
    // overwrites.
    let mut a = Settings::load(&p).unwrap();

    let b_path: PathBuf = p.clone();
    let b = std::thread::spawn(move || Settings::update(&b_path, "transfer.max_channels", "16"));

    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !std::fs::read_to_string(&p)
            .unwrap()
            .contains("max_channels"),
        "`update` may only write once it gets the lock; while another writer \
         holds it there is no B change on disk: {:?}",
        names_in(d.path())
    );

    // A finishes with its own key — under the lock it already holds. `save` is
    // `pub(crate)` (an unconditional writer is a lost change), so the public way
    // is `save_under_lock`, which checks that the lock is for `p`.
    a.set("transfer.max_files", "16").unwrap();
    a.save_under_lock(&p, &lock).unwrap();
    drop(lock);

    b.join().unwrap().expect("B does not wait forever");

    let s = Settings::load(&p).unwrap();
    assert_eq!(
        int_of(&s, "transfer.max_files"),
        16,
        "A's change is on disk"
    );
    assert_eq!(
        int_of(&s, "transfer.max_channels"),
        16,
        "B's change must not vanish: it was in flight while A was rewriting the file"
    );
}

/// **Test 3.** A write that fails **does not leave the lock**, and the file that
/// is being changed stays untouched.
///
/// The failure is provoked by making the **temporary** file — the name with the
/// PID, which `save` cannot otherwise compute — a directory: `create_owner_only`
/// then fails (`EISDIR`), while `settings.toml` is valid and readable. This is
/// the only way to make a write fail **after** loading under the lock: a target
/// that is a directory is no longer usable as an obstacle, because `update` now
/// reports such a path as `Unreadable` **before** taking the lock (see
/// `update_does_not_overwrite_a_file_it_cannot_read`), so the lock is never
/// reached at all.
#[test]
fn the_lock_is_released_if_the_write_fails() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    std::fs::write(&p, "[transfer]\nmax_files = 4\n").unwrap();
    let obstacle = format!("settings.toml.{}.tmp", std::process::id());
    std::fs::create_dir(d.path().join(&obstacle)).unwrap();

    let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
    assert!(
        matches!(e, ConfigError::Io(_)),
        "the failed write must return a typed error: {e:?}"
    );
    assert!(
        !FileLock::lock_path(&p).exists(),
        "the lock stays after an unsuccessful write — the next `config set` would wait \
         the full `lock_wait_ms` and fail"
    );
    assert_eq!(
        int_of(&Settings::load(&p).unwrap(), "transfer.max_files"),
        4,
        "the unsuccessful write `max_files = 16` did not replace the file"
    );
    assert_eq!(
        names_in(d.path()),
        vec!["settings.toml".to_string(), obstacle.clone()],
        "the unsuccessful write leaves no temporary file; the directory at the temporary \
         file path was the obstacle, not our leftover: {:?}",
        names_in(d.path())
    );
}

/// **Test 4.** An old lock (the process died) is taken over after the threshold
/// from the schema, and a fresh lock is not taken over — it is waited out and an
/// error is returned.
///
/// The threshold is not hardcoded: the test takes `general.lock_stale_ms` from
/// the schema, and creates the "old" lock itself by moving `mtime` into the
/// past.
#[test]
fn a_stale_lock_is_taken_over_after_the_threshold() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let lock_path = FileLock::lock_path(&p);

    // A fresh lock: it is waited out, but not taken over.
    let held = FileLock::acquire_with(&p, lock_opts(150)).unwrap();
    let e = lock_error(FileLock::acquire_with(&p, lock_opts(150))).unwrap_err();
    assert!(
        matches!(e, ConfigError::LockHeld { .. }),
        "a fresh lock is not taken over: {e:?}"
    );
    // The file the second writer just took must **stay** on disk while that
    // writer holds it. Between the error and `drop(held)` nothing would check
    // whether the lock is still foreign — an implementation that deleted it on
    // giving up would pass this test.
    assert!(
        lock_path.exists(),
        "the lock held by the second writer must stay on disk while it is held: {:?}",
        names_in(d.path())
    );
    drop(held);
    assert!(
        !lock_path.exists(),
        "the lock is released on `Drop`, after success and after failure alike"
    );

    // The same lock, but with an `mtime` older than the threshold: it is taken
    // over.
    let held = FileLock::acquire_with(&p, lock_opts(150)).unwrap();
    backdate(&lock_path, Duration::from_secs(60));

    let taken = FileLock::acquire_with(&p, lock_opts(150))
        .expect("a lock older than the threshold from the schema is taken over");
    // Proof that it was taken over and not merely deleted: the next call sees the
    // lock as taken again, so the owner is now this object.
    assert!(
        matches!(
            lock_error(FileLock::acquire_with(&p, lock_opts(0))),
            Err(ConfigError::LockHeld { .. })
        ),
        "a taken-over lock must block the next writer again"
    );
    drop(taken);
    drop(held);
    assert!(
        !lock_path.exists(),
        "after the take-over no owner leaves a lock file"
    );
}

/// **Test 4b.** The dead-lock threshold comes from `settings.toml`, not from the
/// code — same as `lock_wait_ms` in test 7.
///
/// This test exists because the value cannot be described as "something the
/// argument from the schema shortens": at `stale_ms = 0` every existing lock is
/// taken over, so claiming that the result does not depend on the setting would
/// have no basis. What *is* from the schema is **how long it waits** before the
/// take-over.
#[test]
fn the_dead_lock_threshold_comes_from_the_schema() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    // 100 ms from the schema; `mtime` moved back 1 s — the lock is more than ten
    // times older than the threshold from the file, so it is taken over at once.
    std::fs::write(&p, "[general]\nlock_stale_ms = 100\n").unwrap();

    let lock_path = FileLock::lock_path(&p);
    std::fs::write(&lock_path, "").unwrap();
    backdate(&lock_path, Duration::from_secs(1));

    let opts = lock_options(&Settings::load(&p).unwrap());
    assert_eq!(
        opts.stale_ms, 100,
        "the policy is read from the file the test itself wrote"
    );

    let start = std::time::Instant::now();
    let taken = FileLock::acquire_with(&p, opts)
        .expect("a lock older than the threshold from the schema is taken over");
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "the take-over took {:?} — the threshold was not taken from `settings.toml`",
        start.elapsed()
    );
    drop(taken);
    assert!(
        !lock_path.exists(),
        "a taken-over lock is released on `Drop`"
    );
}

/// **Test 8.** A lock we **cannot remove** does not cause an endless spin.
///
/// The situation is from real life, not contrived: `general.lock_stale_ms = 0`
/// (the default range, "take over every existing lock") means the dead-lock
/// branch has no natural exit. If the lock file on disk cannot be deleted — here
/// the lock path is occupied by a **directory**, and `remove_file` on a directory
/// fails every time (`EISDIR`) — the old loop did `let _ = remove_file(..)` then
/// `continue`, **without sleeping and without checking a deadline**: an endless
/// spin at 100 % CPU, in which `lock_wait_ms` stops being a bound and the user
/// gets nothing.
///
/// That is why the claim is not "the spin does not happen" (that would only show
/// up as a slow test), but **the call returns**: taking the lock must end with
/// `ConfigError::Io` in a reasonable time, and it must sleep between attempts
/// instead of spinning.
///
/// **Why `wait_ms` is not small here.** This test carries the most important claim
/// of the round (the loop has an exit), so it must not be the flimsiest test in
/// the file. The gap that would break it is exact: `MAX_STALE_REMOVE_FAILURES =
/// 3` gives an exit after three `POLL_INTERVAL` sleeps, that is after roughly
/// **75 ms**, and the wait budget is checked **before** every iteration. With the
/// old `wait_ms = 200` a machine that stalls 100 ms in the middle of the loop
/// would give `LockHeld` instead of `Io` — and the `assert` would fail because of
/// load, not because of a bug. The gap is now 266 times larger than the way to
/// the exit, and the claim "it is not a spin" rests on **how long taking the
/// lock takes**, not on which error variant happened first: `elapsed < 5 s` is the
/// claim that it returned, and the message checks that the message is about the
/// **reason** (`Io` and the name of the file being written), not about a foreign
/// lock.
#[test]
fn an_unremovable_lock_file_does_not_spin() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let lock_path = FileLock::lock_path(&p);
    std::fs::create_dir(&lock_path).unwrap(); // a directory occupies the lock path

    // 20000 ms is 266 × the way to the exit (~75 ms = 3 × `POLL_INTERVAL`) and 4000 ×
    // larger than the claim "taking the lock returns in under 5 s". Nobody waits 20 s:
    // the exit comes from the number of failed removals, not from the budget — measured
    // at 50 ms and under load (four `dd` streams in the background).
    let wait_ms = 20_000;
    let (tx, rx) = std::sync::mpsc::channel();
    let target = p.clone();
    let start = std::time::Instant::now();
    std::thread::spawn(move || {
        // `let _ =` deliberately: when this thread spins forever (the old logic),
        // the test has already panicked at `recv_timeout`, so a `SendError` would only
        // fall into the message about the real problem.
        let e = lock_error(FileLock::acquire_with(
            &target,
            LockOptions {
                wait_ms,
                stale_ms: 0,
            },
        ));
        tx.send((e, start.elapsed())).ok();
    });

    // Instead of `join` with an endless wait: the old loop **would never have
    // returned** control, so the test would depend on an external test-runner limit
    // instead of failing with a message that says what is wrong.
    let (e, elapsed) = rx
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| {
            panic!(
                "taking the lock did not return in 10 s with a budget of {wait_ms} ms — a lock \
                 that cannot be removed causes an endless loop instead of reporting the reason"
            )
        });

    assert!(
        matches!(&e, Err(ConfigError::Io(_))),
        "a lock that cannot be removed must return `Io` with a reason, not wait \
         until the budget runs out and report a foreign lock (the budget is {wait_ms} ms, the exit comes \
         from `MAX_STALE_REMOVE_FAILURES`): {e:?}"
    );
    let message = e.unwrap_err().to_string();
    // The message names the file that is **written**, not the lock file: the user
    // does not know that `settings.toml.lock` exists, so that name tells them
    // nothing. The lock file name is here occupied by a directory, so a message
    // naming it would also be technically wrong.
    assert!(
        names_the_file(&message, &p),
        "the message must name the file that is being written: {message}"
    );
    assert!(
        !message.contains("settings.toml.lock"),
        "the user must not see the lock file name: {message}"
    );
    // **No sleep is required here, and requiring one was a Linux assumption.**
    //
    // `FileLock::acquire_with` retries only when `create_new` fails with
    // `AlreadyExists`. On Linux a **directory** at the lock path gives
    // `AlreadyExists`, so the loop runs, retries `MAX_STALE_REMOVE_FAILURES` times,
    // and sleeps `POLL_INTERVAL` between them. On Windows the same `create_new` gives
    // **`PermissionDenied` (os error 5)**, so the loop takes the "cannot create at
    // all" arm and returns on the **first** attempt — measured at 479.9 µs on a real
    // Windows machine, against this assertion.
    //
    // That is a difference in how the two platforms *classify the same mistake*, and
    // the Windows path is the better one: it says what is wrong immediately instead
    // of sleeping and re-probing a directory it cannot remove. So both platforms
    // assert what holds on both — an `Io` error, the target named, no lock-file
    // name — and the timing assertion below is the one that differs, each side
    // stating what its platform's classification makes true.
    //
    // The anti-spin guarantee is not lost: it belongs to a **contended** lock, where
    // `AlreadyExists` really is returned and the loop really does retry. That test is
    // `settings::the_lock_error_from_fsutil_reaches_lockheld_with_path_and_wait`, and
    // it passes on both platforms.
    #[cfg(unix)]
    assert!(
        elapsed >= Duration::from_millis(20),
        "taking the lock returned in {elapsed:?} without a single sleep — the loop spins \
         (`POLL_INTERVAL` is 25 ms, and the directory case really does return \
         `AlreadyExists` here)"
    );
    #[cfg(windows)]
    assert!(
        elapsed < Duration::from_secs(1),
        "the lock path is a directory, which Windows reports as `PermissionDenied`, so \
         the loop returns at once; it took {elapsed:?}, which is not at once"
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "taking the lock took {elapsed:?} — the wait budget of {wait_ms} ms is no longer \
         a bound, so the loop spins"
    );
    assert!(
        lock_path.is_dir(),
        "we did not touch the foreign lock file: {:?}",
        names_in(d.path())
    );
}

/// **Test 9.** `wait_ms` is a public `u64` and a direct caller can give it
/// `u64::MAX`. `Instant + Duration` on that **panics** (the result exceeds the
/// platform range), and the bound from the schema (600000) does not protect calls
/// from outside `Settings`. Here the deadline cannot expire, but taking the lock
/// must go through the same path and succeed.
#[test]
fn a_huge_wait_budget_does_not_panic() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let lock_path = FileLock::lock_path(&p);
    std::fs::write(&lock_path, "").unwrap();
    backdate(&lock_path, Duration::from_secs(60));

    let taken = FileLock::acquire_with(
        &p,
        LockOptions {
            wait_ms: u64::MAX,
            stale_ms: 0,
        },
    )
    .expect("`u64::MAX` ms must not panic (`Instant + Duration` overflows)");
    drop(taken);
    assert!(!lock_path.exists(), "the lock is released");
}

/// **Test 5.** Validation fails **before** any disk contact: not the file, not
/// the lock, not the temporary file — not even when another writer already holds
/// the lock.
///
/// The order this test guards: `update` must validate the key before anything
/// touches the disk. Without that, an unsuccessful `config set` leaves an empty
/// `settings.toml` and a lock nobody holds.
///
/// Why the second part (an `UnknownKey` pointer while another writer holds the
/// lock) matters: it is the only claim of this test that **does not fail on the
/// old logic** and does not fail on a new implementation that takes the lock
/// first. The order "lock, then validation" is a bug that bringing in the lock
/// introduced: a user with a typo would wait the full `lock_wait_ms` and get
/// "locked" instead of "no such key". The old logic had no lock, so it could not
/// get this wrong.
#[test]
fn an_invalid_key_does_not_create_a_file() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    let e = Settings::update(&p, "transfer.no_such_key", "1").unwrap_err();
    assert_eq!(
        e,
        ConfigError::UnknownKey {
            key: "transfer.no_such_key".into()
        }
    );
    assert!(
        !p.exists(),
        "unsuccessful validation does not create `settings.toml`"
    );
    assert_eq!(
        leftovers(d.path()),
        Vec::<String>::new(),
        "unsuccessful validation leaves neither a lock nor a temporary file: {:?}",
        names_in(d.path())
    );

    // While another writer holds the lock, a typo must still be a typo.
    let held = FileLock::acquire_with(&p, lock_opts(150)).unwrap();
    let start = std::time::Instant::now();
    let e = Settings::update(&p, "transfer.no_such_key", "1").unwrap_err();
    assert_eq!(
        e,
        ConfigError::UnknownKey {
            key: "transfer.no_such_key".into()
        },
        "validation goes before the lock: a typo must not lose 5 s to waiting and \
         report the wrong error"
    );
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "a wrong key waited {:?} — validation is after taking the lock",
        start.elapsed()
    );
    drop(held);
}

/// **Test 5b.** `save_under_lock` refuses to write under a lock that protects a
/// **different** file.
///
/// Why this exists: `save` is `pub(crate)` precisely because an unconditional
/// public writer is a lost change. Its public twin is
/// `save_under_lock`, but `lock_path` is public, so a valid `FileLock` can also
/// be held for a different file — and then the caller writes `settings.toml`
/// **without** the lock that protects it. Silently, without an error, exactly the
/// bug the lock is there to prevent.
#[test]
fn a_write_under_a_foreign_lock_is_rejected() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let other = d.path().join("path.txt");
    std::fs::write(&p, "[transfer]\nmax_files = 4\n").unwrap();

    let held = FileLock::acquire_with(&other, lock_opts(150)).unwrap();
    let mut s = Settings::load(&p).unwrap();
    s.set("transfer.max_files", "16").unwrap();

    let e = s.save_under_lock(&p, &held).unwrap_err();
    assert!(
        matches!(&e, ConfigError::Io(m) if m.contains("settings.toml") && m.contains("path.txt")),
        "the error must name both files — what is protected and what is written: {e:?}"
    );
    assert_eq!(
        int_of(&Settings::load(&p).unwrap(), "transfer.max_files"),
        4,
        "the rejected write did not replace the file"
    );

    // The same picture, the same lock, but **its** file: the guard does not block,
    // and writing any `Settings` into `path.txt` is legitimate behaviour of this
    // function.
    let empty = Settings::default();
    empty.save_under_lock(&other, &held).unwrap();
    assert!(
        other.exists(),
        "the lock is for `path.txt`, so writing that file must pass"
    );
    drop(held);
}

/// **Test 6.** Two independent threads, without any coordination, set
/// **different** keys. This is the scenario from the baggage description: two
/// processes at the same time read the same starting picture and both write —
/// without a lock exactly one loses its change.
///
/// With the lock each cycle is serial and each `update` reads the file only
/// under the lock, so the claim is safe in both directions; without the lock the
/// test fails when two cycles overlap, which happens at this number of attempts.
#[test]
fn concurrent_updates_from_two_threads_keep_both_changes() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    for _ in 0..20 {
        let pa = p.clone();
        let pb = p.clone();
        let a = std::thread::spawn(move || Settings::update(&pa, "transfer.max_files", "16"));
        let b = std::thread::spawn(move || Settings::update(&pb, "transfer.max_channels", "16"));
        a.join().unwrap().expect("thread A writes its key");
        b.join().unwrap().expect("thread B writes its key");
        let s = Settings::load(&p).unwrap();
        assert_eq!(int_of(&s, "transfer.max_files"), 16, "thread A's key");
        assert_eq!(int_of(&s, "transfer.max_channels"), 16, "thread B's key");
        std::fs::remove_file(&p).unwrap();
    }
}

/// **Test 7.** The wait policy comes from the schema, not from the code: a
/// `settings.toml` that asks for a short wait does **not** wait the default 5 s.
///
/// The test sees only the consequence — `update` fails fast, not after the default
/// wait — so the claim about the source of the value is verifiable by execution.
#[test]
fn the_wait_budget_comes_from_the_schema() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    std::fs::write(&p, "[general]\nlock_wait_ms = 100\n").unwrap();

    let held = FileLock::acquire_with(&p, lock_opts(150)).unwrap();
    let start = std::time::Instant::now();
    let e = Settings::update(&p, "transfer.max_files", "16").unwrap_err();
    let elapsed = start.elapsed();

    assert!(
        matches!(e, ConfigError::LockHeld { .. }),
        "the default wait budget is 5000 ms; with `lock_wait_ms = 100` \
         the error must come immediately: {e:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "the wait took {elapsed:?} — the value was not taken from `settings.toml`"
    );
    drop(held);
}

/// A store over `bookmarks.toml` in the given directory, with an **explicit**
/// `settings.toml` path from which the lock policy is read.
fn store(d: &Path, settings: &Path) -> BookmarkStore {
    BookmarkStore::with_settings(d.join("bookmarks.toml"), settings.to_path_buf())
}

fn bookmark(name: &str) -> Bookmark {
    Bookmark {
        name: name.to_string(),
        hostname: "10.0.0.1".to_string(),
        ..Bookmark::default()
    }
}

fn names(s: &BookmarkStore) -> Vec<String> {
    let mut v: Vec<String> = s.load().unwrap().iter().map(|b| b.name.clone()).collect();
    v.sort();
    v
}

/// **Test 10.** `bookmarks.toml` has the **same** lock as `settings.toml`.
///
/// `upsert`/`remove` had the same read-modify-write pattern that this file was
/// removing for settings: two processes (two windows, or a window and the command
/// line) read the same picture and both rewrite it with their own, so the second
/// silently erases the first change. The test is the same as test 6 only over a
/// different file, because it is the same bug.
#[test]
fn two_threads_upserting_at_the_same_time_keep_both_bookmarks() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let s = store(d.path(), &p);

    for _ in 0..10 {
        let ka = BookmarkStore::with_settings(s.path.clone(), p.clone());
        let kb = BookmarkStore::with_settings(s.path.clone(), p.clone());
        let a = std::thread::spawn(move || ka.upsert(bookmark("a")));
        let b = std::thread::spawn(move || kb.upsert(bookmark("b")));
        a.join().unwrap().expect("thread A writes its bookmark");
        b.join().unwrap().expect("thread B writes its bookmark");
        assert_eq!(
            names(&s),
            vec!["a".to_string(), "b".to_string()],
            "without a lock exactly one thread loses its change"
        );
        std::fs::remove_file(&s.path).unwrap();
    }
}

/// **Test 11.** An unsuccessful bookmark write **releases the lock**, and in the
/// same way as for `settings.toml`: the failure is provoked by a directory at the
/// temporary file path (`create_owner_only` fails, `rename` does not finish), so
/// it is claimed that no lock file remains and that the old content stays
/// untouched.
#[test]
fn the_bookmark_lock_is_released_if_the_write_fails() {
    let d = tmp();
    let p = d.path().join("settings.toml");
    let s = store(d.path(), &p);
    s.upsert(bookmark("old")).unwrap();
    let pre = std::fs::read_to_string(d.path().join("bookmarks.toml")).unwrap();
    let obstacle = format!("bookmarks.toml.{}.tmp", std::process::id());
    std::fs::create_dir(d.path().join(&obstacle)).unwrap();

    let e = s.upsert(bookmark("new")).unwrap_err();
    assert!(
        e.to_string().contains("bookmarks.toml"),
        "the message names the file that is being written: {e}"
    );
    assert!(
        !FileLock::lock_path(&s.path).exists(),
        "the lock stays after an unsuccessful write — the next writer would wait the full budget"
    );
    assert_eq!(
        std::fs::read_to_string(d.path().join("bookmarks.toml")).unwrap(),
        pre,
        "an unsuccessful write must not replace `bookmarks.toml`"
    );
}

/// **Test 12.** The lock policy for `bookmarks.toml` comes from the **settings**,
/// not from the code: a `settings.toml` with `lock_wait_ms = 100` gives a fast
/// error, while the default 5 s would not.
///
/// The policy is read from `settings.toml` and not from the bookmarks themselves
/// because `bookmarks.toml` is a different file: the wait times are settings, so
/// they cannot live in a file that describes hosts.
#[test]
fn the_lock_policy_for_bookmarks_comes_from_the_schema() {
    let d = tmp();
    let settings = d.path().join("settings.toml");
    std::fs::write(&settings, "[general]\nlock_wait_ms = 100\n").unwrap();
    let s = store(d.path(), &settings);

    // A foreign lock over the same file, held by this test.
    let held = FileLock::acquire_with(&s.path, lock_opts(150)).unwrap();
    let start = std::time::Instant::now();
    let e = s.upsert(bookmark("a")).unwrap_err();
    let elapsed = start.elapsed();

    assert!(
        e.to_string().contains("bookmarks.toml"),
        "the message names the file that is being written: {e}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "it waited {elapsed:?} — `general.lock_wait_ms` was not applied to bookmarks"
    );
    drop(held);
    assert!(
        !FileLock::lock_path(&s.path).exists(),
        "the lock is released, and a foreign writer leaves no lock file"
    );
}

/// **A batch holds the lock across its whole write.** The Settings page commits
/// three pending values with one call (`Settings::update_many`), and a writer on
/// another thread changes one key of the same file at the same time. A batch that
/// took the lock **per key** would read the file once per key and lose the other
/// writer's change between two of its own writes; the batch is one read → change →
/// write, so all three keys are on disk afterwards.
///
/// The race runs twenty times, like `concurrent_updates_from_two_threads_keep_both_changes`:
/// a race that passes once proves nothing.
#[test]
fn a_batch_and_another_writer_keep_all_their_keys() {
    let d = tmp();
    let p = d.path().join("settings.toml");

    for _ in 0..20 {
        let pa = p.clone();
        let pb = p.clone();
        let a = std::thread::spawn(move || {
            Settings::update_many(
                &pa,
                &[
                    ("transfer.max_files".to_string(), "16".to_string()),
                    ("ui.sidebar_width".to_string(), "400".to_string()),
                ],
            )
        });
        let b = std::thread::spawn(move || Settings::update(&pb, "transfer.max_channels", "16"));
        let outcomes = a.join().unwrap().expect("thread A writes its batch");
        assert_eq!(outcomes.len(), 2);
        b.join().unwrap().expect("thread B writes its key");

        let s = Settings::load(&p).unwrap();
        assert_eq!(
            int_of(&s, "transfer.max_files"),
            16,
            "the batch's first key"
        );
        assert_eq!(
            int_of(&s, "ui.sidebar_width"),
            400,
            "the batch's second key"
        );
        assert_eq!(
            int_of(&s, "transfer.max_channels"),
            16,
            "the other writer's key survives the batch"
        );
        std::fs::remove_file(&p).unwrap();
    }
}
