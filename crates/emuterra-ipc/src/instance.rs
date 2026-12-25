//! The single-instance lock.
//!
//! # What the lock is for
//!
//! `general.single_instance` decides what a **second** instance of the program
//! does: `reuse` (hand its arguments to the running one and exit), `spawn`
//! (start an independent window) or `error` (exit with a sentence). The lock
//! is how the second instance finds out that there is a first one.
//!
//! # How it is taken
//!
//! The lock is a **file that only one process may create** — the mechanism
//! `emuterra-fsutil` implements and the only implementation of "create a file
//! nobody else may create" in this repository. It is **not** taken by
//! waiting: `try_take` either has the lock or does not, and the caller
//! decides what to do about it.
//!
//! # The stale case, and why the age is not the rule
//!
//! A lock file outlives the process that made it when the process is killed
//! (`SIGKILL`, a panic that aborts, a power cut). A lock whose rule were
//! "the file is older than X" would be taken away from a window that has
//! been running for longer than X — and a window runs for hours.
//!
//! So the lock file carries the **pid** of its holder, and a lock is stale
//! when that process is **gone**. The pid is a hint, not a proof (a pid is
//! reused), and the socket is the second opinion: the rule is "a lock
//! **plus** the socket", and a second instance that cannot reach the socket
//! concludes that the holder is gone whatever the lock file says.
//!
//! # A lock whose holder cannot be proven alive is **gone**
//!
//! A window killed in that window therefore left a file that **refused every
//! later start for ever**, and nothing said why.
//!
//! The three rules now:
//!
//! 1. **The pid is written before the lock is announced as held.** The
//!    announcement is the `Ok(Some(_))` this function returns: a caller that
//!    holds the lock holds a file whose pid is already there, so a reader that
//!    looks at the file after the announcement sees the pid.
//! 2. **A failed write is reported**, not swallowed. The lock is released
//!    again and the caller is told — a lock whose holder is unknown must not
//!    be announced as held.
//! 3. **A lock whose pid cannot be read is a lock whose holder is gone**, and
//!    it is taken over. "Cannot be read" is deliberately wide: an empty file
//!    (the shape a crash between the two steps leaves), a file that is not
//!    UTF-8, a file that names something that is not a number, and a file that
//!    names a pid that does not run. A program that cannot be started because
//!    of a file nobody can explain is worse than two windows — and the socket
//!    is what catches the two windows.
//!
//! The lock does **not** prove everything: it is a hint about one process,
//! and the socket is the authority.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use emuterra_fsutil::{FileLock, LockOptions};

use crate::error::IpcError;
use crate::platform;

/// How many bytes are read out of a lock file when the holder's pid is looked
/// for.
///
/// The file is written by this program and holds one number, so the limit is
/// never reached in practice — it is there so that a file somebody else put
/// there cannot make the program read an arbitrary amount into memory. The
/// number of bytes a pid needs is ten.
const PID_READ_LIMIT: u64 = 64;

/// The lock that says "this program is already running".
#[derive(Debug)]
pub struct InstanceLock {
    /// The lock itself — its `Drop` removes the file.
    ///
    /// The field is never read, and it is named with a leading underscore
    /// because **holding it is the whole point**: the lock exists as long as
    /// this value does, and its `Drop` is what releases it.
    _lock: FileLock,
    /// The path the lock was taken for.
    path: PathBuf,
}

impl InstanceLock {
    /// The path of the **lock file** for `path`.
    ///
    /// The lock file is the target's name plus `.lock` — `emuterra-fsutil`'s
    /// rule, and the reason this is a function and not a name that is written
    /// out twice.
    pub fn lock_path(path: &Path) -> PathBuf {
        FileLock::lock_path(path)
    }

    /// Takes the lock, if nobody holds it.
    ///
    /// `None` means somebody else holds it. The lock of a holder that is
    /// **gone** is taken away first, so a program that was killed does not keep
    /// the machine from starting it again — and a lock whose holder cannot be
    /// **proven** alive is gone as well.
    pub fn try_take(path: &Path) -> Result<Option<Self>, IpcError> {
        Self::try_take_with(path, &write_pid)
    }

    /// Takes the lock, with the **writer of the holder's pid** handed over.
    ///
    /// This is a **seam**: the product's writer is [`write_pid`], and a test
    /// can hand over a writer that fails, so that "a failed write is
    /// reported" is a test and not a claim. The writer is called with the
    /// lock file's path and the holder's pid, **before** the lock is announced
    /// as held, and its failure ends the attempt with an error.
    pub fn try_take_with(
        path: &Path,
        write: &dyn Fn(&Path, u32) -> std::io::Result<()>,
    ) -> Result<Option<Self>, IpcError> {
        let lock_path = FileLock::lock_path(path);
        if lock_path.exists() {
            // The holder is alive → the lock is held. Anything else → the
            // holder is gone and the lock may be taken away.
            if holder_is_alive(path) {
                return Ok(None);
            }
            match std::fs::remove_file(&lock_path) {
                Ok(()) => {}
                // Somebody else took it away in the meantime: the attempt
                // below is the one that decides.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    // A lock that cannot be taken away is **reported**: an
                    // error the caller can print, and not a silent refusal
                    // that looks like "somebody else is running".
                    return Err(IpcError::Other(format!(
                        "the single-instance lock at {} could not be taken over: {e}",
                        lock_path.display()
                    )));
                }
            }
        }
        // The lock lives in the endpoint's directory, and the directory has to
        // be there before the lock file can be created: the socket's bind
        // creates it too, but the bind happens **after** this, so on a machine
        // where the program had never run the directory did not exist and the
        // lock could not be taken — the window said so on stderr and ran
        // **without** the lock, and a second instance could take the socket
        // over.
        //
        // The rule is the socket's own: one directory, one mode, one place.
        if let Some(parent) = lock_path.parent() {
            if !parent.as_os_str().is_empty() {
                crate::endpoint::create_private_dir(parent).map_err(|e| {
                    IpcError::Other(format!("the single-instance lock could not be taken: {e}"))
                })?;
            }
        }
        let lock = match FileLock::acquire_with(path, LockOptions::new(0, 0)) {
            Ok(lock) => lock,
            // Somebody else took the lock in the moment between the removal
            // above and this call: the lock is held.
            Err(e) if e.is_lock_held() => return Ok(None),
            Err(e) => {
                return Err(IpcError::Other(format!(
                    "the single-instance lock could not be taken: {e}"
                )))
            }
        };
        // The pid is written **before** the lock is announced as held: the
        // announcement is the `Ok(Some(_))` below, and a reader that looks at
        // the file after it sees the pid. A failed write is **reported** — the
        // lock is released again on the way out (`lock`'s `Drop`), so the
        // program is not left holding a lock nobody can explain.
        if let Err(e) = write(&lock_path, std::process::id()) {
            return Err(IpcError::Other(format!(
                "the single-instance lock at {} could not record its holder's pid: {e}",
                lock_path.display()
            )));
        }
        Ok(Some(InstanceLock {
            _lock: lock,
            path: path.to_path_buf(),
        }))
    }

    /// The path the lock was taken for.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The pid of the process that holds the lock at `path`, if it can be read.
///
/// The file holds **one line**: the number and a newline. The newline is the
/// **completion mark** — the holder writes the number and then the newline, so
/// a file that was cut short in the middle of the write has no newline and is
/// **not** a pid. Without that, "1234" of "12345" would be read as a pid,
/// and a pid that runs is a lock that is refused.
pub fn holder_pid(path: &Path) -> Option<u32> {
    let lock_path = FileLock::lock_path(path);
    let file = std::fs::File::open(&lock_path).ok()?;
    let mut text = String::new();
    file.take(PID_READ_LIMIT).read_to_string(&mut text).ok()?;
    parse_pid_line(&text)
}

/// The text of a lock file, read as a pid.
///
/// `None` for everything that is not **one complete number**: an empty file, a
/// file that is not UTF-8, a file that names something else, and a file whose
/// last line was cut short.
fn parse_pid_line(text: &str) -> Option<u32> {
    let line = text.strip_suffix('\n')?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() {
        return None;
    }
    line.parse::<u32>().ok()
}

/// Whether the holder of the lock at `path` is still running.
///
/// **The answer is a `bool`, and "no" is the answer for everything that cannot
/// be proven alive**: a lock file that cannot be read, that holds no
/// pid, that holds a pid that is not a number, or that holds a pid that does
/// not run. The old answer was `Option<bool>` with "unknown" in it, and
/// "unknown" meant "held" — which is how a program that was killed in the
/// moment between creating the lock file and writing its pid refused every
/// later start for ever.
///
/// The liveness of a pid is the **platform's own answer** (`kill(pid, 0)` on
/// Unix, `OpenProcess` + `WaitForSingleObject` on Windows), not a guess made
/// here.
pub fn holder_is_alive(path: &Path) -> bool {
    match holder_pid(path) {
        Some(pid) => platform::process_is_alive(pid),
        None => false,
    }
}

/// Writes the holder's pid into the lock file.
///
/// The number is written **and then** the newline, in two writes: the newline
/// is the completion mark that [`parse_pid_line`] insists on, so a write that
/// was cut short leaves a file that is not a pid (and a lock whose holder
/// cannot be proven alive is taken over).
fn write_pid(lock_path: &Path, pid: u32) -> std::io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(lock_path)?;
    file.write_all(pid.to_string().as_bytes())?;
    file.write_all(b"\n")?;
    Ok(())
}
