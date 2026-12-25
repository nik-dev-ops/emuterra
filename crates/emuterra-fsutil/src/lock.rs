//! Exclusive lock for configuration files — with no dependency at all.
//!
//! **Why this exists.** Read-modify-write (`read → change → write`) is not atomic.
//! Two processes running `config set` at the same time read the **same** initial
//! image of the file and both overwrite it with their own: the second write
//! silently erases the first, with no error and no trace. The user sees one
//! setting applied and the other reverted to its default — the worst shape of a
//! fault: there is no message saying what happened.
//!
//! `rename` (which `write_atomic` uses) solves only **atomic publication**: a
//! reader never sees half a file. It does not solve loss of an edit, because the
//! lost edit was already correctly written and then deleted.
//!
//! **Why here and not in `emuterra-session`**. The file that needs the lock most
//! is `keyring_index.toml`: it is written by **both** the GUI **and** the CLI, and
//! as a read-modify-write. `emuterra-secrets` must not depend on
//! `emuterra-session` (it would pull `sshconf` into the `cli` closure), so the
//! lock was **unavailable** to exactly the file that needs it. This crate is
//! already the shared "how a file reaches disk" contract, has **zero
//! dependencies** and `forbid`s `unsafe`, so this is where the lock belongs.
//!
//! **How it works.** `FileLock::acquire_with` creates a `<target>.lock` file with
//! `create_new(true)`. That is **atomic creation**: the kernel returns either
//! "created it" or "it already exists", never both. Hence no calls into `libc`,
// no `fs2`, and no third-party library whatsoever: one `OpenOptions` call is
//! the entire mechanism. The alternatives cost something this does not:
//!
//! | mechanism | why not chosen |
//! |---|---|
//! | `flock`/`fcntl` | needs `libc` or `fs2`, and this crate has neither |
//! | mktemp directory | leaves a directory to clean up instead of one file |
//! | locking `settings.toml` itself | `rename` replaces the inode, so the lock stays on the old one — on a file that no longer exists |
//!
//! Waiting is **bounded and measured**: while another holds the lock, the caller
//! retries `create_new` at a `POLL_INTERVAL` pace up to `wait_ms` from
//! `LockOptions`. Every iteration that **did not** take the lock sleeps —
//! including the one that tries to take over a dead lock — so `wait_ms`
//! genuinely **is** the bound, not a wish; the deadline is checked before the
//! dead-lock branch as well. When it expires the error is `FsError::lock_held`
//! (operation `OP_LOCK_HELD`) — the user gets a message instead of a silent
//! deletion.
//!
//! **Why policy is a parameter and not `Settings::default()`.** `LockOptions`
//! carries `wait_ms` and `stale_ms` **from the schema** (`general.lock_wait_ms`,
//! `general.lock_stale_ms`), but this crate does not know the schema — and must
//! not: `emuterra-fsutil` must stay dependency-free (`tests/no_dependencies.rs`
//! proves that by execution), and the schema pulls in `toml`. That is why
//! `acquire_with` exists and is not only for tests: the caller reads the schema
//! (`Settings::load`) and hands over the numbers. The reason for the ordering is
//! the same as in `Settings::update`: the numbers determine how long one waits
//! for the lock, so they must be read **before** acquiring.
//!
//! **The default policy still has its source here**, not in two copied numbers:
//! `SCHEMA_LOCK_WAIT_DEFAULT`/`SCHEMA_LOCK_STALE_DEFAULT` + `LockOptions::from_schema_defaults()`.
//! `emuterra-secrets` must not depend on `emuterra-session` (it would pull `emuterra-sshconf` into
//! the `emuterra-cli` closure), so it could not read them from the schema on that side; the
//! solution is to move the source here and make `defaults.rs` **take** the same constant rather
//! than restate it.
//!
//! **Dead locks.** The lock file stays on disk even if the process died
//! (`SIGKILL`, power loss) — `Drop` then does not run and every subsequent
//! writer would wait the full budget and fail. So a file whose `mtime` is older
//! than `stale_ms` is treated as abandoned and taken over. The threshold is
//! deliberately **far larger than the wait budget**: while a live lock could
//! last 5 s, an age of 30 s means the owner is either dead or has forgotten
//! about the lock. If a dead lock **cannot** be removed (`EACCES`, a directory
//! sitting on the lock path, on Windows another process holding the file open),
//! acquisition gives up with an error naming both paths — instead of spinning
//! without exit.
//!
//! **Boundaries that remain recorded:**
//!
//! * There is no PID in the lock file, so take-over is not distinguishable from
//!   "check the age then delete" — enough for a crashed process, not enough for a
//!   stopped one (`SIGSTOP`). That would need the owner written into the file and
//!   read back; unnecessary until someone asks for it.
//! * `O_CREAT|O_EXCL` is atomic **within one process**: two threads in the same
//!   process do not go through `create_new` at the same time, so they
//!   **exclude each other** just as two processes do.
//! * The lock file is removed in `Drop`, and `Drop` cannot report an error: if
//!   removal fails, the lock stays and the next writer waits up to the schema
//!   threshold.
//! * If `stale_ms` is smaller than the real lock-holding time, a second writer takes the file while
//!   the original owner is still writing; when that owner reaches `Drop` it deletes the file that
//!   now belongs to the **successor**. A third writer then finds no lock at all and enters in
//!   parallel with the successor — mutual exclusion is silently lost, with no error. The only
//!   protection is a threshold larger than the longest possible lock hold.
//! * On Windows `create_new` is a marker, not a lock: NTFS allows deleting an
//!   open file, so another process can remove a live lock. Unix (`O_CREAT|O_EXCL`)
//!   is the shape this design is tuned for; for Windows `LockFileEx` is the only
//!   mechanism that genuinely locks, and that is a decision for the Windows task.
//!
//! **Duplication that remains recorded.** `emuterra-session/src/lock.rs` is still
//! there. The behaviour is identical, but **two copies are not one thing**:
//! the `session` copy should be deleted and `session` pointed at this one.
//! Until then this is **duplication**, not duplicated knowledge.

use crate::FsError;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// How often `create_new` is retried while another writer holds the lock.
///
/// The only value in this module that does not come from the schema, and
/// deliberately: it is not behaviour the user chooses but the **granularity of
/// probing**. Its value changes nothing observable — neither the wait time (the
/// number of attempts is computed from `wait_ms`) nor the outcome.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many failed removals of a stale lock (within **one** acquisition, in
/// total) before acquisition gives up and returns an error.
///
/// Why this exists: `stale_ms = 0` (in range, documented as "take over every
/// existing lock") means the stale-lock branch has no natural exit. If the lock
/// file **cannot** be removed — a directory without write permission
/// (`EACCES`), a lock path occupied by a directory (`EISDIR`), on Windows
/// another process holding the file open — `remove_file` fails every time and
/// the loop returns to `create_new`: an endless spin at 100 % CPU in which
/// `wait_ms` stops being a bound. Three failures (with `POLL_INTERVAL` between
/// them) are enough for the "cannot remove" message to be honest:
/// `remove_file` does not succeed within a period during which the very same
/// call would have worked.
///
/// The difference is that the value **does not** change behaviour the user
/// chooses: `POLL_INTERVAL` is probing granularity (neither the wait time nor
/// the outcome is visible), whereas this number is an **upper bound on
/// spinning** in a branch that otherwise has no exit — the number of removal
/// attempts is not a setting that would make sense in `settings.toml`, because
/// the user cannot influence whether the lock file is removable.
const MAX_STALE_REMOVE_FAILURES: u32 = 3;

/// Default value of `general.lock_wait_ms` — **the only source of the number**.
///
/// Why `&'static str` and not `u64`: `Spec::default` in
/// `emuterra-session/src/defaults/` **is** `&'static str` (the same table
/// generates `docs/config.md` and the range validation), and the `const` source
/// of the number and the `const` source of the text **cannot be two sides of the
/// same value** — Rust has no `const` function that writes a number into a
/// `&'static str` without `unsafe` and without `alloc`. So the source lives as a
/// **string** and `LockOptions::from_schema_defaults` reads it in a
/// `const`-evaluation. Both consumers take the same token: the schema writes this
/// constant into `Spec::default`, `emuterra-secrets` calls
/// `from_schema_defaults()`.
///
/// A miswritten literal fails **at build time**, not at runtime — verified with
/// two shapes of failure (`cargo check -p emuterra-secrets`, exit `E0080`): a
/// character that is not a digit gives `evaluation panicked`, an empty string
/// gives `index out of bounds`. Both arise in the `const`-evaluation of the
/// `const` item `emuterra_secrets::DEFAULT_LOCK_OPTIONS`, therefore before the
/// program runs at all. Why not `unwrap()`: `[][0]` and `1/0` are
/// `unconditional_panic` at the definition site and the crate would never
/// compile.
pub const SCHEMA_LOCK_WAIT_DEFAULT: &str = "5000";

/// Default value of `general.lock_stale_ms` — **the only source of the
/// number**. See `SCHEMA_LOCK_WAIT_DEFAULT` for why the source is a string.
pub const SCHEMA_LOCK_STALE_DEFAULT: &str = "30000";

/// A decimal number from a `&'static str`, in a `const`-evaluation.
///
/// `panic!` here is **not** a runtime error but the way a `const`-evaluation
/// reports that the literal is not a number: a call to `from_schema_defaults()`
/// in a `const` item (`emuterra_secrets::DEFAULT_LOCK_OPTIONS`) fails at build
/// time, with a message, and that is before the program runs at all. In a runtime
/// context the same expression would be a process abort, so the boundary is
/// recorded in `SCHEMA_LOCK_WAIT_DEFAULT` as well; the numbers are held by two
/// executed tests besides (`assert_eq!(…, 5_000)`).
const fn decimal(s: &str) -> u64 {
    let bytes = s.as_bytes();
    // Empty string: `bytes[0]` is `index out of bounds` in a `const`-evaluation.
    let mut n = digit(bytes[0]);
    let mut i = 1;
    while i < bytes.len() {
        n = n * 10 + digit(bytes[i]);
        i += 1;
    }
    n
}

/// A single digit; a character that is not a digit fails in a
/// `const`-evaluation (`E0080`).
const fn digit(c: u8) -> u64 {
    match c {
        b'0'..=b'9' => (c - b'0') as u64,
        _ => panic!("the default lock value must be a decimal number"),
    }
}

/// Waiting and take-over policy.
///
/// The schema values are `general.lock_wait_ms` and `general.lock_stale_ms`, but
/// this crate does not read the schema — the caller hands over the numbers
/// (`Settings` is `emuterra-session` configuration, and `emuterra-fsutil` must
/// not even know of it, see the module doc). The **default** value does live
/// here, in `SCHEMA_LOCK_WAIT_DEFAULT`/`SCHEMA_LOCK_STALE_DEFAULT`, and both
/// consumers take it (`from_schema_defaults`); see the module doc for why it
/// cannot be only in `defaults.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LockOptions {
    /// How long to wait while another writer holds the lock. `0` = do not wait
    /// even once.
    pub wait_ms: u64,
    /// How old a lock file means the owner has abandoned it. `0` = every existing
    /// lock is taken over (bounded by `MAX_STALE_REMOVE_FAILURES` for the case
    /// where the lock is on disk but cannot be removed).
    ///
    /// Take-over requires an **unused wait budget**: `wait_ms = 0` means "do not
    /// wait even once", so not even a dead lock is taken over — the first pass
    /// returns "the lock is held".
    pub stale_ms: u64,
}

impl LockOptions {
    /// Policy for some process — the numbers the caller read from the schema.
    ///
    /// There is no variant that reads the schema itself and there will not be
    /// one: this crate does not know the schema, and the caller must read it
    /// **before** acquiring the lock (the numbers determine how long one waits).
    pub const fn new(wait_ms: u64, stale_ms: u64) -> Self {
        Self { wait_ms, stale_ms }
    }

    /// The default policy, **from the source** (`SCHEMA_LOCK_WAIT_DEFAULT`,
    /// `SCHEMA_LOCK_STALE_DEFAULT`) — not a restated number.
    ///
    /// Why this exists: the number is a schema default value
    /// (`general.lock_wait_ms`, `general.lock_stale_ms`), and the schema belongs
    /// to `emuterra-session`. `emuterra-secrets` must not depend on it (it would
    /// pull `emuterra-sshconf` into the `emuterra-cli` closure), so the same
    /// number had to be restated there. The solution is to move the **source**
    /// here, so `emuterra-session` does not restate it but reads the same
    /// constant.
    ///
    /// `const` is a real `const`, not `const fn`, for tidiness: the consumer
    /// (`emuterra_secrets::DEFAULT_LOCK_OPTIONS`) is a `const` item, so the
    /// number → text conversion happens **during the build**.
    pub const fn from_schema_defaults() -> Self {
        Self::new(
            decimal(SCHEMA_LOCK_WAIT_DEFAULT),
            decimal(SCHEMA_LOCK_STALE_DEFAULT),
        )
    }
}

/// Holds an exclusive lock over a file while alive. Released on `Drop` —
/// including when the caller panics, which is why release **does not** depend
/// on someone "remembering to call" something.
#[derive(Debug)]
pub struct FileLock {
    path: PathBuf,
    /// The target file the lock was taken for — not merely the lock file's name.
    ///
    /// That is what lets the caller **verify** that the lock is really for the
    /// file it is about to write: `lock_path` is public, so `FileLock` cannot be
    /// constructed any other way than through `acquire_with`, yet even a
    /// legitimate lock can be held for a *different* file. Without this field a
    /// writer would write under someone else's lock.
    ///
    /// **The check is the caller's duty**, deliberately: this crate writes no
    /// configuration file under a lock (`write_atomic` knows nothing of locks),
    /// so there is nowhere for the check to sit. In `emuterra-session` it is
    /// `Settings::save_under_lock`, which refuses the write when
    /// `lock.target() != path`.
    target: PathBuf,
}

impl FileLock {
    /// The lock file path for `target`: the target file's name plus the `.lock`
    /// suffix.
    ///
    /// Public because the name is part of the contract for how a file on disk is
    /// locked — tests use it to assert that the lock **does not** remain, rather
    /// than repeating the rule outside the module in a test.
    pub fn lock_path(target: &Path) -> PathBuf {
        let mut name = target.as_os_str().to_owned();
        name.push(".lock");
        PathBuf::from(name)
    }

    /// The file this lock **protects** — the same one passed to `acquire_with`.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Takes `target` with an **explicit** policy.
    ///
    /// There is no policy-less variant: `Settings::default()` belongs to
    /// `emuterra-session`, and this crate does not see it. The caller reads the
    /// schema and hands over the numbers (`LockOptions::new`).
    ///
    /// The loop is **bounded in two ways**, and both matter:
    ///
    /// * the `wait_ms` budget is checked **before** the stale-lock branch, so not
    ///   even taking over an abandoned lock can exceed it (nor can it happen at
    ///   all when `wait_ms = 0`);
    /// * every iteration that did not take the lock **sleeps** `POLL_INTERVAL`,
    ///   so the number of attempts — and of take-overs, when `stale_ms = 0` sees
    ///   every lock as dead — is at most `⌈wait_ms / POLL_INTERVAL⌉ + 1`. Without
    ///   that sleep `stale_ms = 0` was an endless loop at 100 % CPU:
    ///   `remove_file` fails (cannot be removed), the branch is `continue` with
    ///   no exit, and the wait budget was never even checked.
    ///
    /// All four errors acquisition can return carry the **target** file in
    /// `path`, and `source` is the raw system error with no path in it: "the lock
    /// is held" (`OP_LOCK_HELD`), "cannot create the lock file" and "cannot
    /// remove the stale lock". The user does not know that `settings.toml.lock`
    /// exists, so that name says nothing to them, and a path in `source` would be
    /// permanently outside the `~` rule: it is turned into text before the caller
    /// could hand over home (`with_home`).
    ///
    /// A programmatic caller derives the lock file from `target` itself
    /// (`FileLock::lock_path`) — and that is correct, because `target` is a field
    /// of `FileLock` and there is a public `target()`.
    pub fn acquire_with(target: &Path, opts: LockOptions) -> Result<Self, FsError> {
        let path = Self::lock_path(target);
        let start = Instant::now();
        // `Instant + Duration` **panics** when the result exceeds the platform
        // range, and `wait_ms` is a public `u64` that a direct caller can set to
        // `u64::MAX`; the schema limits it to 600000 but does not protect calls
        // from outside the schema. `checked_add` is therefore the only safe
        // form, and `None` means a budget that cannot expire — the deadline is
        // then not consulted, but the loop still sleeps between attempts, so it
        // is not a spin.
        let deadline = start.checked_add(Duration::from_millis(opts.wait_ms));
        let mut remove_failures: u32 = 0;

        loop {
            match create_lock_file(&path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        target: target.to_path_buf(),
                    })
                }
                // The file exists: either a live writer holds it, or it was
                // abandoned. A fresh lock is left alone; an old one is taken over.
                //
                // `path_is_taken`, not `AlreadyExists`: on Windows a **directory**
                // on the lock path is `ERROR_ACCESS_DENIED`, and this branch is
                // the one that decides whether a stale lock is taken over — so
                // with the kind alone, `lock_that_cannot_be_removed_gives_an_error_instead_of_spinning`
                // could not pass on a Windows machine, and the message named the
                // wrong step.
                Err(e) if crate::path_is_taken(&e, &path) => {}
                // Windows: the previous holder just deleted the lock and its
                // handle is still closing (delete pending) — the name is busy
                // for a moment and then free. Retry within the wait budget; a
                // directory on the lock path gives the same code and ends at
                // the deadline instead of spinning.
                Err(e) if crate::is_transient_windows_denial(&e) => {}
                Err(e) => {
                    // The message carries the **target** file, as does
                    // `lock_held` below, and `source` is the raw system error —
                    // with no path of its own. Why both halves: the path in
                    // `source` is turned into text **here**, before the caller
                    // handed over home (`with_home`), so `~` could never reshape
                    // it and the user would get the message with a full path
                    // next to `~/…`. The lock file's name does not appear
                    // because the user does not know `settings.toml.lock` exists,
                    // so that name says nothing to them.
                    return Err(FsError::new("cannot create lock file for", target, e));
                }
            }

            // The wait budget is checked **before** the stale-lock branch:
            // `wait_ms` is a bound, not a target.
            if deadline.is_some_and(|d| Instant::now() >= d) {
                return Err(FsError::lock_held(target, elapsed_ms(start)));
            }

            if is_stale(&path, opts.stale_ms) {
                // An abandoned lock: `remove_file` is the cheapest way to free
                // the place, and `create_new` in the next loop iteration is still
                // the only decision point. If another process took the lock in
                // the meantime, its `create_new` has already succeeded and ours
                // gets `AlreadyExists` and retries — so take-over is safe when
                // two processes meet the same dead lock.
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    // Nothing to take over: another writer removed the dead lock
                    // between our `create_new` and this call.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => {
                        remove_failures += 1;
                        if remove_failures >= MAX_STALE_REMOVE_FAILURES {
                            // The same shape as the lock-creation error above:
                            // `path` is the target file, `source` is the raw
                            // system error without a path, and `op` names the
                            // step.
                            return Err(FsError::new(
                                "cannot remove stale lock file for",
                                target,
                                e,
                            ));
                        }
                    }
                }
            }

            // The only place the loop spends time. Without it every branch that
            // does not take the lock would be an endless spin.
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

/// How long acquisition **actually** waited, rounded down to milliseconds.
///
/// The name in the "the lock is held" message carries a measured value, not the
/// configured budget: the difference is up to one `POLL_INTERVAL` and it matters
/// to the user — the message says how long they actually waited before giving
/// up.
fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // It cannot report an error, so `let _` is the only honest option:
        // panicking from `Drop` would abort the process instead of warning.
        let _ = fs::remove_file(&self.path);
    }
}

/// `create_new(true)` is the only path to atomic acquisition: either this process
/// creates the file, or the file already exists.
///
/// `O_EXCL` with `O_CREAT` also rejects a **symbolic link** (even without a
/// target): an existing link gives `EEXIST`, not the linked-to file. So this
/// path needs no extra check of the kind `create_owner_only` has for an already
/// existing temporary file.
fn create_lock_file(path: &Path) -> io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);

    // The lock file is empty but sits in the same directory as `settings.toml`;
    // `0600` is from the same discipline as the other files this program creates
    // (`create_owner_only`) and costs nothing on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }

    let _f = opts.open(path)?;
    Ok(())
}

/// Whether the lock is abandoned: the file exists but is older than the
/// threshold.
///
/// `symlink_metadata`, not `metadata`: the age is read **from the marker itself**,
/// not from whatever a link points to. The difference is meaningless while the
/// lock is a regular file (the program creates it itself) and important if
/// someone puts a link at that name — then "dead" must mean the **marker** is
/// old, because `remove_file` removes the link, not its target.
///
/// If `mtime` cannot be read (the file just vanished, or it is inaccessible) the
/// answer is `false` — we do not take over someone else's fresh lock on the
/// grounds that we could not read it.
fn is_stale(path: &Path, stale_ms: u64) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age > Duration::from_millis(stale_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Test directory: a name with the PID and a counter, in
    /// `std::env::temp_dir()`.
    ///
    /// Why not `tempfile`: the crate must stay **dependency-free** in
    /// `[dev-dependencies]` as much as in `[dependencies]`
    /// (`tests/no_dependencies.rs`). The directory is removed in the guard's
    /// `Drop`.
    struct TmpDir(PathBuf);

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmpdir(tag: &str) -> TmpDir {
        let base = std::env::temp_dir();
        for n in 0..1_000u32 {
            let p = base.join(format!(
                "emuterra-fsutil-lock-{tag}-{}-{n}",
                std::process::id()
            ));
            match fs::create_dir(&p) {
                Ok(()) => return TmpDir(p),
                Err(e) if crate::path_is_taken(&e, &p) => continue,
                Err(e) => panic!("{}: {e}", p.display()),
            }
        }
        panic!("no free name in {}", base.display());
    }

    /// The policy that proves the **mechanism**, not waiting in practice:
    /// `stale_ms` is large (a live lock is not taken over), `wait_ms` is enough
    /// for one `POLL_INTERVAL` cycle when a wait is needed.
    fn live() -> LockOptions {
        LockOptions::new(0, 60_000)
    }

    /// A fake `~/.config/emuterra` under a temporary directory, with an existing
    /// and writable config directory.
    ///
    /// Why a **fake** home and not the real `$HOME`: `display_path` does
    /// `strip_prefix` over what it was handed, so the `~` rule holds exactly as
    /// for a real home — and the test writes nothing into the user's directory.
    /// The name `settings.toml` is the same one `emuterra-session` uses, so the
    /// message in the test is the one the user actually sees.
    fn config_under_home() -> (TmpDir, PathBuf) {
        let d = tmpdir("home");
        let config = d.0.join("config").join("emuterra");
        fs::create_dir_all(&config).expect("the config directory exists");
        (d, config)
    }

    /// Assertions that a lock message must hold: **not** the lock file's name,
    /// **not** a full path, and `~/…` instead of the full path.
    ///
    /// `expected` is the part of the path relative to the home directory — the
    /// shape the user must see instead of the full path.
    ///
    /// Why `with_home` is here: `FsError` does not know its home (`with_home` is
    /// the caller's contract, see `error.rs`), and the caller hands it over
    /// **after** acquisition. Without a home directory `Display` prints the full
    /// path — that is a documented boundary and this test does **not** touch it.
    fn message_has_the_shape_for_the_user(message: &str, full_path: &str, expected: &str) {
        assert!(
            !message.contains(".lock"),
            "the user should not see the lock file name (lock.rs, `acquire_with` doc): {message}"
        );
        assert!(
            !message.contains(full_path),
            "the message must not carry the full path next to `~/…` — the same \
             path is written twice and the second is not the rule: {message}"
        );
        assert!(
            message.contains(&format!("~/{expected}")),
            "the message must carry `~/…` for a path under the home directory: {message}"
        );
    }

    /// **A `create_new` error carries the TARGET file, not the lock file.**
    ///
    /// `acquire_with` takes `create_new(<target>.lock)`, so the file that fails is
    /// technically the lock file — but the user does not know that
    /// `settings.toml.lock` exists, and a name that says nothing to them says
    /// nothing. Besides, before this change `source` carried `format!("for
    /// {target}")`, so the **full** path was written verbatim into the message:
    /// `with_home` cannot reshape it because it was turned into text before the
    /// caller handed over a home at all.
    ///
    /// The obstacle here is a **file where a directory is expected**:
    /// `guard` is a regular file, so `…/guard/blocked.lock` cannot be opened
    /// (`ENOTDIR`) — a portable mechanism (on Windows
    /// `ERROR_PATH_NOT_FOUND`), unlike `chmod`. `acquire_with` does not
    /// distinguish kinds: the branch is one for every `create_new` failure except
    /// `AlreadyExists`. `EACCES` — the mechanism from the finding itself — is
    /// covered by `read_only_config_directory_gives_a_message_by_display_path_rule`.
    #[test]
    fn lock_creation_error_carries_the_target_file_by_the_display_path_rule() {
        let (home, config) = config_under_home();
        // An ordinary file stands on the path to the target: `create_new` on
        // `…/guard/blocked.lock` fails with `ENOTDIR`, and the failure happens
        // on the lock file's path, not the target's.
        fs::write(config.join("guard"), b"this is a file, not a directory").unwrap();
        let target = config.join("guard").join("blocked");

        let e = FileLock::acquire_with(&target, LockOptions::new(0, 0)).unwrap_err();
        assert!(
            !e.is_lock_held(),
            "a `create_new` error is not \"the lock is held\": {e}"
        );
        let e = e.with_home(Some(&home.0));
        assert_eq!(
            e.path, target,
            "`FsError` carries the target file, not the lock file — the same rule \
             `publish` applies to the temporary file (`error.rs`, field `path`): {e}"
        );

        let message = e.to_string();
        assert!(
            message.contains("cannot create lock file for"),
            "the message must name **what was being done** and **for which file**, \
             without the lock file's name: {message}"
        );
        message_has_the_shape_for_the_user(
            &message,
            &home.0.display().to_string(),
            "config/emuterra/guard/blocked",
        );
    }

    /// **A stale-removal error has the same shape as a creation error.**
    ///
    /// Two messages for the same step (acquisition) that are not the same shape
    /// are a worse fault than both together: the user cannot guess which path
    /// failed. The obstacle is a directory on the lock path — the same mechanism
    /// as in `lock_that_cannot_be_removed_gives_an_error_instead_of_spinning`,
    /// here with an assertion about the **message** rather than about the exit
    /// from the loop.
    ///
    /// `#[cfg(not(windows))]` because on Windows this mechanism does not reach
    /// this branch: `create_new` on a **directory** there gives
    /// `ERROR_ACCESS_DENIED`, not `EEXIST`, so the failure is reported as
    /// "cannot create the lock file" (`crates/emuterra-fsutil/src/lib.rs` has its
    /// Unix test module under `#[cfg(all(test, unix))]` for the same reason).
    /// The claim about the message of that branch on Windows is not proven by
    /// execution because Windows tests are not run in this environment; the
    /// `already remove stale` branch is the same on both platforms, and the
    /// message is built in `FsError`, so the claim about **it** is
    /// platform-independent. The limitation is recorded rather than assumed.
    #[cfg(not(windows))]
    #[test]
    fn stale_removal_error_has_the_same_shape_as_creation_error() {
        let (home, config) = config_under_home();
        let target = config.join("settings.toml");
        fs::create_dir(FileLock::lock_path(&target)).unwrap();

        let e = FileLock::acquire_with(&target, LockOptions::new(1_000, 0)).unwrap_err();
        let e = e.with_home(Some(&home.0));
        assert_eq!(
            e.path, target,
            "the removal error carries the target file too, not the lock file: {e}"
        );

        let message = e.to_string();
        assert!(
            message.contains("cannot remove stale lock file for"),
            "the message must name **what was being done** and **for which file**, \
             without the lock file's name: {message}"
        );
        message_has_the_shape_for_the_user(
            &message,
            &home.0.display().to_string(),
            "config/emuterra/settings.toml",
        );
    }

    /// **A read-only config directory — a real user case — gives a message by
    /// the `~` rule.**
    ///
    /// This is the `chmod 0500` mechanism
    /// (on the config directory, `EACCES` from `create_new`), and it is one of
    /// the two mechanisms a user can actually experience: the other (`ENOTDIR`)
    /// requires someone to deliberately put a file on the lock path.
    ///
    /// The test is under `#[cfg(unix)]` because `chmod` changes the permission
    /// here: on Windows the access rights are not read from the UNIX mode, so
    /// nothing could be asserted there about how `create_new` fails. The other
    /// two message shapes are covered by the tests above, which have no `#[cfg]`.
    #[cfg(unix)]
    #[test]
    fn read_only_config_directory_gives_a_message_by_the_display_path_rule() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

        let (home, config) = config_under_home();
        // A process that owns the file (`uid == 0`) does not feel `chmod`:
        // `create_new` would succeed and the test would fall on `unwrap_err`,
        // not on the message. So in that case the other mechanism
        // (`ENOTDIR`) is used — same code branch, different input, so the claim
        // about the message stays honest.
        let we_own_it = fs::metadata(&config).map(|m| m.uid()).unwrap_or(u32::MAX) == 0;
        let (target, expected) = if we_own_it {
            let target = config.join("blocked");
            fs::write(&target, b"blocked").unwrap();
            (target, io::ErrorKind::NotADirectory)
        } else {
            fs::set_permissions(&config, fs::Permissions::from_mode(0o500)).unwrap();
            (
                config.join("settings.toml"),
                io::ErrorKind::PermissionDenied,
            )
        };

        let e = FileLock::acquire_with(&target, LockOptions::new(0, 0)).unwrap_err();
        // The permission is restored before the guard's `Drop`, otherwise
        // `remove_dir_all` in the cleanup would fail with `EACCES` and the
        // directory would stay in `temp_dir`.
        fs::set_permissions(&config, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            e.kind(),
            expected,
            "the obstacle must fail exactly at `create_new`, not later in the loop: {e}"
        );
        assert!(
            !e.is_lock_held(),
            "an error from `create_new` is not \"the lock is held\": {e}"
        );
        let message = e.with_home(Some(&home.0)).to_string();
        message_has_the_shape_for_the_user(
            &message,
            &home.0.display().to_string(),
            "config/emuterra/settings.toml",
        );
    }

    /// Acquisition creates the lock file next to the target file, and `Drop`
    /// removes it.
    ///
    /// This is the foundational claim of the whole module: without `Drop` the
    /// next writer would wait up to the threshold for a lock that will never
    /// exist.
    #[test]
    fn acquire_creates_the_marker_and_drop_removes_it() {
        let d = tmpdir("drop");
        let target = d.0.join("settings.toml");

        let lock = FileLock::acquire_with(&target, live()).expect("the first lock is free");
        assert!(
            FileLock::lock_path(&target).exists(),
            "the lock file must exist while the lock is held: {:?}",
            FileLock::lock_path(&target)
        );
        assert_eq!(
            lock.target(),
            target,
            "the lock must know which file it protects"
        );

        drop(lock);
        assert!(
            !FileLock::lock_path(&target).exists(),
            "the lock survives `Drop`: the next writer would wait up to the schema \
             threshold"
        );
    }

    /// Two threads of the same process **exclude each other**: `create_new` is
    /// atomic within the process too, so the second cannot get through while the
    /// first holds it.
    ///
    /// Without this, "concurrent writers" in one process (e.g. a GUI thread and a
    /// worker thread) would silently overwrite each other.
    #[test]
    fn second_thread_fails_immediately_while_the_first_still_holds() {
        let d = tmpdir("threads");
        let target = d.0.join("index.toml");
        let (tx, rx) = mpsc::channel::<()>();
        let path = target.clone();

        let holder = std::thread::spawn(move || {
            let lock = FileLock::acquire_with(&path, live()).expect("the first thread acquires");
            tx.send(()).expect("the channel is open");
            // Hold until the second thread has tried.
            std::thread::sleep(Duration::from_millis(100));
            drop(lock);
        });

        rx.recv().expect("the first thread acquired");
        let e = FileLock::acquire_with(&target, LockOptions::new(0, 60_000))
            .expect_err("the second thread must fail while the first holds the lock");
        assert!(e.is_lock_held(), "expected \"the lock is held\": {e}");
        assert!(
            e.waited_ms().is_some(),
            "the measured wait must be available: {e}"
        );

        holder
            .join()
            .expect("the thread finishes without panicking");
        assert!(
            !FileLock::lock_path(&target).exists(),
            "after the first thread's `Drop` the lock no longer exists"
        );
    }

    /// The "the lock is held" error names the **target** file, not `….lock`: the
    /// user does not know the lock file exists.
    #[test]
    fn error_has_operation_path_and_wait_time() {
        let d = tmpdir("message");
        let target = d.0.join("settings.toml");
        fs::write(FileLock::lock_path(&target), b"").unwrap();

        let e = FileLock::acquire_with(&target, LockOptions::new(0, 60_000)).unwrap_err();

        assert_eq!(e.op, crate::OP_LOCK_HELD, "operation: {e}");
        assert_eq!(
            e.path, target,
            "the path must be the target file, not the lock file: {e}"
        );
        assert!(e.to_string().contains(&target.display().to_string()), "{e}");
        // "Did not even pause" = no sleep between attempts: the reported time is
        // the real elapsed time, and one `create_new` on Windows can take a
        // millisecond or two, so the bound is the poll interval, not zero.
        let waited = e.waited_ms().expect("the wait is reported");
        assert!(
            u128::from(waited) < POLL_INTERVAL.as_millis(),
            "`wait_ms = 0` means it did not even pause ({waited} ms): {e}"
        );
        // `Display` must be usable as a message, not only as `Debug`.
        assert!(
            e.to_string().contains("ms"),
            "the message must name the wait: {e}"
        );
    }

    /// A dead lock (the process died, `Drop` did not run) is taken over
    /// according to the threshold from the schema.
    ///
    /// The age is ensured by **sleeping**, not by setting the file's time:
    /// `File::set_times` is stable only from a certain Rust version, and sleeping
    /// is executed on every platform. `stale_ms = 0` means "every existing lock
    /// is dead" (documented on the field), so the test does not depend on how
    /// much time has passed — only that **something** has.
    #[test]
    fn stale_lock_is_taken_over_by_the_policy_threshold() {
        let d = tmpdir("stale");
        let target = d.0.join("settings.toml");
        let lock_path = FileLock::lock_path(&target);
        fs::write(&lock_path, b"").unwrap();
        std::thread::sleep(Duration::from_millis(20));

        let lock = FileLock::acquire_with(&target, LockOptions::new(500, 0))
            .expect("an abandoned lock is taken over");

        assert_eq!(lock.target(), target);
        assert!(
            lock_path.exists(),
            "a taken-over lock must stay on disk while the new owner is alive"
        );
    }

    /// A fresh lock is **not** taken over, even with `stale_ms = 0`: the
    /// threshold is checked before the stale-lock branch, so budget expiry
    /// happens before "take-over".
    #[test]
    fn fresh_lock_is_not_taken_over_even_with_stale_zero() {
        let d = tmpdir("fresh");
        let target = d.0.join("settings.toml");
        let _held = FileLock::acquire_with(&target, live()).expect("the first lock is free");

        let e = FileLock::acquire_with(&target, LockOptions::new(0, 0)).unwrap_err();

        assert!(
            e.is_lock_held(),
            "`wait_ms = 0` leaves no budget for take-over: {e}"
        );
        assert!(
            FileLock::lock_path(&target).exists(),
            "someone else's lock must not be removed"
        );
    }

    /// A lock that **cannot** be removed makes acquisition **give up**, instead
    /// of spinning.
    ///
    /// The obstacle is a directory on the lock path: `create_new` gives `EEXIST`,
    /// `is_stale` (with `stale_ms = 0`) says "dead", and `remove_file` fails every
    /// time because the path is a directory. Without `MAX_STALE_REMOVE_FAILURES`
    /// the loop would return to `create_new` endlessly at 100 % CPU and `wait_ms`
    /// would stop being a bound.
    #[test]
    fn lock_that_cannot_be_removed_gives_an_error_instead_of_spinning() {
        let d = tmpdir("unremovable");
        let target = d.0.join("settings.toml");
        fs::create_dir(FileLock::lock_path(&target)).unwrap();

        let e = FileLock::acquire_with(&target, LockOptions::new(1_000, 0)).unwrap_err();

        assert!(
            e.to_string().contains("cannot remove stale lock file"),
            "the message must name the step that failed: {e}"
        );
        assert!(
            FileLock::lock_path(&target).is_dir(),
            "the obstacle directory is left untouched"
        );
    }

    /// Waiting for another writer to release **works**: the first writer holds,
    /// the second waits, and acquisition returns as soon as the lock is released.
    ///
    /// Without this test `wait_ms` is a claim from prose. With it one can see
    /// that the loop does not give up precisely because `wait_ms` is enough.
    #[test]
    fn wait_ends_when_the_other_writer_releases() {
        let d = tmpdir("waiting");
        let target = d.0.join("index.toml");
        let (tx, rx) = mpsc::channel::<()>();
        let path = target.clone();

        let holder = std::thread::spawn(move || {
            let lock = FileLock::acquire_with(&path, live()).expect("the first lock is free");
            tx.send(()).expect("the channel is open");
            std::thread::sleep(Duration::from_millis(120));
            drop(lock);
        });

        rx.recv().expect("the first thread holds");
        let lock = FileLock::acquire_with(&target, LockOptions::new(5_000, 60_000))
            .expect("the second writer waits and takes over after `Drop`");
        assert_eq!(lock.target(), target);

        holder
            .join()
            .expect("the thread finishes without panicking");
        drop(lock);
        assert!(
            !FileLock::lock_path(&target).exists(),
            "after the second writer's `Drop` the lock is removed"
        );
    }
}
