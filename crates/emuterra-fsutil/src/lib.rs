//! Two halves of writing a file to disk atomically: the name of the temporary
//! file and the permission of the finished one.
//!
//! Every file this program writes to disk arises the same way: a temporary file
//! in the same directory, `fsync`, then `rename`. `rename` does **not** change
//! permissions — it turns the temporary inode into the finished file — so the
//! permission must hold at the moment the file arises. Without that, under
//! `umask 0022` a file comes out `0644`: the vault is encrypted but readable by
//! every user on the same machine, and `settings.toml` and `bookmarks.toml`
// openly show the host layout and the password for each local account.
//! **Why a separate crate and not a module in `emuterra-secrets`.** The name of the temporary file
//! and the permission are a **contract about how a file is written to disk**, so they cannot differ
//! between two writers — two writers with different temporary-file names are precisely two writers
//! that overwrite each other. While that contract lived in `emuterra-secrets`, writing
//! `settings.toml` depended on whether that process had a password store: `keyring` 4.x on Linux
//! pulls in the entire secret-service D-Bus/async stack (`zbus*`, `async-io`, `async-executor`,
//! `async-process`, `async-signal`, `async-channel`, `async-lock`, `futures-*`, `tracing*`, `uuid`,
//! `password-hash`, …) — **96 additional packages** in the `emuterra-cli` closure, measured
//! (`crates/emuterra-cli/tests/budget.rs`). So this crate has **no dependency at all** (`std` +
//! `cfg(unix)`), and three consumers — `emuterra-secrets` (`vault.dat`, `keyring_index.toml`),
//! `emuterra-session` (`settings.toml`, `bookmarks.toml`, and the `bookmarks.toml.N` backups) and,
//! through `emuterra-session`, `emuterra-cli` — use it.
//!
//! That is also why `std::os::unix::fs::OpenOptionsExt::mode` is used in the very call that creates
//! the file, and **not** `set_permissions` afterwards: `create` followed by `chmod` leaves a window
//! in which the file exists with a permission determined by `umask`. Safe Rust everywhere except
//! **one** module: the crate lints `unsafe_code = "deny"`, and only the Windows DACL module
//! (`win_dacl.rs`, `cfg(windows)`) carries a targeted allow with a `// SAFETY:` comment on every
//! block — the shape `emuterra-ipc` documents for its token and pipe calls. There is still no
//! `libc`.
//!
//! So that this window does not quietly return, `create_owner_only` does **not**
//! call `set_permissions` for a file it has just created itself. `create_new(true)`
//! separates two cases that were previously measured together: a new file gets
//! the permission from `mode` and nobody touches it afterwards, and only a file
//! that **already existed** on disk (left over from an interrupted write, or
//! created by a build before this fix) is narrowed — because the permission being
//! changed was on disk before we touched it. This makes `.mode(0o600)` the
//! **only** route to `0600` for a new file, so a test can see the mechanism and
//! not merely the result: a conditional `chmod` that would also cover a
//! just-created file can no longer pass as the "cause" of `0600`.
//!
//! **Windows: the file carries its own owner-only DACL.** Since that date
//! `open_temp_file` applies an explicit **protected** DACL (SYSTEM and the current user,
//! `GenericAll`, the parent's entries removed) to the temporary file **after the open and before a
//! single content byte**, and `rename` publishes that descriptor with the file; a restricted
//! **directory** carries the same pair **inheritable**, so even a child written by plain `std` is
//! owner-only. The mechanism is `win_dacl.rs`, the tests are in it, and the read-back door every
//! product writer is checked through is `check_owner_only`.
//!
//! **The error carries the path and the operation (M16).** While this crate returned a bare
//! `io::Error`, the message was "Is a directory (os error 21)" and every consumer added its own
//! wording — four shapes of the same error, not one under a test. There is now `FsError { op, path,
//! source }`: The public surface **no longer grows by adding** — all consumers have been converted,
//! so the compatibility wrappers were deleted:
//!
//! | call | returns | for whom |
//! |---|---|---|
//! | `write_atomic_detailed`, `copy_atomic_detailed` | `Result<_, FsError>` | all writers: `vault.dat`, `keyring_index.toml`, `settings.toml`, `bookmarks.toml` and backups |
//!
//! **Why the wrappers were deleted rather than kept.** Alongside
//! `write_atomic_detailed` and `copy_atomic_detailed` there were compatibility
//! wrappers (`io::Result`), with a reason that is now the truth about other
//! things: while consumers had not been converted. All of them have been, so
//! the wrapper was left with no callers outside this crate's own tests — and such
//! a wrapper is not harmless: a reader sees two public functions for the same job
//! and does not know which one is the contract, and a test that keeps it alive is
//! a test that covers nothing outside this file. `create_owner_only` stayed
//! because it is **not** a wrapper: it is the only public route to
//! `open_temp_file` (opening a file for writing with `0600` and refusing a
//! symbolic link).
//!
//! **Why the `_detailed` suffix remains** although only one variant is left: the
//! name is part of the public API that `vault.rs` and `keyring_index.rs` call,
//! and renaming it would touch every caller.
//!
//! **The directory is synced after `rename` (M14).** `fsync` on a file preserves
//! the content, not the name in the directory; the only entry point to `rename`
//! is therefore `publish`, which after the rename syncs the directory as well. On
//! Unix that is `File::open` + `sync_all` (verified by execution on this
//! platform); **Windows deliberately does not sync** and the boundary is recorded
//! on `sync_dir`.
//!
//! **The lock is here (I4).** `lock::FileLock` is an exclusive lock over a
//! configuration file; `emuterra-session/src/lock.rs` is **still there** so this is
//! currently duplication.
//! **The boundary that stays recorded:** the PID in the temporary file name
//! separates **processes**, not two writes by two threads of the same process.
//! That separates writes, not read-modify-write — for that there is
//! `lock::FileLock`.

mod display;
mod error;
pub mod identity_key;
pub mod links;
pub mod lock;
pub mod move_path;

#[cfg(target_os = "linux")]
mod linux_move;

#[cfg(windows)]
mod win_dacl;
#[cfg(windows)]
mod win_move;

/// DPAPI sealing for the remembered vault master password. Windows only;
/// the second confined `unsafe` module.
#[cfg(windows)]
pub mod win_dpapi;

pub use display::display_path;
pub use error::{FsError, OP_LOCK_HELD};
pub use links::{check_no_link_below, open_write_no_follow};
pub use lock::{FileLock, LockOptions, SCHEMA_LOCK_STALE_DEFAULT, SCHEMA_LOCK_WAIT_DEFAULT};

/// What the DACL of a path really is, read back from the object (Windows).
#[cfg(windows)]
pub use win_dacl::OwnerOnlyState;

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// The temporary-file suffix for an atomic write — the same for every writer.
const TMP_SUFFIX: &str = "tmp";

/// Opens `path` for writing, refusing anything that **is not a regular file**.
///
/// Separates two cases that were previously measured together: a new file gets
/// the permission from `mode` and nobody touches it afterwards, and only a file
/// that **already existed** on disk (left over from an interrupted write, or
/// created by a build before this fix) is narrowed — because the permission being
/// changed was on disk before we touched it.
///
/// **M13 — a symbolic link is not followed.** `create_new` (`O_CREAT|O_EXCL`)
/// cannot overwrite an existing link (`EEXIST`), so the second case opens with
/// `write(true).truncate(true)` — and that call **follows** the link and
/// overwrites the target. So `symlink_metadata` is asked before opening and
/// anything that is not a regular file is refused. It is not privilege
/// escalation (it is all the same user), but it is a habit that gets copied into
/// every later writer.
///
/// **The boundary that stays recorded:** the check is `symlink_metadata` then
/// `open`, and those are two calls, so between them there is a window in which a
/// link can appear (`TOCTOU`). Closing the window needs `O_NOFOLLOW`, and the
/// crate has not taken it — `custom_flags` could carry it without `libc`, but a
/// change to the Unix open is more than this crate does, and the boundary
/// holds as it has since M13. On Windows there is no `O_NOFOLLOW` for the
/// temporary file either.
///
/// **Windows applies the owner-only DACL here** (the module doc of
/// `win_dacl`): after a successful open — a new file or a leftover one — the
/// descriptor is set **before the caller writes a byte**, so no secret ever
/// sits in a file that carries only the inherited ACL. The Unix new-file case
/// does not need this: `mode` holds in the open itself.
/// Whether creating a **new** file at `path` failed because something is already
/// there.
///
/// ## Why the error kind alone is not the question
///
/// Unix answers `EEXIST` — `ErrorKind::AlreadyExists` — when the path is a
/// directory. **Windows answers `ERROR_ACCESS_DENIED` (os error 5, so
/// `PermissionDenied`) for the same thing**, because a directory is not a file and
/// `CreateFile` says so that way. Two consequences, both measured on a real
/// Windows machine and both reported by this repository's own tests:
///
/// * `FileLock` never reached the stale take-over, because its branch was on
///   `AlreadyExists`. The message said *"cannot create lock file"* where the step
///   that actually failed is the **removal**, and the test that looks for
///   *"cannot remove stale lock file"* cannot pass.
/// * The bookmark write put the **temporary** file's name into the message.
///
/// ## The rule
///
/// `AlreadyExists` always means the path is taken. `PermissionDenied` means it
/// **only when something is really there**, because a genuine permission problem
/// on a path that does not exist has nothing in the way and must not be mistaken
/// for a leftover file.
///
/// `symlink_metadata`, not `metadata`: the question is whether the **name** is
/// occupied, and following a link to answer it would be the wrong question.
pub fn path_is_taken(e: &io::Error, path: &Path) -> bool {
    if e.kind() == io::ErrorKind::AlreadyExists {
        return true;
    }
    e.kind() == io::ErrorKind::PermissionDenied && fs::symlink_metadata(path).is_ok()
}

fn open_temp_file(path: &Path) -> Result<File, FsError> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }

    match retry_transient(|| opts.open(path)) {
        Ok(f) => {
            // Windows: the owner-only descriptor goes on the file **now** —
            // the file has just arisen, and the caller has not written a byte
            // yet (`win_dacl`). Unix gets this from `mode` in the open itself.
            #[cfg(windows)]
            restrict_to_owner(path)?;
            Ok(f)
        }
        Err(e) if path_is_taken(&e, path) => {
            // The file **was already on disk** (left over from an interrupted
            // write, or created by a build before this fix), so `open` keeps the
            // permission that inode already has. This is a **narrowing**, not a
            // widening: the permission was on disk before we touched it, so the
            // call does not open the window that `mode` closes.
            //
            // Without `.create(true)`: this `open` is supposed to find a file
            // that **already exists**. If it vanished between the two `open`s,
            // `ENOENT` is an honest error — the temporary file name carries a
            // PID, so nobody else in this process touches it.
            let meta = fs::symlink_metadata(path)
                .map_err(|e| FsError::new("cannot inspect existing temporary file", path, e))?;
            if !meta.is_file() {
                // `symlink_metadata` describes the **link**, not the target:
                // `is_file` is `false` both for a link (even one with no target)
                // and for a directory, so `write(true).truncate(true)` never
                // gets a chance to open them.
                let kind = if meta.is_symlink() {
                    "symbolic link"
                } else if meta.is_dir() {
                    "directory"
                } else {
                    "not a regular file"
                };
                return Err(FsError::new(
                    "refusing to reuse temporary file",
                    path,
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("not a regular file (found {kind})"),
                    ),
                ));
            }

            let f = fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(path)
                .map_err(|e| FsError::new("cannot open existing temporary file", path, e))?;

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                f.set_permissions(fs::Permissions::from_mode(0o600))
                    .map_err(|e| FsError::new("cannot restrict permissions", path, e))?;
            }

            // Windows: the same **narrowing** for the same case — a leftover
            // temporary file must not publish whatever the directory granted
            // it. This replaces the inherited entries; it does not order
            // after them (`P` in the SDDL, `PROTECTED_DACL` in the call).
            #[cfg(windows)]
            restrict_to_owner(path)?;

            Ok(f)
        }
        Err(e) => Err(FsError::new("cannot create temporary file", path, e)),
    }
}

/// Opens `path` for writing: a file that **does not exist** arises with `0600` in
/// the `open` itself (not afterwards), an existing regular file is
/// **overwritten** and its permission is **narrowed** to `0600`, and a symbolic
/// link is refused (M13).
///
/// Keeps the behaviour of `fs::File::create` (write + create + truncate), so it
/// is a drop-in replacement at both places where the crate writes a file.
///
/// The difference relative to `File::create` is **who decides the permission**:
/// `mode` holds only when `open` **creates** the file, so `create_new(true)` is
/// attempted first — the call then knows whether it is creating a new file or
/// opening an existing one, instead of calling `set_permissions` after every
/// `open` regardless (see the module doc).
///
/// **This is not a compatibility wrapper** (unlike the `write_atomic`/
/// `copy_atomic` wrappers that were deleted): this is the *only* public route to
/// `open_temp_file`, so it returns `io::Result<File>` because what the caller
/// wants is an open file, not an error message. `open_temp_file` does the work
/// and returns `FsError`; `From<FsError> for io::Error` preserves both the
/// `Display` of the inner error and the `ErrorKind`, so the path and the
/// operation stay in the message.
pub fn create_owner_only(path: &Path) -> io::Result<File> {
    open_temp_file(path).map_err(io::Error::from)
}

/// The temporary-file path for an atomic write of `path`: the file name, a dot,
/// the PID, a dot, the suffix.
///
/// Shared by **every** write site in the program (`vault.rs`,
/// `keyring_index.rs`, `settings.rs`, `bookmarks.rs` and the backup rotation in
/// `bookmarks.rs`): the name of the temporary file is part of the contract about
/// how a file is written to disk, so it cannot differ between two writers. That
/// is also why the function is here and not in the module that first needed it.
///
/// The PID separates **processes**. Without it two processes at the same moment
/// would write the same temporary file, and one would `rename` a file that the
/// other had already published and end up with `ENOENT` — an error for a write
/// that actually succeeded.
///
/// The writers in `emuterra-session` (`settings.toml`, `bookmarks.toml`) use it
/// too, so the temporary file name is one for all writers.
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = OsString::from(path.file_name().unwrap_or_default());
    name.push(format!(".{}.{TMP_SUFFIX}", std::process::id()));
    path.with_file_name(name)
}

/// The final step of publication: `rename` of the temporary file over the target,
/// then the sync of the **directory** (`sync`).
///
/// **M14 — a file sync does not cover the name.** `fsync` on a file preserves
/// the **content** of the block, but `rename` changes the name in the directory,
/// and that write into the directory is a separate thing that no file `fsync`
/// preserves. On file systems where the directory is a journal (ext4
/// `data=ordered`, XFS) a power failure can therefore lose the `rename` even
/// though the content survived: a reader sees the old file, and the program
/// reported success for a write that is gone.
///
/// This is the only entry point to `rename`, and deliberately: both writers
/// (`write` and `copy`) have the same final step, so they cannot differ in how
/// durable publication is.
///
/// **What an error out of `publish` means.** If `rename` fails, the file is
/// **not** published and the message says so. If the sync fails, the `rename`
/// has **already succeeded**: the new content is on disk, and the name may be
/// lost on the next power failure. So that is not hidden — the message
/// (`cannot sync directory after rename: …`) names the directory, and the caller
/// decides what to do with a write that was published but whose durability is
/// unconfirmed. Returning an error after a successful `rename` deliberately
/// does **not** "repackage the write as failed": that would mean the user sees
/// "the write did not succeed" for a file that just did.
///
/// **Why `sync` enters as an argument.** The claim "the directory is synced
/// after `rename`" is the only one in this crate whose mechanism is **not
/// visible from the outside**: an `fsync` of a directory has no consequence a
/// test can read, neither on disk nor in a timestamp. Without this argument an
/// executed test cannot tell `sync(&dir)` from `Ok(())` — a mutation that removes
/// the sync would leave every executed test green and only the structural guard
/// would fail. The argument is a private `fn` pointer (not a generic parameter):
/// it runs **once** per configuration-file write, so the indirection is not
/// measurable, and the signature stays the same as for `sync_dir`.
fn publish(
    tmp: &Path,
    target: &Path,
    sync: fn(&Path) -> Result<(), FsError>,
) -> Result<(), FsError> {
    retry_transient(|| fs::rename(tmp, target))
        .map_err(|e| FsError::new("cannot publish file", target, e))?;
    // An empty `parent` means `target` is a relative name in the current
    // directory; `File::open("")` would then fail with `ENOENT` and report a
    // failed write that just succeeded.
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    sync(dir)
}

/// Syncs `dir` after `rename` — on Unix through `File::open` + `sync_all`, which
/// is pure `std`, without `libc` and without `unsafe`.
///
/// On this platform `File::open` of a directory succeeds and `sync_all` passes —
/// claimed by the test `directory_sync_opens_a_real_directory`, which on the same
/// path does **not** exist and so fails with `ENOENT`; the `Ok(())` body would
/// not pass that test.
///
/// **The boundary that stays recorded — Windows deliberately does not sync.**
/// `File::open` on a directory fails there (`ERROR_ACCESS_DENIED`), and opening
/// with `FILE_FLAG_BACKUP_SEMANTICS` needs `unsafe`/`winapi` — both of which this
/// crate `forbid`s and does not import. So this is a recorded boundary, not a
/// silent fault: on Windows the `rename` **can** be lost on a power failure, and
/// fixing that is a decision for the Windows task.
///
/// **What this test does not cover** is one thing, and it is recorded here: that
/// `sync_all` is actually **called** on a directory and not only `File::open`. A
/// call into the kernel has no executed consequence neither on disk nor in a
/// timestamp, so no test of this crate can see it. What is visible — that the
/// step exists, that `publish` calls it, and that its error **propagates** to the
/// caller — is covered by two executed tests
/// (`both_writers_call_directory_sync` and
/// `directory_sync_error_is_not_hidden`).
#[cfg(not(windows))]
fn sync_dir(dir: &Path) -> Result<(), FsError> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| FsError::new("cannot sync directory after rename", dir, e))
}

#[cfg(windows)]
fn sync_dir(_dir: &Path) -> Result<(), FsError> {
    Ok(())
}

/// Gives an **existing** path the owner-only permission this crate stands for
/// — the door for paths that do not arise through `open_temp_file`: the
/// private edit directory (`emuterra-core`), the audit log and its directory
/// (`emuterra-ai`), the journal's directory (`emuterra-transfer`).
///
/// **Windows** applies the protected owner-only DACL described in the module
/// doc (`win_dacl`): SYSTEM and the current user only, the parent's inherited
/// entries removed, and — for a directory — the pair marked inheritable so a
/// child written by plain `std` inside it cannot fall into a NULL DACL.
///
/// **Unix** does nothing, and that is not a silent `Ok(())`: on Unix the
/// permission is a fact of the `mode` at **creation** — the rule this crate
/// exists for — and a `chmod` after the fact would widen the very window the
/// module doc names. A Unix caller restricts by creating with `0600`/
/// `0700` (`create_owner_only` here, `DirBuilderExt::mode` in `emuterra-core`,
/// `OpenOptionsExt::mode` in `emuterra-ai`), and the proofs of those modes
/// live with those callers. This function must therefore not be called to
/// "check" anything on Unix — checking is [`check_owner_only`], which is
/// Windows-only like the descriptor it reads.
pub fn restrict_to_owner(path: &Path) -> Result<(), FsError> {
    #[cfg(windows)]
    {
        win_dacl::restrict(path).map_err(|e| FsError::new("cannot restrict permissions", path, e))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

/// Reads the DACL of `path` back from the object store (Windows) — the
/// observation, not the wish. See [`check_owner_only`] for the verdict.
#[cfg(windows)]
pub fn owner_only_state(path: &Path) -> Result<OwnerOnlyState, FsError> {
    win_dacl::state_detailed(path)
}

/// The verdict on `path` (Windows): its DACL exists, is **protected** against
/// inheritance, and allows exactly SYSTEM and the current user. Every product
/// file that needs it is proved through this door by its own `#[cfg(windows)]`
/// test — `vault.dat`, `settings.toml`, `bookmarks.toml` and its backups, the
/// transfer journal, the private edit directory, the audit log.
#[cfg(windows)]
pub fn check_owner_only(path: &Path) -> Result<(), FsError> {
    win_dacl::check(path)
}

/// The current user's SID as a string (Windows) — the identity the owner-only
/// DACL names, for a test that wants to say which SID it expected.
#[cfg(windows)]
pub fn owner_sid() -> io::Result<String> {
    win_dacl::owner_sid()
}

/// An atomic write with a typed error: temporary file (`temp_path`) → `fsync` →
/// `rename` over `target` → `fsync` of the directory. An interruption at any
/// moment leaves the **old** file untouched.
///
/// The directory is **not** created here: the caller knows whether it needs one
/// (for `settings.toml` it is `Settings::update` that creates it before taking
/// the lock, because `create_new` creates a file, not a directory).
///
/// A failure deletes the temporary file: a user in the config directory must not
/// see a `settings.toml.<pid>.tmp` that describes no valid state, and the next
/// attempt would find it as its own "old" content. That holds for a refused
/// symbolic link too: `remove_file` removes the **link**, not its target, so
/// refusing is safe even when the write fails.
///
/// `sync` enters as an argument for the same reason as in `publish`: an executed
/// test must be able to replace the sync step and see that it was called, and
/// that its error reaches the caller. The public function passes `sync_dir`.
pub fn write_atomic_detailed(target: &Path, bytes: &[u8]) -> Result<(), FsError> {
    write_atomic_with_sync(target, bytes, sync_dir)
}

/// The body of `write_atomic_detailed`, with a replaceable sync step.
fn write_atomic_with_sync(
    target: &Path,
    bytes: &[u8],
    sync: fn(&Path) -> Result<(), FsError>,
) -> Result<(), FsError> {
    use io::Write as _;

    let tmp = temp_path(target);
    let written = (|| -> Result<(), FsError> {
        let mut f = open_temp_file(&tmp)?;
        f.write_all(bytes)
            .map_err(|e| FsError::new("cannot write temporary file", &tmp, e))?;
        f.sync_all()
            .map_err(|e| FsError::new("cannot sync temporary file", &tmp, e))?;
        publish(&tmp, target, sync)
    })();
    if written.is_err() {
        // Best effort: someone else's error on deletion must not hide the real
        // write error, and there is no `Drop` for this case.
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// An atomic copy with a typed error: `from` is read into a temporary file
/// (`temp_path(&to)`) → `fsync` → `rename` over `to` → `fsync` of the directory.
///
/// Why not `fs::copy`: `copy` to a fixed name is an **atomic-truncate+write** —
/// a reader of that file sees empty or half-written content, and `copy` carries
/// the source permissions too, so a backup of a secret would get the permission
/// the source had. That is the same reason `settings.toml` and `bookmarks.toml`
/// use neither `fs::copy` nor `fs::write`.
///
/// `sync` enters as an argument for the same reason as in `write_atomic_with_sync`;
/// the public function passes `sync_dir`.
pub fn copy_atomic_detailed(from: &Path, to: &Path) -> Result<(), FsError> {
    copy_atomic_with_sync(from, to, sync_dir)
}

/// The body of `copy_atomic_detailed`, with a replaceable sync step.
fn copy_atomic_with_sync(
    from: &Path,
    to: &Path,
    sync: fn(&Path) -> Result<(), FsError>,
) -> Result<(), FsError> {
    let mut src = File::open(from)
        .map_err(|e| FsError::new("cannot open source file for reading", from, e))?;
    let tmp = temp_path(to);
    let written = (|| -> Result<(), FsError> {
        let mut dst = open_temp_file(&tmp)?;
        io::copy(&mut src, &mut dst)
            .map_err(|e| FsError::new("cannot copy source into temporary file", &tmp, e))?;
        dst.sync_all()
            .map_err(|e| FsError::new("cannot sync temporary file", &tmp, e))?;
        publish(&tmp, to, sync)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// All three tests claim POSIX permissions, so the whole module is under `unix` —
/// on Windows there is neither `mode` nor `set_permissions` to claim.
/// Windows only: the error a name gives while another handle is still closing a
/// just-deleted (or just-replaced) file. The file is **delete pending** until its
/// last handle closes; `CreateFile` and `MoveFileEx` on that name fail with
/// `ERROR_ACCESS_DENIED` (5) or `ERROR_SHARING_VIOLATION` (32), and a moment
/// later the name is free. Always `false` elsewhere.
pub(crate) fn is_transient_windows_denial(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32))
}

/// How long `retry_transient` keeps trying before it gives the error back.
const TRANSIENT_RETRY_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// Runs `op`, retrying while it fails with the Windows delete-pending denial
/// (see `is_transient_windows_denial`), for at most `TRANSIENT_RETRY_BUDGET`.
fn retry_transient<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let start = std::time::Instant::now();
    loop {
        match op() {
            Err(e)
                if is_transient_windows_denial(&e) && start.elapsed() < TRANSIENT_RETRY_BUDGET =>
            {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            other => return other,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    /// Test directory: a name with the PID and a counter, in
    /// `std::env::temp_dir()`.
    ///
    /// Why not `tempfile`: the crate must stay **dependency-free**, and
    /// `tempfile` would be a `dev-dependency` — so still a dependency in
    /// `Cargo.toml`. The directory is removed in the guard's `Drop`, so nobody
    /// cleans it by hand.
    struct TmpDir(PathBuf);

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn tmpdir(tag: &str) -> TmpDir {
        let base = std::env::temp_dir();
        for n in 0..1_000u32 {
            let p = base.join(format!("emuterra-fsutil-{tag}-{}-{n}", std::process::id()));
            match fs::create_dir(&p) {
                Ok(()) => return TmpDir(p),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{}: {e}", p.display()),
            }
        }
        panic!("no free name in {}", base.display());
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    /// The body of a function in `src/lib.rs`: the part of the text after the
    /// `signature`, up to the first closing brace in column 0.
    ///
    /// One copy for all guards of this module (it used to be written out twice,
    /// with different closing patterns), and the **signature is assembled at
    /// runtime**: a guard reads `lib.rs` as text, so a literally written
    /// signature would find **its own** line and pass without a single call in
    /// the source.
    fn function_body<'a>(src: &'a str, signature: &str) -> &'a str {
        src.split_once(signature)
            .map_or_else(
                || panic!("`lib.rs` has no `{signature}` — the guard is stale"),
                |(_, after)| after,
            )
            .split_once("\n}\n")
            .map_or_else(
                || panic!("the body of `{signature}` is not closed by a brace in column 0"),
                |(body, _)| body,
            )
    }

    // Directories that the sync has recorded in this test.
    //
    // `thread_local` without a `Mutex`: `cargo test` gives every test its own
    // thread, so there is no sharing — and no static variable that would require
    // locking. It is written by `sync_that_only_records` — an `fn` pointer cannot
    // carry its own `Vec`, so the state has to live in the thread that called it.
    thread_local! {
        static SYNCED: std::cell::RefCell<Vec<PathBuf>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A replaceable sync step that only records the directory and **does
    /// nothing**. Executed tests use it to prove that `publish` calls the step.
    fn sync_that_only_records(dir: &Path) -> Result<(), FsError> {
        SYNCED.with(|v| v.borrow_mut().push(dir.to_path_buf()));
        Ok(())
    }

    /// **Both writers call the directory sync — by execution, not structurally.**
    ///
    /// This is the test that was missing: a mutation that removes the sync call
    /// from `publish` brought down **no** executed test (only the structural
    /// guard), because an `fsync` of a directory has no consequence readable from
    /// outside. So the step enters as an argument (`fn(&Path) -> Result<(), FsError>`)
    /// and is mirrored here into a `Vec`, so the claim looks at **what `publish`
    /// did**, not at what is written in the source.
    ///
    /// It is `*_with_sync` (the writer's body) that is called, not the public
    /// `*_detailed`: the public wrapper passes `sync_dir`, and here we could not
    /// see that the step was called at all. **That link**
    /// (`write_atomic_detailed`/`copy_atomic_detailed` → `sync_dir`) therefore
    /// stays structural, in
    /// `publish_is_wired_to_sync_dir_and_public_writers_pass_the_real_step`.
    ///
    /// It also claims **which** directory is synced (the `parent` of the target
    /// file): a call on the wrong directory would be just as silently wrong as a
    /// missing call, and the error message (`cannot sync directory after
    /// rename: <dir>`) names exactly that directory.
    #[test]
    fn both_writers_call_directory_sync() {
        let d = tmpdir("sync");
        let p = d.0.join("file.toml");
        let source = d.0.join("source.toml");
        fs::write(&source, b"content").unwrap();

        SYNCED.with(|v| v.borrow_mut().clear());
        write_atomic_with_sync(&p, b"write", sync_that_only_records).unwrap();
        let after_write = SYNCED.with(|v| v.borrow().clone());
        assert_eq!(
            after_write,
            vec![d.0.clone()],
            "the write must sync the directory of the target file"
        );

        let q = d.0.join("source.toml.1");
        SYNCED.with(|v| v.borrow_mut().clear());
        copy_atomic_with_sync(&source, &q, sync_that_only_records).unwrap();
        let after_copy = SYNCED.with(|v| v.borrow().clone());
        assert_eq!(
            after_copy,
            vec![d.0.clone()],
            "the copy must sync **its own** target directory, not the source's \
             (a backup into another directory stays without a name sync)"
        );
    }

    /// **The directory-sync error reaches the caller and does not claim the write
    /// was not published.**
    ///
    /// This is the other half of the same claim: `publish` does not hide the
    /// `Err` from the sync step (see the `publish` doc: "So that is not hidden"),
    /// and that is the only way to see that the call is **used** — not merely
    /// that it exists. The test installs a replaceable step that fails and looks
    /// at two things: the message that names the step, and the file on disk (a
    /// successful `rename` is not repackaged as "the write did not succeed").
    #[test]
    fn directory_sync_error_is_not_hidden() {
        let d = tmpdir("sync-error");
        let p = d.0.join("file.toml");

        let e = write_atomic_with_sync(&p, b"published", |dir| {
            Err(FsError::new(
                "cannot sync directory after rename",
                dir,
                io::Error::from(io::ErrorKind::InvalidInput),
            ))
        })
        .unwrap_err();

        assert_eq!(
            fs::read(&p).unwrap(),
            b"published",
            "the `rename` succeeded before the sync: the message must not claim the \
             write was not published, nor repackage it as failed"
        );
        assert_eq!(
            e.kind(),
            io::ErrorKind::InvalidInput,
            "the error of the sync step must reach the caller as it is: {e}"
        );
        assert_eq!(
            e.path, d.0,
            "the sync step must receive the **directory of the target file** — the \
             error message names that directory, so a wrong path here also means a \
             wrong message: {e}"
        );
        assert!(
            e.to_string().contains("cannot sync directory after rename"),
            "the message must name the step that failed: {e}"
        );
        assert_eq!(
            fs::read_dir(&d.0).unwrap().count(),
            1,
            "the directory stays without a temporary file even after this failure: {:?}",
            names(&d.0)
        );
    }

    /// Three `#[cfg(unix)]` tests in `vault.rs` and `keyring_index.rs` claim only
    /// the **result** (`0600` on disk), so they would pass with the old code too:
    /// `create` followed by `chmod` gives the same `st_mode`. This test cannot
    /// see the call itself, but it can see that the permission **arises** in the
    /// `open` — under `umask 0022` a file without `.mode(0o600)` comes out
    /// `0644`, so `assert_eq` fails.
    ///
    /// Caveat: under `umask 0077` this test sees `0600` even without `.mode()`,
    /// so the mechanism additionally relies on
    /// `permission_restriction_happens_only_for_a_file_that_already_existed`.
    #[test]
    fn new_file_permission_comes_from_mode_not_chmod() {
        let d = tmpdir("mode");
        let p = d.0.join("new.tmp");

        let f = create_owner_only(&p).unwrap();
        let m = mode(&p);
        assert_eq!(
            m, 0o600,
            "a file this process creates must get its permission from `mode` in the \
             `open` itself, not from a `chmod` afterwards: {m:o}"
        );
        // The open descriptor carries the same permission as the file on disk —
        // `File::metadata` does not go through `umask` nor through
        // `set_permissions` after opening.
        assert_eq!(
            f.metadata().unwrap().permissions().mode() & 0o777,
            0o600,
            "the descriptor and the file on disk must have the same permission: {p:?}"
        );
    }

    /// A leftover file is a legitimate second case: it exists on disk, so its
    /// permission is **narrowed**. The content is overwritten — that is
    /// `File::create` behaviour that both writers expect.
    #[test]
    fn leftover_file_is_restricted_and_stays_overwritten() {
        let d = tmpdir("leftover");
        let p = d.0.join("leftover.tmp");
        fs::write(&p, b"left over from an interrupted write").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            mode(&p),
            0o644,
            "the cause of the problem: a file with the permission from umask"
        );

        let f = create_owner_only(&p).unwrap();
        assert_eq!(
            mode(&p),
            0o600,
            "a leftover temporary file must not carry its permission onto the final one"
        );
        assert_eq!(
            f.metadata().unwrap().len(),
            0,
            "`create_owner_only` overwrites existing content, just like `File::create`"
        );
    }

    /// The predicate itself, executed — which is strictly better than the source
    /// grep it replaced for the branch's condition.
    #[test]
    fn a_directory_on_the_path_counts_as_taken_on_both_platforms() {
        // A temporary directory of this crate's own making, because this crate has
        // no dev-dependency to borrow: it imports no C library and keeps
        // `unsafe` inside the one Windows DACL module, and `tempfile` is a
        // dependency like any other. `lock.rs` has
        // its own `TmpDir` for the same reason; this one is four lines and does
        // not need to be shared across modules.
        let base = std::env::temp_dir().join(format!(
            "emuterra-fsutil-taken-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let occupied = base.join("a-directory");
        fs::create_dir(&occupied).unwrap();
        let free = base.join("nothing-here");

        let denied = io::Error::new(io::ErrorKind::PermissionDenied, "denied");
        assert!(
            path_is_taken(&denied, &occupied),
            "a directory is on the path, so it is taken — this is the Windows case \
             (`ERROR_ACCESS_DENIED` for what Unix calls `EEXIST`) and the reason the \
             predicate exists"
        );
        assert!(
            !path_is_taken(&denied, &free),
            "nothing is on the path, so `PermissionDenied` is an ordinary permission \
             problem and calling it \"taken\" would send the stale-lock branch after a \
             file that was never there"
        );
        let exists = io::Error::new(io::ErrorKind::AlreadyExists, "exists");
        assert!(
            path_is_taken(&exists, &free),
            "`AlreadyExists` is taken whatever `symlink_metadata` says about the path"
        );
        assert!(
            !path_is_taken(&io::Error::new(io::ErrorKind::NotFound, "gone"), &occupied),
            "a missing file on an occupied path is still an error and not a leftover"
        );
        let _ = fs::remove_dir_all(&base);
    }

    /// A safety net for what no executed test can see: the `set_permissions` call
    /// must not stand in the way of a file that **has just arisen**. A regression
    /// of "set the permission after creating" — exactly the window that `mode`
    /// closes — gives the same `st_mode` as correct code, so an executed claim
    /// would be invisible. Here the **structure of the source** is guarded: the
    /// restriction must sit in the branch that opens only on `AlreadyExists`, and
    /// `.mode(0o600)` must stay in the function body.
    ///
    /// This is not a proof but a guard: it looks at the order in the source, not
    /// at behaviour.
    #[test]
    fn permission_restriction_happens_only_for_a_file_that_already_existed() {
        // The source is **compiled in**, not read from `CARGO_MANIFEST_DIR` at
        // run time: that path is fixed when the test binary is built, and a
        // binary reused from a worktree that has since been removed read a file
        // that no longer existed.
        let src = include_str!("lib.rs").to_string();
        // The range is the **body of `open_temp_file`**, from the signature to
        // the brace in column 0, and not the whole file: the module doc and the
        // function doc both **name** `set_permissions` and `mode` in words, and
        // order in prose means nothing.
        //
        // The anchor is `open_temp_file`, not the public `create_owner_only`,
        // because since M16 `create_owner_only` is a **wrapper** — the permission
        // is not changed in it.
        let body = function_body(&src, &["fn", "open_temp_file"].join(" "));
        assert!(
            body.contains(".mode(0o600)"),
            "`open_temp_file` without `.mode(0o600)` means a new file gets its \
             permission from `umask`"
        );
        let check = body.find("symlink_metadata").unwrap_or_else(|| {
            panic!(
                "`open_temp_file` does not ask `symlink_metadata` before opening the \
                 existing file, so a symbolic link at the temporary file path becomes \
                 the target of the write (M13)"
            )
        });
        // `path_is_taken`, not the `AlreadyExists` literal. The branch's condition
        // moved into that predicate (Windows answers `ERROR_ACCESS_DENIED`, not
        // `EEXIST`, for a directory on the path), so a guard that still looked for
        // the literal would have been guarding a string that is no longer there —
        // green, and about nothing.
        //
        // What the guard can no longer check by looking here is the predicate's
        // own content, so [`path_is_taken`] has an executed test instead: it is a
        // function, and a function can be called. A source grep was the only
        // option while the rule was a literal in a branch.
        let already_exists = body.find("path_is_taken").unwrap_or_else(|| {
            panic!(
                "`open_temp_file` does not separate a new file from an existing one, so \
                 `mode` does not cover the leftover temporary file case"
            )
        });
        let restriction = body.find("set_permissions").unwrap_or_else(|| {
            panic!(
                "`set_permissions` is gone — a leftover temporary file carries the \
                 permission from umask"
            )
        });
        assert!(
            already_exists < restriction,
            "`set_permissions` stands before `AlreadyExists`: the permission of a \
             file that has just been created passes through `chmod`, and that is the \
             window that `mode` closes"
        );
        // M13: a continuation check before `AlreadyExists` means every existing
        // file goes through it, so `truncate` is never executed on a link.
        assert!(
            already_exists < check,
            "`symlink_metadata` must precede the `AlreadyExists` branch so that it \
             covers an existing temporary file"
        );
        let opening = body.find("truncate(true)").unwrap_or_else(|| {
            panic!("`open_temp_file` no longer opens an existing temporary file")
        });
        assert!(
            check < opening,
            "`truncate` opens before the check whether the path is a regular file — \
             that order is precisely M13"
        );
    }

    /// **Directory sync really works on this platform.**
    ///
    /// M14 asked for a check, not an assumption: `File::open` of a directory is
    /// not universal, and a call that silently does nothing is worse than no
    /// call. So this test has two ends:
    ///
    /// * a real directory is opened and synced **without an error** — that is
    ///   the platform on which the claim "the directory is synced" can be stated,
    ///   and the one the restriction on `sync_dir` refers to;
    /// * the same function on a path that is **not** a directory **fails** — the
    ///   `Ok(())` body would not pass this test, so the claim distinguishes
    ///   `fsync` from a silent skip.
    ///
    /// **What the test cannot see** is recorded on `sync_dir`: that `sync_all` is
    /// **called** on a directory. A call into the kernel has no consequence
    /// readable from outside. The link `publish` → step is covered by execution
    /// (`both_writers_call_directory_sync`), and the link step → `sync_all`
    /// structurally (`publish_is_wired_to_sync_dir_and_public_writers_pass_the_real_step`).
    #[cfg(not(windows))]
    #[test]
    fn directory_sync_opens_a_real_directory() {
        let d = tmpdir("dir");

        sync_dir(&d.0).unwrap_or_else(|e| {
            panic!(
                "a directory opens on this platform for syncing: {e} (if this is the \
                 `#[cfg(windows)]` no-op, the claim in the module doc does not hold)"
            )
        });

        let e = sync_dir(&d.0.join("not-here")).unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::NotFound,
            "a path that is not a directory fails with `ENOENT` — proof that `sync_dir` \
             really opens and does not skip: {e}"
        );
    }

    /// `write_atomic` is the whole publication mechanism: the content on disk is
    /// either complete or the old one, and the permission is `0600` from the very
    /// arising of the file.
    #[test]
    fn writing_is_atomic_and_gives_the_file_the_owner_permission() {
        let d = tmpdir("write");
        let p = d.0.join("file.toml");
        fs::write(&p, b"old").unwrap();

        write_atomic_detailed(&p, b"new content").unwrap();

        assert_eq!(fs::read(&p).unwrap(), b"new content");
        assert_eq!(
            mode(&p),
            0o600,
            "`rename` does not change permissions, so `mode` must give the permission \
             at the very creation"
        );
        assert_eq!(
            fs::read_dir(&d.0).unwrap().count(),
            1,
            "the directory stays without a temporary file after success"
        );
    }

    /// A failed write leaves no temporary file. The failure is provoked by making
    /// the target **a directory**: the temporary file is created and written, and
    /// the `rename` over a directory fails (`EISDIR`).
    #[test]
    fn failed_write_leaves_no_temporary_file() {
        let d = tmpdir("fail");
        let p = d.0.join("target.toml");
        fs::create_dir(&p).unwrap();

        let e = write_atomic_detailed(&p, b"content").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::IsADirectory, "message: {e}");
        assert_eq!(
            fs::read_dir(&d.0).unwrap().count(),
            1,
            "the directory holds only the obstacle (the target), without \
             `.<pid>.tmp`: {:?}",
            names(&d.0)
        );
    }

    /// **M16 — the error carries the path.** While `write_atomic` returned a bare
    /// `io::Error`, the message was "Is a directory (os error 21)": nobody knows
    /// **which file** and **what** was being done. The four callers therefore each
    /// added their own wording (`cannot write …`, `cannot serialize …`), so the
    /// same error had four shapes.
    ///
    /// The test is a discriminator: the old error contains neither the path nor
    /// the name of the operation, so both `assert`s fail on the code that was
    /// here before the change.
    #[test]
    fn error_names_the_operation_and_the_path() {
        let d = tmpdir("error");
        let p = d.0.join("target.toml");
        fs::create_dir(&p).unwrap();

        let e = write_atomic_detailed(&p, b"content").unwrap_err();
        let message = e.to_string();

        assert!(
            message.contains("cannot publish"),
            "the message must name **what was being done**, not only the system code: \
             {message}"
        );
        assert!(
            message.contains(&p.display().to_string()),
            "the message must name the path in question: {message}"
        );
    }

    /// **M13 — a symbolic link at the temporary file path must not be followed.**
    ///
    /// The temporary file name carries a PID, so nobody else in this process
    /// touches it — unless something deliberately puts a **symbolic link** at
    /// exactly that name. `create_new` (`O_CREAT|O_EXCL`) cannot overwrite such a
    /// link (the link exists → `EEXIST`), so the write falls to the **next** step:
    /// opening the existing file, which until now followed the link and
    /// **overwrote the target**.
    ///
    /// It is not privilege escalation (it is all the same user), but it is a
    /// habit that gets copied into every later writer. The test claims **both**
    /// end states: the target of the link keeps its content, and no file (nor a
    /// link) takes the place of the temporary file.
    #[test]
    fn symbolic_link_at_the_temporary_file_path_is_not_followed() {
        let d = tmpdir("link");
        let target_of_link = d.0.join("target.txt");
        fs::write(&target_of_link, b"content that must not be wiped").unwrap();
        let target = d.0.join("file.toml");
        let temporary = temp_path(&target);
        std::os::unix::fs::symlink(&target_of_link, &temporary).unwrap();

        let e = write_atomic_detailed(&target, b"new content").unwrap_err();

        assert_eq!(
            fs::read(&target_of_link).unwrap(),
            b"content that must not be wiped",
            "the target of the symbolic link was **overwritten** — the writer opened \
             the link instead of the file (message: {e})"
        );
        assert!(
            !target.exists(),
            "a link instead of content reached the place of the target file: {:?}",
            names(&d.0)
        );
        assert!(
            !temporary.is_symlink() && !temporary.exists(),
            "after the failure the temporary file must be deleted and not replaced by \
             a rectangle through the link: {:?}",
            names(&d.0)
        );
    }

    /// The same paragraph one level lower: `create_owner_only` alone, without
    /// `write_atomic`.
    ///
    /// The claim is about the **kind** of the error, not the message:
    /// `ErrorKind::InvalidInput` is this crate's decision ("this is not a file I
    /// may overwrite"), so `assert_eq` is deliberate — a change to `Other` or
    /// `PermissionDenied` would mean the caller can no longer tell a refusal from
    /// a genuine permission problem.
    #[test]
    fn opening_a_symbolic_link_is_refused_with_an_invalid_input_error() {
        let d = tmpdir("link2");
        let target_of_link = d.0.join("target.txt");
        fs::write(&target_of_link, b"target").unwrap();
        let temporary = d.0.join("file.toml.1234.tmp");
        std::os::unix::fs::symlink(&target_of_link, &temporary).unwrap();

        let e = create_owner_only(&temporary).unwrap_err();

        assert_eq!(
            e.kind(),
            io::ErrorKind::InvalidInput,
            "refusing a symbolic link must be recognisable as invalid input: {e}"
        );
        assert_eq!(
            fs::read(&target_of_link).unwrap(),
            b"target",
            "the target of the link is untouched: {e}"
        );
    }

    /// **M14 — `sync_dir` is wired to `publish`, the public writers pass the real
    /// step, and the step that promises `fsync` really calls it.**
    ///
    /// This is a guard of the **structure**, and it no longer **stands in for
    /// coverage**: the claim "both writers call the sync" has an executed test
    /// (`both_writers_call_directory_sync`), and the claim "the error is not
    /// hidden" has another (`directory_sync_error_is_not_hidden`). What lies
    /// **beyond** the reach of an executed test — and is therefore the only thing
    /// this guard can see — are two links that live in the text:
    ///
    /// * the public writers pass **`sync_dir`** and not some other function (so
    ///   that the replaceable step in the test is not the only route to
    ///   `publish`);
    /// * `sync_dir` on Unix really calls **`sync_all`** on the opened directory
    ///   (and that is the `#[cfg(not(windows))]` branch; on Windows it is a no-op
    ///   and is claimed as such, not as "it is synced").
    ///
    /// The original claim was that the `rename` can be lost on a power failure
    /// precisely because the directory is not synced, and that a file `fsync` does
    /// not cover it.
    #[test]
    fn publish_is_wired_to_sync_dir_and_public_writers_pass_the_real_step() {
        // Compiled in, for the reason given in the test above.
        let src = include_str!("lib.rs").to_string();

        let publish_body = function_body(&src, &["fn", "publish"].join(" "));
        assert!(
            publish_body.contains("rename"),
            "`publish` must keep `rename` (without it there is no atomic publication)"
        );
        assert!(
            publish_body.contains("sync("),
            "`publish` must **call** the received sync step: a file `fsync` does not \
             cover the directory name, so the `rename` can be lost on a power failure"
        );

        // Both writers reach `publish`, and the public wrappers pass `sync_dir`.
        for writer in ["write_atomic_with_sync", "copy_atomic_with_sync"] {
            let body = function_body(&src, &["fn", writer].join(" "));
            assert!(
                body.contains("publish("),
                "`{writer}` goes around `publish`, so the directory is not synced"
            );
        }
        for wrapper in ["write_atomic_detailed", "copy_atomic_detailed"] {
            let body = function_body(&src, &["fn", wrapper].join(" "));
            assert!(
                body.contains("sync_dir"),
                "`{wrapper}` must pass `sync_dir`: the replaceable step from the tests \
                 is then not the only route to `publish`, and the public caller does \
                 not get a silent no-sync variant"
            );
        }

        #[cfg(not(windows))]
        {
            let unix_sync = function_body(&src, &["fn", "sync_dir"].join(" "));
            assert!(
                unix_sync.contains("sync_all"),
                "the Unix `sync_dir` must call `sync_all` on the directory; an `Ok(())` \
                 body or only `File::open` does not preserve the file name"
            );
        }
    }

    /// `copy_atomic` copies the content, not the source permissions: a backup of
    /// a secret must be `0600` regardless of how the source arose.
    ///
    /// The old `fs::copy` would have given `0644` here (`copy` carries the source
    /// permissions), so this `assert_eq` fails on the old mechanism.
    #[test]
    fn copy_gives_the_owner_permission_not_the_source_permission() {
        let d = tmpdir("copy");
        let source = d.0.join("source.toml");
        fs::write(&source, b"secret with hosts").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o644)).unwrap();
        let target = d.0.join("source.toml.1");

        copy_atomic_detailed(&source, &target).unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"secret with hosts");
        assert_eq!(
            mode(&target),
            0o600,
            "`copy_atomic` must not carry the source permission the way `fs::copy` did"
        );
        assert_eq!(
            fs::read_dir(&d.0).unwrap().count(),
            2,
            "no temporary file after success: {:?}",
            names(&d.0)
        );
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .expect("the directory exists")
            .map(|e| {
                e.expect("a readable entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        v.sort();
        v
    }
}
