//! The **SFTP backend** — the transfer engine's `Backend` over SFTP.
//!
//! ## What this module is
//!
//! The engine ([`emuterra_transfer`]) is sans-IO: it decides *what* happens
//! — read this chunk, write that chunk, replace the destination — and answers
//! with actions. Somebody else has to **do** them. This module is that
//! somebody else, over SFTP and the local filesystem.
//!
//! The engine's actions carry their paths as `String`s, and **a remote name is
//! bytes**. Those two facts do not fit together, and the fitting is this module's
//! first decision: the backend keeps its own table of tasks, and the table holds
//! the remote path as [`RemotePath`] — the bytes, exactly as the server sent them.
//! The engine's strings are used for what they are good at (naming the part file,
//! saying which task is which), and the bytes are what reach the server.
//!
//! ## The seven decisions
//!
//! * **The destination is replaced only at the end**. The bytes go to
//!   `<name>.emuterra-part-<id>` and are renamed over the destination after the
//!   verification passes. A cancelled or failed transfer leaves the destination
//!   exactly as it was.
//! * **The rename is `posix-rename@openssh.com` when the server offers it**,
//!   because the v3 `RENAME` refuses an existing target and an atomic replace
//!   needs a rename that overwrites. Without the extension the fallback is
//!   *move aside, then rename* — the destination is **not** destroyed, and
//!   the window in which the file is not there is **recorded in the log**,
//!   because it is a fact a person may need.
//! * **The protocol's **code** says that the target is there**: the status code
//!   **9** (`SSH_FX_FILE_ALREADY_EXISTS`) is decoded as itself and is the answer
//!   to *"is the target there?"*. The server's **sentence** is not evidence —
//!   OpenSSH's own server answers the code with the one word *"rename"*, and a
//!   sentence such as *"the parent directory does not exist"* matches the other
//!   way.
//! * **A server with no usable rename at all** falls back to a **direct write**:
//!   the part file's bytes are copied over the destination and the part file is
//!   removed. The bytes are not lost, and the fallback is **logged**.
//! * **A refused offset write switches that file to an append stream**. A server
//!   that cannot write at an offset gets the bytes at the end of the file instead
//!   — the file is then the bytes in the order they arrived, which is the price of
//!   a server that cannot do better.
//! * **`ENOSPC` pauses every task on that side** with the reason. The engine does
//!   the pausing; this module's job is to tell the two apart — SFTP v3 has **no**
//!   "out of space" code, so the server's own sentence is the signal.
//! * **The attributes are kept when the person asks** (`sftp.preserve_attributes`)
//!   and **the ownership never fails the transfer**: a server that refuses
//!   the owner is asked again without it, and a server that refuses that too
//!   is **recorded** and the transfer carries on.
//! * **A name that cannot be a local name is refused, per file, with the reason**
//!   — never mangled into a different name. The rule is a **pure function**
//!   ([`local_name_problem`]), so it is testable on every platform even where the
//!   platform's own rules are not in force.
//!
//! ## The runtime
//!
//! The engine's `Backend` is **synchronous** and the SFTP client is
//! **asynchronous**, so the backend owns a `tokio` runtime and **blocks** on
//! it: the engine is driven from a plain thread, and every action is
//! performed to completion before the next one starts. The backend is
//! therefore **not** to be driven from inside a `tokio` task — a caller that
//! does that must use `spawn_blocking`.
//!
//! ## What the tests use
//!
//! Nothing here needs a host: the tests run over `tokio::io::duplex` against
//! the crate's own in-process server ([`crate::test_server`]), and every
//! fault — a refused rename, a refused offset write, a full
//! disk, a dropped stream — is a switch on that server.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use emuterra_session::Settings;
use emuterra_transfer::{Action, Backend, Event, Side, TaskId, TransferError};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::client::{ClientConfig, SftpClient, SftpError, POSIX_RENAME_EXTENSION};
use crate::codec::{OpenFlags, StatusCode};
use crate::{Attrs, RemotePath};

/// The megabytes in a byte.
const MB: u64 = 1024 * 1024;

/// Which way the bytes go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// From this machine to the server.
    Upload,
    /// From the server to this machine.
    Download,
}

/// How the bytes reach the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Every chunk at its own offset — the normal case.
    Offset,
    /// Every chunk at the end of the file.
    Append,
}

/// What went wrong in the backend.
#[derive(Debug)]
pub enum BackendError {
    /// The server refused a request, or the stream failed.
    Sftp(SftpError),
    /// A file on this machine could not be read or written.
    Io(std::io::Error),
    /// The runtime could not be built.
    Runtime(String),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sftp(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Runtime(detail) => write!(f, "the runtime could not be built: {detail}"),
        }
    }
}

impl std::error::Error for BackendError {}

impl From<SftpError> for BackendError {
    fn from(error: SftpError) -> Self {
        Self::Sftp(error)
    }
}

impl From<std::io::Error> for BackendError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// The settings the backend reads.
///
/// The four keys are their **first product readers**:
/// `transfer.atomic_replace` and `transfer.atomic_replace_space_threshold_mb`
/// are read by the engine as well, and this module reads them for the **log**
/// — a person who wants to know why a transfer did not use a part file gets
/// the answer in the backend's notes. `sftp.preserve_attributes` and
/// `sftp.follow_symlinks` are read here and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendSettings {
    /// `transfer.atomic_replace` — the engine writes to a part file.
    pub atomic_replace: bool,
    /// `transfer.atomic_replace_space_threshold_mb` — above this the atomic
    /// replace is skipped, so the disk is not filled twice over.
    pub atomic_replace_space_threshold_bytes: u64,
    /// `sftp.preserve_attributes` — keep the permissions and the times.
    pub preserve_attributes: bool,
    /// `sftp.follow_symlinks` — follow a symbolic link to a directory.
    pub follow_symlinks: bool,
    /// `transfer.max_depth` — how many levels a copied tree may be.
    ///
    /// It is the **other half** of the loop protection: the walk's visited
    /// set stops a link to an ancestor, and this stops a tree that is deep for
    /// no reason a person asked for.
    pub max_depth: usize,
}

impl BackendSettings {
    /// Reads the four keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`), so this module holds no second copy of
    /// a default that could drift away from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        let threshold =
            usize::try_from(settings.int_or_default("transfer.atomic_replace_space_threshold_mb"))
                .unwrap_or(0) as u64;
        Self {
            atomic_replace: settings.bool_or_default("transfer.atomic_replace"),
            atomic_replace_space_threshold_bytes: threshold.saturating_mul(MB),
            preserve_attributes: settings.bool_or_default("sftp.preserve_attributes"),
            follow_symlinks: settings.bool_or_default("sftp.follow_symlinks"),
            max_depth: settings.int_or_default("transfer.max_depth").max(1) as usize,
        }
    }
}

/// Which platform's rules a name is checked against.
///
/// The Windows rules are checked **on every platform** when the target says
/// so: the rule is a pure function, and a function that can only be tested
/// where it applies is a function nobody tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameTarget {
    /// The machine this program runs on.
    ThisMachine,
    /// Windows' rules, whatever machine this is.
    Windows,
}

/// The characters Windows does not allow in a name.
const WINDOWS_ILLEGAL: &[u8] = b"\\:*?\"<>|";

/// The names Windows reserves.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The reason a remote name cannot be used as a **local** name, or `None`.
///
/// > A name that cannot be a **local** name (not UTF-8 on Windows, or one of
/// > `\ : * ? " < > |` on Windows, or `NUL` anywhere) is **refused per file
/// > with the reason** on a download — never mangled into a different name
/// > silently.
///
/// and the two rules that hold **everywhere** — an empty name, and a name
/// that holds a zero byte or a slash — because a path is a path on every
/// platform.
///
/// The reason is a **sentence**, because it is what a person reads: "the name
/// holds a character Windows does not allow" says what to do about it, and
/// "invalid name" does not.
pub fn local_name_problem(name: &[u8], target: NameTarget) -> Option<String> {
    if name.is_empty() {
        return Some("the name is empty".to_string());
    }
    if name == b"." || name == b".." {
        return Some("the name is a directory's own name".to_string());
    }
    if name.contains(&0) {
        return Some("the name holds a zero byte".to_string());
    }
    if name.contains(&b'/') {
        return Some("the name holds a slash".to_string());
    }
    let windows = match target {
        NameTarget::Windows => true,
        NameTarget::ThisMachine => cfg!(windows),
    };
    if !windows {
        return None;
    }
    if std::str::from_utf8(name).is_err() {
        return Some("the name is not valid UTF-8, which Windows cannot hold".to_string());
    }
    if let Some(byte) = name.iter().find(|byte| **byte < 0x20) {
        return Some(format!(
            "the name holds a control character (0x{byte:02x}), which Windows does not allow"
        ));
    }
    if let Some(byte) = name.iter().find(|byte| WINDOWS_ILLEGAL.contains(byte)) {
        return Some(format!(
            "the name holds '{}', which Windows does not allow in a name",
            *byte as char
        ));
    }
    let text = String::from_utf8_lossy(name);
    let base = text
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&base.as_str()) {
        return Some(format!("the name '{base}' is one Windows reserves"));
    }
    if text.ends_with(' ') || text.ends_with('.') {
        return Some("the name ends with a space or a dot, which Windows drops".to_string());
    }
    None
}

/// The local name of a remote name, or the reason there is none.
///
/// The bytes go into the name **unchanged** on a platform that can hold
/// them.
pub fn local_os_name(name: &[u8]) -> Result<OsString, String> {
    if let Some(reason) = local_name_problem(name, NameTarget::ThisMachine) {
        return Err(reason);
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(OsString::from(std::ffi::OsStr::from_bytes(name)))
    }
    #[cfg(not(unix))]
    {
        Ok(OsString::from(String::from_utf8_lossy(name).into_owned()))
    }
}

/// What a copy does with one entry of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    /// A file to copy.
    File {
        /// The name, as the server sent it.
        name: RemotePath,
        /// The size of the file.
        size: u64,
    },
    /// A directory to walk into.
    Directory {
        /// The name, as the server sent it.
        name: RemotePath,
    },
    /// An entry that is **not** copied, and why.
    Skipped {
        /// The name, as the server sent it.
        name: RemotePath,
        /// The reason, in words.
        reason: String,
    },
}

/// One transfer, as the backend knows it.
///
/// The remote path is **bytes** and the local path is a path; the two
/// `*_display` fields are the same paths as the **engine** sees them, so the
/// backend can tell the engine's part-file name from the engine's
/// destination name.
#[derive(Debug, Clone)]
pub struct TransferSpec {
    /// Which way the bytes go.
    pub direction: Direction,
    /// The remote path, as bytes.
    pub remote: RemotePath,
    /// The remote path as the engine sees it.
    pub remote_display: String,
    /// The local path.
    pub local: PathBuf,
    /// The local path as the engine sees it.
    pub local_display: String,
    /// The size of the source.
    pub size: u64,
    /// The modification time of the source, in seconds — zero means "not
    /// known".
    pub mtime: u64,
}

impl TransferSpec {
    /// An upload: from this machine to the server.
    pub fn upload(local: impl Into<PathBuf>, remote: RemotePath, size: u64, mtime: u64) -> Self {
        let local: PathBuf = local.into();
        Self {
            direction: Direction::Upload,
            remote_display: remote.to_string(),
            remote,
            local_display: local.to_string_lossy().into_owned(),
            local,
            size,
            mtime,
        }
    }

    /// A download: from the server to this machine.
    pub fn download(remote: RemotePath, local: impl Into<PathBuf>, size: u64, mtime: u64) -> Self {
        let local: PathBuf = local.into();
        Self {
            direction: Direction::Download,
            remote_display: remote.to_string(),
            remote,
            local_display: local.to_string_lossy().into_owned(),
            local,
            size,
            mtime,
        }
    }
}

/// The seam that flushes a file to the disk.
///
/// So the flush goes through this **trait**, and a test installs one that
/// counts.
///
/// The default is [`SyncToDisk`]: the file is opened and `sync_all`ed.
pub trait Flusher: Send + Sync {
    /// Flushes the file at `path` to the disk.
    ///
    /// The answer is the file system's own: a flush that fails is a fault,
    /// and the fault is reported rather than swallowed — a rename that
    /// publishes a name whose data is not on the disk is the outcome the part
    /// file exists to prevent.
    fn flush(&self, path: &Path) -> std::io::Result<()>;
}

/// The default flusher — the file is opened **for writing** and `sync_all`ed.
///
/// ## Why the handle is opened for writing
///
/// The handle is **not** opened read-only, and that is not a style choice:
/// Win32's `FlushFileBuffers` — which [`fs::File::sync_all`] calls — needs a
/// handle with `GENERIC_WRITE` and **refuses** a read-only one with
/// `ERROR_ACCESS_DENIED`. A read-only open therefore makes the flush fail on
/// Windows, and the flush is the last step of every download: the file would
/// never reach its destination.
///
/// The repository already knows the rule and does it the other way round:
/// `emuterra-fsutil`'s own atomic write calls `sync_all()` on a handle
/// opened **for writing**, and its comment records that a read-only open on
/// Windows cannot do the job.
///
/// The file is **not created**: a part file that is not there is a fault, and
/// a flush that made an empty file would hide it.
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncToDisk;

impl Flusher for SyncToDisk {
    fn flush(&self, path: &Path) -> std::io::Result<()> {
        emuterra_fsutil::open_write_no_follow(path, false, false)?.sync_all()
    }
}

/// The seam that renames a file.
///
/// So the rename goes through this **trait**, and a test installs one that
/// fails.
///
/// The default is [`OsRenamer`]: the file system's own rename.
pub trait Renamer: Send + Sync {
    /// Renames `from` to `to`.
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()>;
}

/// The default renamer — the file system's own rename.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsRenamer;

impl Renamer for OsRenamer {
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        fs::rename(from, to)
    }
}

/// The write the engine asked for.
///
/// The engine's `Action::Write` carries seven facts, and a function with
/// seven arguments is a function whose arguments can be put in the wrong
/// order — so they travel as **one** value.
struct WriteRequest {
    /// The task the chunk belongs to.
    task: TaskId,
    /// The chunk's number.
    chunk: u64,
    /// The offset in the file.
    offset: u64,
    /// How many bytes.
    len: u64,
    /// The channel to write on.
    channel: usize,
    /// The path the bytes go to — the part file, or the destination itself.
    path: String,
    /// Whether the transfer continues the bytes that are already in the file.
    resumed: bool,
}

/// The state of one task, as the backend holds it.
struct TaskState {
    /// The task's own facts.
    spec: TransferSpec,
    /// How the bytes reach the destination.
    mode: WriteMode,
    /// The open handle — the remote one for an upload and a download, and
    /// nothing for a download (whose file is opened per write).
    ///
    /// It is an **opaque** handle: the bytes the server sent, kept as
    /// they are, so that the request that closes it names the file the
    /// server opened.
    handle: Option<crate::Handle>,
    /// Where the next appended chunk goes.
    append_at: u64,
    /// Whether anything has been written yet.
    written: bool,
    /// The attributes to keep, when they are to be kept.
    keep: Option<Attrs>,
    /// Whether the atomic replace has already been reported.
    atomic_reported: bool,
    /// Whether the part file is **wanted** — the reason it is kept.
    ///
    /// A replace that failed leaves the **new bytes** in the part file, and
    /// the engine asks for a cleanup when a task fails. The cleanup would
    /// throw those bytes away, and then there is nothing at all: the old
    /// file is at the destination and the new bytes are gone.
    ///
    /// So a failed replace **keeps** the part file, and says so.
    keep_part: Option<String>,
    /// Whether the remote open/create of the part file succeeded: a part
    /// file that was never created is not there to remove.
    part_created: bool,
    /// Where an append stream has to be cut before it goes on: a chunk was
    /// stopped in the middle and its first bytes are at the end of the file.
    append_cut: Option<u64>,
}

/// Whether the person stopped the work the flag belongs to.
fn stopped(stop: Option<&AtomicBool>) -> bool {
    stop.is_some_and(|flag| flag.load(Ordering::SeqCst))
}

/// The SFTP backend.
///
/// It implements the transfer engine's `Backend` trait, so the engine and the
/// backend can be driven one after the other: the engine asks, the backend
/// does, and the backend's answers go back to the engine.
type ProgressCallback = Arc<dyn Fn(TaskId, u64, u64) + Send + Sync>;
type ChunkProgressCallback = dyn Fn(u64) + Send + Sync;

struct UploadWriteOptions<'a> {
    max_write: usize,
    truncate: bool,
    progress: Option<&'a ChunkProgressCallback>,
    stop: Option<&'a AtomicBool>,
}

struct RemoteWriteOptions<'a> {
    max_write: usize,
    pipeline_depth: usize,
    progress: Option<&'a ChunkProgressCallback>,
    progress_base: u64,
    stop: Option<&'a AtomicBool>,
}

pub struct SftpBackend<S> {
    /// The settings the backend reads.
    settings: BackendSettings,
    /// The configuration the client works under.
    client_config: ClientConfig,
    /// The runtime the work runs on.
    ///
    /// **Shared** (`Arc`), because a caller outside this crate may have to
    /// drive it: the transfer engine's verifier (in `emuterra-core`) reads the
    /// destination back, and the client's reader and writer tasks live on
    /// **this** runtime — a read on a runtime nobody drives waits for ever.
    runtime: Arc<tokio::runtime::Runtime>,
    /// The channels — the pool.
    clients: Vec<SftpClient<S>>,
    /// The tasks, by identifier.
    tasks: BTreeMap<u64, TaskState>,
    /// The bytes of the chunks that were read and are not written yet.
    held: BTreeMap<(u64, u64), Vec<u8>>,
    /// The log: the fallbacks and the refusals, in words.
    notes: Vec<String>,
    /// How often the attributes were set on the server.
    setstat_calls: usize,
    /// A coalesced per-chunk byte-progress callback, when a runner needs live rows.
    progress: Option<ProgressCallback>,
    /// Set when the chunk being moved is no longer wanted: no further request
    /// of it is sent.
    stop: Option<Arc<AtomicBool>>,
    /// The seam that flushes a file to the disk.
    ///
    /// It is a trait and not a call to `sync_all` because the rule it serves
    /// — the part file is flushed before it is renamed over the destination —
    /// has to be **countable** in a test (see [`Flusher`]).
    flusher: Arc<dyn Flusher>,
    /// The seam that renames a file.
    ///
    /// The default is [`OsRenamer`].
    renamer: Arc<dyn Renamer>,
}

impl<S> SftpBackend<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// A backend with a runtime and **no channel yet**.
    ///
    /// The channel is added with [`SftpBackend::add_channel`], because the
    /// server on the other end of the stream has to be running before the
    /// handshake — and the server is served on **this** runtime, which the
    /// caller reaches through [`SftpBackend::runtime`].
    pub fn new(settings: &Settings) -> Result<Self, BackendError> {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .map_err(|error| BackendError::Runtime(error.to_string()))?,
        );
        Ok(Self {
            settings: BackendSettings::from_settings(settings),
            client_config: ClientConfig::from_settings(settings),
            runtime,
            clients: Vec::new(),
            tasks: BTreeMap::new(),
            held: BTreeMap::new(),
            notes: Vec::new(),
            setstat_calls: 0,
            progress: None,
            stop: None,
            flusher: Arc::new(SyncToDisk),
            renamer: Arc::new(OsRenamer),
        })
    }

    /// Reports bytes acknowledged while one SFTP chunk is still being written.
    pub fn set_progress_callback(&mut self, callback: Option<ProgressCallback>) {
        self.progress = callback;
    }

    /// The flag of the next actions. Once it is set, a `Read` or a `Write`
    /// sends no further request, waits for the answers of those already sent
    /// and reports nothing: the chunk is neither done nor failed.
    pub fn set_stop_flag(&mut self, stop: Option<Arc<AtomicBool>>) {
        self.stop = stop;
    }

    /// The runtime the backend's work runs on.
    ///
    /// The caller serves the **server** on it — that is the only way the two
    /// ends of the stream can talk, and the server has to be running before
    /// the handshake.
    pub fn runtime(&self) -> &tokio::runtime::Runtime {
        &self.runtime
    }

    /// The runtime, **shared**.
    ///
    /// The handle a caller outside this crate needs when it has to drive the
    /// runtime itself: the client's reader and writer tasks live on it, so a
    /// read that is made on another runtime waits for a task that nobody is
    /// driving.
    pub fn shared_runtime(&self) -> Arc<tokio::runtime::Runtime> {
        Arc::clone(&self.runtime)
    }

    /// The settings the backend reads.
    pub fn settings(&self) -> &BackendSettings {
        &self.settings
    }

    /// Adds a channel: the handshake, and the client that answers on it.
    pub fn add_channel(&mut self, stream: S) -> Result<(), BackendError> {
        let (client, _version) = self
            .runtime
            .block_on(SftpClient::start(stream, self.client_config))?;
        self.clients.push(client);
        Ok(())
    }

    /// Tells the backend about a task the engine has been given.
    ///
    /// The engine's actions carry their paths as strings, and a remote name
    /// is bytes — so the bytes are handed over **here**, once, and the
    /// backend uses them for every request that carries the name.
    pub fn register(&mut self, task: TaskId, spec: TransferSpec) {
        self.tasks.insert(
            task.0,
            TaskState {
                spec,
                mode: WriteMode::Offset,
                handle: None,
                append_at: 0,
                written: false,
                keep: None,
                atomic_reported: false,
                keep_part: None,
                part_created: false,
                append_cut: None,
            },
        );
    }

    /// The log: the fallbacks and the refusals, in words.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// How the bytes of a task reach its destination.
    pub fn write_mode(&self, task: TaskId) -> Option<WriteMode> {
        self.tasks.get(&task.0).map(|state| state.mode)
    }

    /// How often the attributes were set on the server.
    pub fn setstat_calls(&self) -> usize {
        self.setstat_calls
    }

    /// The seam that flushes a file to the disk.
    pub fn set_flusher(&mut self, flusher: Arc<dyn Flusher>) {
        self.flusher = flusher;
    }

    /// The seam that renames a file.
    pub fn set_renamer(&mut self, renamer: Arc<dyn Renamer>) {
        self.renamer = renamer;
    }

    /// Marks the part file of a task as **wanted**.
    ///
    /// It is called when a replace failed: the part file holds the **new**
    /// bytes and the destination still holds the **old** ones, and the
    /// engine's cleanup would throw the new bytes away. The reason is
    /// recorded, because a part file that stays is a fact a person may want
    /// to know about.
    fn keep_part(&mut self, task: TaskId, path: &str) {
        if let Some(state) = self.tasks.get_mut(&task.0) {
            state.keep_part = Some(format!(
                "it holds the bytes that could not be put in place ({path})"
            ));
        }
    }

    /// Cancels the requests in flight on every channel of this backend.
    ///
    /// The same signal `SftpClient::cancel_pending` sends: it wakes requests
    /// even when both request deadlines are disabled, and is called when the
    /// Files pane or queue worker that owns this backend is closed.
    pub fn cancel_pending(&self) {
        for client in &self.clients {
            client.cancel_pending();
        }
    }

    /// A thread-safe handle that cancels this backend's in-flight requests.
    ///
    /// It clones the clients so the caller can keep the handle after the
    /// backend itself has moved to another thread.
    pub fn cancellation_handle(&self) -> Arc<dyn Fn() + Send + Sync> {
        let clients = self.clients.clone();
        Arc::new(move || {
            for client in &clients {
                client.cancel_pending();
            }
        })
    }

    /// The client of a channel — the last one when the channel is not there.
    ///
    /// It is **public** because the backend is this crate's SFTP layer: a
    /// caller that needs an operation the backend does not use — making a
    /// symbolic link, say — asks the client and not a second implementation
    /// of the protocol.
    pub fn client(&self, channel: usize) -> SftpClient<S> {
        let index = channel.min(self.clients.len().saturating_sub(1));
        self.clients[index].clone()
    }

    /// Writes a line into the log.
    fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// What a copy does with one entry of a directory.
    pub fn plan_directory(&mut self, dir: &RemotePath) -> Result<Vec<Planned>, BackendError> {
        let client = self.client(0);
        let follow = self.settings.follow_symlinks;
        let entries = self.runtime.block_on(client.listdir(dir))?;
        let mut planned = Vec::new();
        for entry in entries {
            let name = entry.name.clone();
            let path = join_remote(dir, name.as_bytes());
            let link = self.runtime.block_on(client.lstat(&path))?;
            let mode = link.permissions.unwrap_or(0);
            if mode & 0o170_000 == 0o120_000 {
                // A **symbolic link**. The target decides what it is: a link
                // to a file is followed, and a link to a **directory** is
                // skipped with a reason — it could loop — unless the person
                // asked for it to be followed.
                let target_is_dir = self.runtime.block_on(is_directory(&client, &path));
                if target_is_dir && !follow {
                    planned.push(Planned::Skipped {
                        name,
                        reason: "it is a symbolic link to a directory, and following it could \
                                 loop"
                            .to_string(),
                    });
                    continue;
                }
                if target_is_dir {
                    planned.push(Planned::Directory { name });
                } else {
                    planned.push(Planned::File {
                        name,
                        size: link.size.unwrap_or(0),
                    });
                }
                continue;
            }
            let is_dir = self.runtime.block_on(is_directory(&client, &path));
            if is_dir {
                planned.push(Planned::Directory { name });
            } else {
                planned.push(Planned::File {
                    name,
                    size: link.size.unwrap_or(0),
                });
            }
        }
        Ok(planned)
    }

    /// Walks a **tree** of the server and answers what it holds.
    ///
    /// The walk is the recursive copy's own half: every file of the tree is
    /// an **ordinary** task — its own chunks, its own verification, its own
    /// journal entry — so a folder is copied by the same code a single file
    /// is.
    ///
    /// * a name the **server** sent is checked to be **one safe component** — a name that is not one is refused with the reason and **the
    ///   rest of the folder is still walked**;
    /// * a link to a **file** is followed and a link to a **directory** is
    ///   skipped with a reason, unless `sftp.follow_symlinks` says otherwise;
    /// * and even then the walk has a **visited set** and a **depth bound**, so a link to an ancestor stops the walk with a reason instead
    ///   of visiting the same folder for ever.
    pub fn walk_tree(&mut self, root: &RemotePath) -> Result<Tree, BackendError> {
        crate::backend::walk_tree(
            self,
            root,
            self.settings.follow_symlinks,
            self.settings.max_depth,
        )
    }

    /// Runs a future to completion, turning a **panic** in it into an error.
    ///
    /// The task's state was taken out of the map for the call; a panic that
    /// unwound through here would drop it and the queue would believe the
    /// task never existed. The caller puts the state back whatever
    /// this returns.
    fn block_guarded<T>(
        &self,
        future: impl std::future::Future<Output = Result<T, SftpError>>,
    ) -> Result<T, SftpError> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.runtime.block_on(future)
        }))
        .unwrap_or_else(|_| {
            Err(SftpError::Io(std::io::Error::other(
                "an internal error stopped the transfer step",
            )))
        })
    }

    // -- the actions --------------------------------------------------------

    /// Reads a chunk of the source.
    fn read(
        &mut self,
        task: TaskId,
        chunk: u64,
        offset: u64,
        len: u64,
        channel: usize,
    ) -> Vec<Event> {
        let Some(state) = self.tasks.get(&task.0) else {
            return failed(
                task,
                Some(chunk),
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        match state.spec.direction {
            Direction::Upload => {
                let path = state.spec.local.clone();
                let wanted = usize::try_from(len).unwrap_or(0);
                match read_local(&path, offset, wanted) {
                    Ok(bytes) => {
                        self.held.insert((task.0, chunk), bytes);
                        vec![Event::ChunkRead { task, chunk }]
                    }
                    Err(error) => failed(
                        task,
                        Some(chunk),
                        TransferError::Permanent(format!("the file could not be read: {error}")),
                    ),
                }
            }
            Direction::Download => {
                let client = self.client(channel);
                let max_read = client.config().max_read_bytes.max(1);
                let pipeline_depth = client.config().pipeline_depth.max(1);
                let remote = state.spec.remote.clone();
                let stop = self.stop.clone();
                let Some(mut state) = self.tasks.remove(&task.0) else {
                    return failed(
                        task,
                        Some(chunk),
                        TransferError::Permanent("the task is not registered".to_string()),
                    );
                };
                let result = self.block_guarded(async {
                    if state.handle.is_none() {
                        let handle = client
                            .open(&remote, OpenFlags::new(OpenFlags::READ), &Attrs::empty())
                            .await?;
                        state.handle = Some(handle);
                    }
                    let handle = state.handle.clone().unwrap_or_default();
                    let options = ReadOptions {
                        max_read,
                        pipeline_depth,
                        stop: stop.as_deref(),
                    };
                    read_remote(&client, &handle, offset, len, options).await
                });
                self.tasks.insert(task.0, state);
                match result {
                    Ok(Some(bytes)) => {
                        self.held.insert((task.0, chunk), bytes);
                        vec![Event::ChunkRead { task, chunk }]
                    }
                    Ok(None) => Vec::new(),
                    Err(error) => failed(task, Some(chunk), map_error(&error, Side::Remote)),
                }
            }
        }
    }

    /// Measures the file the bytes go into — the **part file** of a resumed
    /// transfer.
    ///
    /// The answer is the file system's own, and it is what decides which of
    /// the journal's done chunks are really done: a part file that was
    /// deleted by hand, or that is shorter than the journal says, has not got
    /// those bytes, and the chunks have to be asked for again.
    ///
    /// A file that is **not there** measures **zero** — the bytes of a part
    /// file that was never created are zero bytes that are there.
    fn measure(&mut self, task: TaskId, path: String) -> Vec<Event> {
        let Some(state) = self.tasks.get(&task.0) else {
            return failed(
                task,
                None,
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        let direction = state.spec.direction;
        let size = match direction {
            Direction::Upload => {
                // The part file is on the **server**.
                let Ok(target) = remote_write_path(&state.spec, &path) else {
                    return failed(
                        task,
                        None,
                        TransferError::Permanent(
                            "the part file's path is not this task's".to_string(),
                        ),
                    );
                };
                let client = self.client(0);
                let result = self.runtime.block_on(async { client.stat(&target).await });
                result.ok().and_then(|attrs| attrs.size).unwrap_or(0)
            }
            Direction::Download => {
                // The part file is on **this machine**.
                let target = local_write_path(&state.spec, &path);
                fs::metadata(&target)
                    .map(|metadata| metadata.len())
                    .unwrap_or(0)
            }
        };
        vec![Event::Measured { task, size }]
    }

    /// Writes a chunk to the destination.
    fn write(&mut self, request: WriteRequest) -> Vec<Event> {
        let WriteRequest {
            task,
            chunk,
            offset,
            len,
            channel,
            path,
            resumed,
        } = request;
        let Some(state) = self.tasks.get(&task.0) else {
            return failed(
                task,
                Some(chunk),
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        let direction = state.spec.direction;
        let size = state.spec.size;
        let part_file = match direction {
            Direction::Upload => state.spec.remote_display != path,
            Direction::Download => state.spec.local_display != path,
        };
        let Some(bytes) = self.held.remove(&(task.0, chunk)) else {
            return failed(
                task,
                Some(chunk),
                TransferError::Permanent("the chunk was never read".to_string()),
            );
        };
        if stopped(self.stop.as_deref()) {
            return Vec::new();
        }
        let stop = self.stop.clone();
        let client = self.client(channel);
        let max_write = client.config().request_bytes;
        let progress = self.progress.as_ref().map(|callback| {
            let callback = Arc::clone(callback);
            Arc::new(move |written| callback(task, chunk, offset + written))
                as Arc<dyn Fn(u64) + Send + Sync>
        });
        let Some(mut state) = self.tasks.remove(&task.0) else {
            return failed(
                task,
                Some(chunk),
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        self.report_atomic(task, &state, part_file);
        // The path the bytes go to, on the server — it is what the free
        // space of the server's disk is asked about.
        let mut upload_target: Option<RemotePath> = None;
        let outcome = match direction {
            Direction::Upload => {
                let target = match remote_write_path(&state.spec, &path) {
                    Ok(target) => target,
                    Err(reason) => {
                        self.tasks.insert(task.0, state);
                        return failed(task, Some(chunk), TransferError::Permanent(reason));
                    }
                };
                upload_target = Some(target.clone());
                let first = !state.written;
                // The file is **truncated once**, before the first write, and
                // whatever offset that write is at: a part file an earlier
                // run left behind holds bytes that are not ours, and writing
                // the new bytes over them at a non-zero offset would leave a
                // mixture of the old and the new content.
                //
                // A **resumed** transfer is the one exception: the bytes that
                // are in the file are the chunks that were already
                // transferred, and they are wanted.
                let truncate = first && !resumed;
                self.block_guarded(async {
                    upload_write(
                        &client,
                        &mut state,
                        &target,
                        offset,
                        &bytes,
                        UploadWriteOptions {
                            max_write,
                            truncate,
                            progress: progress.as_deref(),
                            stop: stop.as_deref(),
                        },
                    )
                    .await
                })
            }
            Direction::Download => {
                let target = local_write_path(&state.spec, &path);
                let first = !state.written;
                let truncate = first && !resumed;
                match write_local(&target, offset, &bytes, truncate) {
                    Ok(()) => Ok(UploadOutcome::Written),
                    Err(error) => Err(SftpError::Io(error)),
                }
            }
        };
        if matches!(outcome, Ok(UploadOutcome::Stopped)) {
            // The bytes that landed stay where they are: the chunk is not
            // done, and it is written again from its start.
            state.written = true;
            self.tasks.insert(task.0, state);
            return Vec::new();
        }
        let switched = matches!(outcome, Ok(UploadOutcome::SwitchedToAppend));
        let result = match outcome {
            Ok(_) => {
                state.written = true;
                let complete = offset + len >= state.spec.size;
                if complete {
                    // The attributes are kept on the file the bytes are in:
                    // the part file, or the destination itself when there is
                    // no part file.
                    let target = match direction {
                        Direction::Upload => remote_write_path(&state.spec, &path)
                            .ok()
                            .map(WriteTarget::Remote),
                        Direction::Download => {
                            Some(WriteTarget::Local(local_write_path(&state.spec, &path)))
                        }
                    };
                    if let Some(target) = target {
                        self.keep_attributes(&state, target);
                    }
                }
                Ok(())
            }
            Err(error) => Err(error),
        };
        self.tasks.insert(task.0, state);
        match result {
            Ok(()) => {
                if switched {
                    self.note(
                        "the server refused an offset write: the file is written as an append \
                         stream",
                    );
                }
                vec![Event::ChunkWritten { task, chunk }]
            }
            Err(error) => {
                // The error came from **this machine's** file system, or
                // from the server: only the side says what the error means.
                let mapped = match direction {
                    Direction::Upload => {
                        let owed = size.saturating_sub(offset);
                        self.refused_upload(&client, upload_target.as_ref(), owed, &error)
                    }
                    Direction::Download => match &error {
                        SftpError::Io(io) => {
                            let mapped = local_io_error(io);
                            if matches!(mapped, TransferError::NoSpace { .. }) {
                                // The operating system's own sentence is
                                // kept: it names the disk and the reason.
                                self.note(format!("the disk is full: {io}"));
                            }
                            mapped
                        }
                        other => map_error(other, Side::Local),
                    },
                };
                failed(task, Some(chunk), mapped)
            }
        }
    }

    /// The error of a refused upload, with the server asked what is left on
    /// its disk.
    ///
    /// SFTP v3 has **no** code for "out of space" (the status codes stop at
    /// "failure"), and OpenSSH's server answers a refused write with the
    /// word *"Failure"* and nothing else — the sentence that names the
    /// reason is not there. The server can still be **asked**: the
    /// `statvfs@openssh.com` extension says how much room is left on the
    /// file system the destination is on. A file system with less room than
    /// the bytes the transfer still owes is the reason the write was
    /// refused, and the person is told that instead of reading a refusal
    /// that names nothing.
    fn refused_upload(
        &mut self,
        client: &SftpClient<S>,
        target: Option<&RemotePath>,
        owed: u64,
        error: &SftpError,
    ) -> TransferError {
        if is_no_space(error) {
            return TransferError::NoSpace { side: Side::Remote };
        }
        if !is_bare_refusal(error) {
            // Anything else keeps its old meaning: a dropped link (`Closed`,
            // `Io`) is transient and is retried, a named refusal is not.
            return map_error(error, Side::Remote);
        }
        let Some(free) = target.and_then(|path| self.free_space(client, path)) else {
            // The server does not say how much room it has: the refusal is
            // reported as it came.
            return TransferError::Permanent(error.to_string());
        };
        if free >= owed {
            // There **is** room: the disk is not the reason.
            return TransferError::Permanent(error.to_string());
        }
        self.note(format!(
            "the server's disk has {free} bytes free and the transfer still owes {owed} bytes"
        ));
        TransferError::NoSpace { side: Side::Remote }
    }

    /// How much room is left on the server's disk, as the server says.
    ///
    /// The question is asked about the **directory** the file is written
    /// into: the extension answers about a file system, and the file itself
    /// is not there yet.
    fn free_space(&self, client: &SftpClient<S>, path: &RemotePath) -> Option<u64> {
        let directory = RemotePath::new(parent_of(path.as_bytes()));
        let stats = self.runtime.block_on(client.statvfs(&directory)).ok()?;
        Some(stats.blocks_available.saturating_mul(stats.block_size))
    }

    /// Reports the **atomic replace** the engine chose, once per task.
    ///
    /// The engine decides whether the bytes go to a part file (the engine's
    /// `transfer.atomic_replace` and
    /// `transfer.atomic_replace_space_threshold_mb`), and the backend reads
    /// the same two keys to be able to say **why** a transfer wrote over the
    /// destination instead of beside it. A person who wants to know why the
    /// disk was filled twice over gets the answer in the log.
    fn report_atomic(&mut self, task: TaskId, state: &TaskState, part_file: bool) {
        if state.atomic_reported || part_file {
            return;
        }
        let note = if !self.settings.atomic_replace {
            "the atomic replace is off: the file is written over the destination".to_string()
        } else if state.spec.size > self.settings.atomic_replace_space_threshold_bytes {
            "the atomic replace was skipped: the file is bigger than \
             transfer.atomic_replace_space_threshold_mb"
                .to_string()
        } else {
            return;
        };
        if let Some(state) = self.tasks.get_mut(&task.0) {
            state.atomic_reported = true;
        }
        self.note(note);
    }

    /// Asks the source for its size and its modification time.
    fn stat(&mut self, task: TaskId) -> Vec<Event> {
        let Some(state) = self.tasks.get(&task.0) else {
            return failed(
                task,
                None,
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        match state.spec.direction {
            Direction::Upload => {
                let path = state.spec.local.clone();
                let keep = self.settings.preserve_attributes;
                match fs::metadata(&path) {
                    Ok(meta) => {
                        let size = meta.len();
                        let mtime = mtime_of(&meta);
                        if keep {
                            if let Some(state) = self.tasks.get_mut(&task.0) {
                                state.keep = Some(local_attrs(&meta));
                            }
                        }
                        vec![Event::Stat { task, size, mtime }]
                    }
                    Err(error) => failed(
                        task,
                        None,
                        TransferError::Permanent(format!("the file could not be read: {error}")),
                    ),
                }
            }
            Direction::Download => {
                // The name of the file has to be a name **here** — and if it
                // is not, the file is refused with the reason.
                let name = last_component(state.spec.remote.as_bytes());
                if let Some(reason) = local_name_problem(&name, NameTarget::ThisMachine) {
                    return failed(
                        task,
                        None,
                        TransferError::Permanent(format!("the file was not downloaded: {reason}")),
                    );
                }
                let parent = state.spec.local.parent().unwrap_or_else(|| Path::new(""));
                if let Err(error) = emuterra_fsutil::check_no_link_below(parent, &state.spec.local)
                {
                    return failed(
                        task,
                        None,
                        TransferError::Permanent(format!("the file was not downloaded: {error}")),
                    );
                }
                let client = self.client(0);
                let remote = state.spec.remote.clone();
                let keep = self.settings.preserve_attributes;
                let result = self.runtime.block_on(client.stat(&remote));
                match result {
                    Ok(attrs) => {
                        let size = attrs.size.unwrap_or(0);
                        let mtime = u64::from(attrs.mtime.unwrap_or(0));
                        if keep {
                            if let Some(state) = self.tasks.get_mut(&task.0) {
                                state.keep = Some(attrs.clone());
                            }
                        }
                        vec![Event::Stat { task, size, mtime }]
                    }
                    Err(error) => failed(task, None, map_error(&error, Side::Remote)),
                }
            }
        }
    }

    /// Renames the part file over the destination.
    fn replace(&mut self, task: TaskId, temp: String, destination: String) -> Vec<Event> {
        let Some(spec) = self.tasks.get(&task.0).map(|state| state.spec.clone()) else {
            return failed(
                task,
                None,
                TransferError::Permanent("the task is not registered".to_string()),
            );
        };
        let direction = spec.direction;
        let client = self.client(0);
        let handle = self
            .tasks
            .get(&task.0)
            .and_then(|state| state.handle.clone());
        if let Some(handle) = handle {
            if let Err(error) = self.runtime.block_on(client.close(&handle)) {
                return failed(task, None, map_error(&error, side_of(direction)));
            }
            if let Some(state) = self.tasks.get_mut(&task.0) {
                state.handle = None;
            }
        }
        match direction {
            Direction::Upload => {
                let Ok(temp_path) = remote_write_path(&spec, &temp) else {
                    return failed(
                        task,
                        None,
                        TransferError::Permanent(
                            "the part file's path is not this task's".to_string(),
                        ),
                    );
                };
                let Ok(dest_path) = remote_write_path(&spec, &destination) else {
                    return failed(
                        task,
                        None,
                        TransferError::Permanent(
                            "the destination's path is not this task's".to_string(),
                        ),
                    );
                };
                let outcome = self
                    .runtime
                    .block_on(async { replace_remote(&client, &temp_path, &dest_path).await });
                match outcome {
                    Ok(replace) => {
                        self.note(replace.note());
                        vec![Event::Replaced { task }]
                    }
                    Err(error) => {
                        // The part file holds the **new bytes** and the
                        // destination still holds the old ones: the part
                        // file is kept.
                        self.keep_part(task, &temp_path.to_string());
                        failed(task, None, map_error(&error, Side::Remote))
                    }
                }
            }
            Direction::Download => {
                let temp_path = local_write_path(&spec, &temp);
                let dest_path = local_write_path(&spec, &destination);
                let flusher = Arc::clone(&self.flusher);
                let renamer = Arc::clone(&self.renamer);
                match replace_local(flusher.as_ref(), renamer.as_ref(), &temp_path, &dest_path) {
                    Ok(aside) => {
                        if aside {
                            self.note(
                                "the destination was moved aside while the new file was put in \
                                 place: there was a moment when the file was not there",
                            );
                        }
                        vec![Event::Replaced { task }]
                    }
                    Err(error) => {
                        // The part file holds the **new bytes** and the
                        // destination still holds the old ones: the part
                        // file is kept.
                        self.keep_part(task, &temp_path.to_string_lossy());
                        failed(
                            task,
                            None,
                            TransferError::Permanent(format!(
                                "the file could not be put in place: {error}"
                            )),
                        )
                    }
                }
            }
        }
    }

    /// Throws the part file away.
    fn cleanup(&mut self, task: TaskId, temp: String) -> Vec<Event> {
        let Some((keep_part, direction, spec, part_created, handle)) =
            self.tasks.get(&task.0).map(|state| {
                (
                    state.keep_part.clone(),
                    state.spec.direction,
                    state.spec.clone(),
                    state.part_created,
                    state.handle.clone(),
                )
            })
        else {
            return Vec::new();
        };
        // The part file is **wanted** when the replace failed: it holds the
        // new bytes, and the destination still holds the old ones. Throwing
        // it away would leave nothing at all.
        if let Some(reason) = keep_part {
            self.note(format!("the part file was kept: {reason}"));
            return Vec::new();
        }
        if let Some(handle) = handle {
            let client = self.client(0);
            if let Err(error) = self.runtime.block_on(client.close(&handle)) {
                self.note(format!("the transfer handle could not be closed: {error}"));
            }
            if let Some(state) = self.tasks.get_mut(&task.0) {
                state.handle = None;
            }
        }
        match direction {
            Direction::Upload => {
                let Ok(temp_path) = remote_write_path(&spec, &temp) else {
                    return Vec::new();
                };
                if !part_created {
                    // The open of the part file never succeeded: nothing to remove.
                    return Vec::new();
                }
                let client = self.client(0);
                let result = self.runtime.block_on(client.remove(&temp_path));
                // A part file that was never created (the open was refused: a
                // folder, a read-only directory) is not there to remove —
                // that is not a fact worth a note.
                // Some servers answer SSH_FX_FAILURE with the OS's own sentence
                // instead of SSH_FX_NO_SUCH_FILE, so the sentence counts too.
                let never_created = matches!(
                    &result,
                    Err(SftpError::Status { code, message })
                        if *code == StatusCode::NoSuchFile
                            || message.to_ascii_lowercase().contains("no such file")
                );
                if let (Err(error), false) = (result, never_created) {
                    // The stream may be gone — and then the part file stays.
                    // It is **recorded**, because a part file that stays is a
                    // fact a person may want to know about.
                    self.note(format!("the part file could not be removed: {error}"));
                }
            }
            Direction::Download => {
                let temp_path = local_write_path(&spec, &temp);
                if let Err(error) = fs::remove_file(&temp_path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        self.note(format!("the part file could not be removed: {error}"));
                    }
                }
            }
        }
        Vec::new()
    }

    /// Keeps the attributes of the source on the destination.
    ///
    /// The attributes are set when the **last** chunk is written, because
    /// that is the moment the file is whole — and because the engine's
    /// `AtomicReplace` action only comes when there is a part file to
    /// rename, while a transfer without one has to keep the attributes on
    /// the destination itself.
    ///
    /// The **ownership never fails the transfer**: a server that refuses the
    /// owner is asked again without it, and a server that refuses that too is
    /// recorded and the transfer carries on.
    fn keep_attributes(&mut self, state: &TaskState, target: WriteTarget) {
        let Some(attrs) = state.keep.clone() else {
            return;
        };
        match (state.spec.direction, target) {
            (Direction::Upload, WriteTarget::Remote(path)) => {
                let client = self.client(0);
                self.setstat_calls += 1;
                let result = self
                    .runtime
                    .block_on(set_remote_attrs(&client, &path, &attrs));
                if let Err(error) = result {
                    self.note(format!("the attributes of the file were not kept: {error}"));
                }
            }
            (Direction::Download, WriteTarget::Local(path)) => {
                if let Err(error) = apply_local_attrs(&path, &attrs) {
                    self.note(format!("the attributes of the file were not kept: {error}"));
                }
            }
            _ => {}
        }
    }
}

/// Where the bytes of a task are.
enum WriteTarget {
    /// On the server.
    Remote(RemotePath),
    /// On this machine.
    Local(PathBuf),
}

impl<S> Backend for SftpBackend<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn perform(&mut self, action: Action, _now: Instant) -> Vec<Event> {
        match action {
            Action::Read {
                task,
                chunk,
                offset,
                len,
                channel,
                ..
            } => self.read(task, chunk, offset, len, channel),
            Action::Write {
                task,
                chunk,
                offset,
                len,
                channel,
                path,
                resumed,
            } => self.write(WriteRequest {
                task,
                chunk,
                offset,
                len,
                channel,
                path,
                resumed,
            }),
            Action::Stat { task, .. } => self.stat(task),
            Action::Measure { task, path } => self.measure(task, path),
            Action::AtomicReplace {
                task,
                temp,
                destination,
            } => self.replace(task, temp, destination),
            Action::Cleanup { task, temp } => self.cleanup(task, temp),
        }
    }
}

// ---------------------------------------------------------------------------
// The walk of a tree
// ---------------------------------------------------------------------------

/// The reason a name the **server** sent cannot be one component of a path.
///
/// A name is **bytes** and it comes from the other end. The relative path of a
/// tree is joined under the folder the person named, so a name that is not one
/// component — `../escape`, a name with a separator, a name of `.` or `..` —
/// would take the copy **out** of that folder.
///
/// The rule is a **pure function**, so it is checked on every platform, and it
/// is the same rule the sync module applies to the names of the other side
/// (`emuterra_core::sync`): a name that is not a name is **refused with the
/// reason**, and the rest of the folder is still walked.
pub fn remote_name_problem(name: &[u8]) -> Option<String> {
    if name.is_empty() {
        return Some("the name is empty".to_string());
    }
    if name == b"." || name == b".." {
        return Some("the name is a directory's own name".to_string());
    }
    if name.contains(&0) {
        return Some("the name holds a zero byte".to_string());
    }
    if name.contains(&b'/') {
        return Some("the name holds a slash, so it is not one name".to_string());
    }
    None
}

/// The canonical form of a path — `.` and `..` resolved **textually**.
///
/// The canonical path is the **identity** of a directory for the walk's
/// visited set: two names of one folder are one folder, and a link to an
/// ancestor has to be recognised as one. The server is asked to resolve it
/// with `realpath` only in the servers that offer the extension, and the
/// extension is not one every server has — so the rule is ours and it is
/// textual: it resolves the names the walk itself built, which are single
/// components by the rule above.
pub fn canonical_path(path: &[u8]) -> Vec<u8> {
    let absolute = path.first() == Some(&b'/');
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in path.split(|byte| *byte == b'/') {
        match part {
            b"" | b"." => {}
            b".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut out: Vec<u8> = Vec::new();
    if absolute {
        out.push(b'/');
    }
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(part);
    }
    out
}

/// The canonical path a **link** points at.
///
/// A link's target may be absolute (`/srv`) or relative to the folder the
/// link is in (`../other`), and both are resolved **textually** against the
/// link's own directory.
pub fn canonical_link_target(parent: &RemotePath, target: &RemotePath) -> Vec<u8> {
    let bytes = target.as_bytes();
    if bytes.starts_with(b"/") {
        return canonical_path(bytes);
    }
    let mut joined = parent.as_bytes().to_vec();
    if !joined.ends_with(b"/") {
        joined.push(b'/');
    }
    joined.extend_from_slice(bytes);
    canonical_path(&joined)
}

/// What the walk knows about one entry of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryFacts {
    /// What the entry is.
    pub kind: EntryKind,
    /// The size of the file, in bytes.
    pub size: u64,
    /// The modification time, in seconds since the epoch.
    pub mtime: u64,
    /// For a **link**: the canonical path its target names.
    ///
    /// It is the link's **identity** for the visited set: a link to an
    /// ancestor names a folder the walk has already been in.
    pub link_target: Option<Vec<u8>>,
}

/// What an entry of a listing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A file.
    File,
    /// A directory.
    Directory,
    /// A symbolic link to a **file** — it is followed.
    SymlinkToFile,
    /// A symbolic link to a **directory** — it could loop.
    SymlinkToDirectory,
}

/// What the walk does with one entry of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryPlan {
    /// A file to copy.
    File {
        /// The size of the file.
        size: u64,
        /// The modification time.
        mtime: u64,
    },
    /// A directory to walk into.
    Directory,
    /// An entry that is **not** copied, and why.
    Skipped {
        /// The reason, in words.
        reason: String,
    },
}

/// The decision about one entry of a listing — **pure**.
///
/// * a name that is not one component is **refused** — the copy must
///   not leave the folder it was asked about;
/// * a link to a **directory** is skipped with a reason unless the person
///   asked for it to be followed;
/// * a link to a directory that was **already walked** is skipped with a
///   reason even then — that is the link to an ancestor, and following
///   it would visit the same folder for ever;
/// * and a **real** folder that was already walked is skipped with a reason
///   too — the folder a link points at is walked under the link's name and
///   then again under its own, and the same file would be copied twice, under
///   two names, and the journal would hold two tasks for it.
///
/// The **canonical path** of the entry is an argument and not something the
/// function works out: it is the identity of a folder for the visited set,
/// and the caller is the one that knows the path the entry was found at.
pub fn plan_entry(
    name: &[u8],
    facts: &EntryFacts,
    follow: bool,
    visited: &std::collections::HashSet<Vec<u8>>,
    canonical: &[u8],
) -> EntryPlan {
    if let Some(reason) = remote_name_problem(name) {
        return EntryPlan::Skipped {
            reason: format!("the server sent a name that is not a name of a file: {reason}"),
        };
    }
    match facts.kind {
        EntryKind::SymlinkToDirectory => {
            if !follow {
                return EntryPlan::Skipped {
                    reason: "it is a symbolic link to a directory, and following it could loop"
                        .to_string(),
                };
            }
            if visited.contains(canonical) {
                return EntryPlan::Skipped {
                    reason: "it is a symbolic link to a directory that was already walked, and \
                             following it would loop"
                        .to_string(),
                };
            }
            EntryPlan::Directory
        }
        EntryKind::Directory => {
            if visited.contains(canonical) {
                return EntryPlan::Skipped {
                    reason: "it is a folder that was already walked, and copying it twice \
                             would copy the same files under two names"
                        .to_string(),
                };
            }
            EntryPlan::Directory
        }
        EntryKind::File | EntryKind::SymlinkToFile => EntryPlan::File {
            size: facts.size,
            mtime: facts.mtime,
        },
    }
}

/// One **file** of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    /// The path on the server, as bytes.
    pub remote: RemotePath,
    /// The path **below** the tree's root, as bytes.
    pub relative: Vec<u8>,
    /// The size of the file.
    pub size: u64,
    /// The modification time, in seconds since the epoch.
    pub mtime: u64,
}

/// One **directory** of a tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDirectory {
    /// The path on the server, as bytes.
    pub remote: RemotePath,
    /// The path **below** the tree's root, as bytes.
    pub relative: Vec<u8>,
}

/// An entry of the tree that was **not** copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeSkipped {
    /// The path **below** the tree's root, as bytes.
    pub relative: Vec<u8>,
    /// The reason, in words.
    pub reason: String,
}

/// What a walk found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tree {
    /// The files, in the order the walk found them.
    pub files: Vec<TreeFile>,
    /// The directories, in the order the walk found them.
    pub directories: Vec<TreeDirectory>,
    /// The entries that were not copied, and why.
    pub skipped: Vec<TreeSkipped>,
}

/// Where the walk reads its listings.
///
/// The seam is what makes the walk's rules testable **without** a server: a
/// test answers with a listing no honest server would send — a name that is
/// not a name — and the walk's own rule is asked about it.
pub trait TreeLister {
    /// The entries of one directory, with the facts the walk needs.
    fn entries(&mut self, dir: &RemotePath) -> Result<Vec<(Vec<u8>, EntryFacts)>, BackendError>;
}

/// Walks a **tree** and answers what it holds.
///
/// The walk is a **stack**, not a recursion: a tree of a hundred levels deep
/// does not put a hundred frames on the stack, and the depth is bounded
/// anyway.
pub fn walk_tree(
    source: &mut impl TreeLister,
    root: &RemotePath,
    follow: bool,
    max_depth: usize,
) -> Result<Tree, BackendError> {
    walk_tree_budgeted(source, root, follow, max_depth, TreeBudget::default())
}

/// The **total** bound of one tree walk: the depth bound alone leaves
/// `entries-per-folder ^ depth` in theory, and a server can fabricate
/// folders on demand.
#[derive(Debug, Clone, Copy)]
pub struct TreeBudget {
    /// Most entries (files, folders, skipped) one walk may visit.
    pub max_entries: usize,
    /// Most wall-clock time one walk may take.
    pub max_time: std::time::Duration,
}

impl Default for TreeBudget {
    fn default() -> Self {
        TreeBudget {
            max_entries: 1_000_000,
            max_time: std::time::Duration::from_secs(15 * 60),
        }
    }
}

/// [`walk_tree`] with an explicit [`TreeBudget`]. When the budget is spent the
/// walk **stops**, keeps what it has, and says so in `skipped`.
pub fn walk_tree_budgeted(
    source: &mut impl TreeLister,
    root: &RemotePath,
    follow: bool,
    max_depth: usize,
    budget: TreeBudget,
) -> Result<Tree, BackendError> {
    let started = std::time::Instant::now();
    let mut seen_entries = 0usize;
    let mut tree = Tree::default();
    // The **visited set**: the canonical path of every folder the walk has
    // been in. It is what stops a link to an ancestor.
    let mut visited: std::collections::HashSet<Vec<u8>> =
        std::iter::once(canonical_path(root.as_bytes())).collect();
    // The folders to walk: the path, the path below the root, and the depth.
    let mut stack: Vec<(RemotePath, Vec<u8>, usize)> = vec![(root.clone(), Vec::new(), 0)];
    while let Some((dir, prefix, depth)) = stack.pop() {
        if seen_entries >= budget.max_entries || started.elapsed() >= budget.max_time {
            tree.skipped.push(TreeSkipped {
                relative: prefix,
                reason: format!(
                    "the walk stopped: more than {} entries or {} seconds",
                    budget.max_entries,
                    budget.max_time.as_secs()
                ),
            });
            break;
        }
        let mut entries = source.entries(&dir)?;
        seen_entries = seen_entries.saturating_add(entries.len());
        // The order is the **server's** order made deterministic: a listing
        // that comes out in another order is another walk.
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        for (name, facts) in entries {
            let relative = join_relative(&prefix, &name);
            // The **canonical path** of the entry: the identity of a folder
            // for the visited set. A link names its **target**, and a real
            // folder names itself.
            let path = join_remote(&dir, &name);
            let canonical = match &facts.link_target {
                Some(target) => target.clone(),
                None => canonical_path(path.as_bytes()),
            };
            match plan_entry(&name, &facts, follow, &visited, &canonical) {
                EntryPlan::Skipped { reason } => {
                    tree.skipped.push(TreeSkipped { relative, reason });
                }
                EntryPlan::File { size, mtime } => {
                    tree.files.push(TreeFile {
                        remote: join_remote(&dir, &name),
                        relative,
                        size,
                        mtime,
                    });
                }
                EntryPlan::Directory => {
                    // The **depth bound**: a tree that is deeper than the
                    // person allowed is refused with a reason, and the rest of
                    // the tree is still walked.
                    if depth + 1 > max_depth {
                        tree.skipped.push(TreeSkipped {
                            relative,
                            reason: format!("the tree is deeper than {max_depth} levels"),
                        });
                        continue;
                    }
                    visited.insert(canonical);
                    tree.directories.push(TreeDirectory {
                        remote: path.clone(),
                        relative: relative.clone(),
                    });
                    stack.push((path, relative, depth + 1));
                }
            }
        }
    }
    Ok(tree)
}

/// Joins a name onto a path **below** the tree's root.
fn join_relative(prefix: &[u8], name: &[u8]) -> Vec<u8> {
    if prefix.is_empty() {
        return name.to_vec();
    }
    let mut out = prefix.to_vec();
    out.push(b'/');
    out.extend_from_slice(name);
    out
}

impl<S> TreeLister for SftpBackend<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn entries(&mut self, dir: &RemotePath) -> Result<Vec<(Vec<u8>, EntryFacts)>, BackendError> {
        let client = self.client(0);
        let listed = self.runtime.block_on(client.listdir(dir))?;
        let mut entries = Vec::with_capacity(listed.len());
        for entry in listed {
            let name = entry.name.as_bytes().to_vec();
            let path = join_remote(dir, &name);
            // The **link's own** facts: `lstat` does not follow the link.
            let link = self.runtime.block_on(client.lstat(&path))?;
            let mode = link.permissions.unwrap_or(0);
            let facts = if mode & 0o170_000 == 0o120_000 {
                // A **symbolic link**: the target decides what it is, and the
                // target is read so that the walk knows **where** it points.
                let target_is_dir = self.runtime.block_on(is_directory(&client, &path));
                let target = self
                    .runtime
                    .block_on(client.readlink(&path))
                    .unwrap_or_else(|_| RemotePath::new(Vec::new()));
                let canonical = canonical_link_target(dir, &target);
                if target_is_dir {
                    EntryFacts {
                        kind: EntryKind::SymlinkToDirectory,
                        size: 0,
                        mtime: 0,
                        link_target: Some(canonical),
                    }
                } else {
                    // A link to a **file** is followed: the file's own size,
                    // not the length of the link's target.
                    let followed = self.runtime.block_on(client.stat(&path)).ok();
                    EntryFacts {
                        kind: EntryKind::SymlinkToFile,
                        size: followed.as_ref().and_then(|attrs| attrs.size).unwrap_or(0),
                        mtime: followed
                            .as_ref()
                            .and_then(|attrs| attrs.mtime)
                            .map(u64::from)
                            .unwrap_or(0),
                        link_target: Some(canonical),
                    }
                }
            } else if self.runtime.block_on(is_directory(&client, &path)) {
                EntryFacts {
                    kind: EntryKind::Directory,
                    size: 0,
                    mtime: u64::from(link.mtime.unwrap_or(0)),
                    link_target: None,
                }
            } else {
                EntryFacts {
                    kind: EntryKind::File,
                    size: link.size.unwrap_or(0),
                    mtime: u64::from(link.mtime.unwrap_or(0)),
                    link_target: None,
                }
            };
            entries.push((name, facts));
        }
        Ok(entries)
    }
}

/// What an upload's write did.
enum UploadOutcome {
    /// The bytes are where they belong.
    Written,
    /// The server refused an offset write and the file is an append stream
    /// now.
    SwitchedToAppend,
    /// The person stopped the chunk before every byte of it was sent.
    Stopped,
}

/// How a rename over the destination went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReplaceOutcome {
    /// `posix-rename@openssh.com` did it.
    Posix,
    /// The v3 `RENAME` did it.
    Plain,
    /// The destination was **moved aside** while the new file was put in
    /// place, because the v3 `RENAME` refuses an existing target.
    MovedAside,
    /// The server has no usable rename and the bytes were copied over.
    DirectWrite,
}

impl ReplaceOutcome {
    /// The line the log gets.
    fn note(self) -> String {
        match self {
            Self::Posix => "the file was put in place with posix-rename".to_string(),
            Self::Plain => "the file was put in place with the rename".to_string(),
            Self::MovedAside => {
                "the destination was moved aside while the new file was put in place: there was a \
                 moment when the file was not there"
                    .to_string()
            }
            Self::DirectWrite => {
                "the server has no usable rename: the bytes were copied over the destination \
                 instead"
                    .to_string()
            }
        }
    }
}

/// Whether a path is a directory.
///
/// The **mode's type bits** are the fast way: the protocol carries the whole
/// `st_mode`, and a directory is `0o040000`. A server that does not send the
/// type bits is **asked** — an `opendir` on a file is refused — because a
/// client that cannot tell a directory from a file cannot copy a tree.
async fn is_directory<S>(client: &SftpClient<S>, path: &RemotePath) -> bool
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    match client.stat(path).await {
        Ok(attrs) => {
            let mode = attrs.permissions.unwrap_or(0);
            if mode & 0o170_000 != 0 {
                return mode & 0o170_000 == 0o040_000;
            }
        }
        Err(_) => return false,
    }
    match client.opendir(path).await {
        Ok(handle) => {
            let _ = client.close(&handle).await;
            true
        }
        Err(_) => false,
    }
}

/// Writes the bytes of a chunk to the server.
///
/// The three steps are: the handle (opened once, with `TRUNC` when the
/// transfer starts at the beginning), the write itself (split into the
/// pieces the server's own limit allows), and the **append switch**: a
/// refused offset write is answered with an append stream.
///
/// The `truncate` flag is the caller's answer to "is what is in the file
/// ours?" — a transfer that starts from the beginning says yes (the file is
/// truncated, whatever offset the first write is at), and a **resumed**
/// transfer says no (the bytes that are in the file are the chunks that were
/// already transferred).
async fn upload_write<S>(
    client: &SftpClient<S>,
    state: &mut TaskState,
    target: &RemotePath,
    offset: u64,
    bytes: &[u8],
    options: UploadWriteOptions<'_>,
) -> Result<UploadOutcome, SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let UploadWriteOptions {
        max_write,
        truncate,
        progress,
        stop,
    } = options;
    if stopped(stop) {
        return Ok(UploadOutcome::Stopped);
    }
    if let Some(at) = state.append_cut {
        // An append handle may not be shortened, so the cut is made on a
        // plain one before the stream is opened again.
        if let Some(handle) = state.handle.take() {
            let _ = client.close(&handle).await;
        }
        let handle = client
            .open(target, OpenFlags::new(OpenFlags::WRITE), &Attrs::empty())
            .await?;
        let mut cut = Attrs::empty();
        cut.size = Some(at);
        client.fsetstat(&handle, &cut).await?;
        client.close(&handle).await?;
        state.append_cut = None;
    }
    if state.handle.is_none() {
        let mut flags = OpenFlags::WRITE | OpenFlags::CREAT;
        if truncate {
            // Whatever is in the file is not ours and must not end up in the
            // destination.
            flags |= OpenFlags::TRUNC;
        }
        if state.mode == WriteMode::Append {
            flags |= OpenFlags::APPEND;
        }
        let handle = client
            .open(target, OpenFlags::new(flags), &Attrs::empty())
            .await?;
        state.handle = Some(handle);
        state.part_created = true;
        if state.mode == WriteMode::Append {
            let attrs = client
                .fstat(state.handle.as_ref().unwrap_or(&crate::Handle::default()))
                .await?;
            state.append_at = attrs.size.unwrap_or(0);
        }
    }
    let handle = state.handle.clone().unwrap_or_default();
    let at = match state.mode {
        WriteMode::Offset => offset,
        WriteMode::Append => state.append_at,
    };
    let depth = if state.mode == WriteMode::Offset {
        client.config().pipeline_depth.max(1)
    } else {
        1
    };
    match write_remote_with_progress(
        client,
        &handle,
        at,
        bytes,
        RemoteWriteOptions {
            max_write,
            pipeline_depth: depth,
            progress,
            progress_base: 0,
            stop,
        },
    )
    .await
    {
        Ok(false) => {
            if state.mode == WriteMode::Append {
                state.append_cut = Some(at);
            }
            Ok(UploadOutcome::Stopped)
        }
        Ok(true) => {
            if state.mode == WriteMode::Append {
                state.append_at += bytes.len() as u64;
            }
            Ok(UploadOutcome::Written)
        }
        Err(error) => {
            // A **refused offset write** is answered with an append stream.
            // A full disk and a dead stream are not: they would fail the
            // same way a second time.
            if at == 0 || is_no_space(&error) || is_closed(&error) {
                return Err(error);
            }
            // Nothing is inferred from the file's size: with a pipelined
            // offset write a **later** chunk may have landed while an
            // earlier one was refused, so a size past `offset` is not a
            // contiguous prefix of this chunk. The file is cut back to
            // `offset` (on the offset handle, which may truncate) and the
            // whole chunk is sent again, appended. A file shorter than
            // `offset` has a hole before this chunk that no append can
            // fill: the task fails.
            let attrs = client.fstat(&handle).await?;
            let size = attrs.size.unwrap_or(0);
            if size < offset {
                return Err(SftpError::Unexpected(format!(
                    "the file on the server is {size} bytes, shorter than the {offset} bytes that were already sent"
                )));
            }
            if size > offset {
                let mut cut = Attrs::empty();
                cut.size = Some(offset);
                client.fsetstat(&handle, &cut).await?;
            }
            let _ = client.close(&handle).await;
            state.mode = WriteMode::Append;
            state.handle = None;
            let flags = OpenFlags::WRITE | OpenFlags::APPEND | OpenFlags::CREAT;
            let handle = client
                .open(target, OpenFlags::new(flags), &Attrs::empty())
                .await?;
            state.handle = Some(handle.clone());
            state.append_at = offset;
            let whole = write_remote_with_progress(
                client,
                &handle,
                offset,
                bytes,
                RemoteWriteOptions {
                    max_write,
                    pipeline_depth: 1,
                    progress,
                    progress_base: 0,
                    stop,
                },
            )
            .await?;
            if !whole {
                state.append_cut = Some(offset);
                return Ok(UploadOutcome::Stopped);
            }
            state.append_at += bytes.len() as u64;
            Ok(UploadOutcome::SwitchedToAppend)
        }
    }
}

/// Writes the bytes to an open handle in bounded batches and reports each
/// acknowledged prefix when asked. `false` when it was stopped before every
/// byte was sent.
async fn write_remote_with_progress<S>(
    client: &SftpClient<S>,
    handle: &crate::Handle,
    offset: u64,
    bytes: &[u8],
    options: RemoteWriteOptions<'_>,
) -> Result<bool, SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let RemoteWriteOptions {
        max_write,
        pipeline_depth,
        progress,
        progress_base,
        stop,
    } = options;
    let request_bytes = max_write.max(1);
    let depth = pipeline_depth.max(1);
    let shared: std::sync::Arc<[u8]> = std::sync::Arc::from(bytes);
    let mut sent = 0usize;
    while sent < shared.len() {
        if stopped(stop) {
            return Ok(false);
        }
        let requests = (shared.len() - sent).div_ceil(request_bytes).min(depth);
        let batch_end = (sent + requests * request_bytes).min(shared.len());
        let mut writes = tokio::task::JoinSet::new();
        for index in 0..requests {
            let start = sent + index * request_bytes;
            let end = (start + request_bytes).min(shared.len());
            let client = client.clone();
            let handle = handle.clone();
            let payload = std::sync::Arc::clone(&shared);
            writes.spawn(async move {
                let result = client
                    .write(&handle, offset + start as u64, &payload[start..end])
                    .await;
                (end, result)
            });
        }
        let mut first_error = None;
        while let Some(result) = writes.join_next().await {
            match result {
                Ok((end, Ok(()))) => {
                    if let Some(progress) = progress {
                        progress(progress_base + end as u64);
                    }
                }
                Ok((_, Err(error))) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(SftpError::Io(std::io::Error::other(format!(
                            "the SFTP write task failed: {error}"
                        ))));
                    }
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        sent = batch_end;
    }
    Ok(true)
}

struct ReadOptions<'a> {
    max_read: usize,
    pipeline_depth: usize,
    stop: Option<&'a AtomicBool>,
}

/// Reads a chunk with bounded SFTP pipelining, preserving servers that return
/// short data packets by falling back to ordered reads at the first short one.
/// `None` when it was stopped before the chunk was whole.
async fn read_remote<S>(
    client: &SftpClient<S>,
    handle: &crate::Handle,
    offset: u64,
    len: u64,
    options: ReadOptions<'_>,
) -> Result<Option<Vec<u8>>, SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let ReadOptions {
        max_read,
        pipeline_depth,
        stop,
    } = options;
    let wanted = usize::try_from(len).unwrap_or(usize::MAX);
    let read_size = max_read.max(1);
    let depth = pipeline_depth.max(1);
    let mut bytes = Vec::with_capacity(wanted);
    while bytes.len() < wanted {
        if stopped(stop) {
            return Ok(None);
        }
        let remaining = wanted - bytes.len();
        let requests = remaining.div_ceil(read_size).min(depth);
        let batch_start = bytes.len();
        let mut reads = tokio::task::JoinSet::new();
        for index in 0..requests {
            let start = batch_start + index * read_size;
            let request_len = (wanted - start).min(read_size);
            let client = client.clone();
            let handle = handle.clone();
            reads.spawn(async move {
                let piece = client
                    .read(&handle, offset + start as u64, request_len)
                    .await?;
                Ok::<_, SftpError>((start, request_len, piece))
            });
        }
        let mut pieces = Vec::with_capacity(requests);
        let mut first_error = None;
        while let Some(result) = reads.join_next().await {
            match result {
                Ok(Ok(piece)) => pieces.push(piece),
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(SftpError::Io(std::io::Error::other(format!(
                            "the SFTP read task failed: {error}"
                        ))));
                    }
                }
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        pieces.sort_by_key(|(start, _, _)| *start);
        let mut short_read = false;
        for (_, request_len, piece) in pieces {
            if piece.is_empty() {
                return Ok(Some(bytes));
            }
            short_read = piece.len() < request_len;
            bytes.extend_from_slice(&piece);
            if short_read {
                break;
            }
        }
        if short_read {
            while bytes.len() < wanted {
                if stopped(stop) {
                    return Ok(None);
                }
                let request_len = (wanted - bytes.len()).min(read_size);
                let piece = client
                    .read(handle, offset + bytes.len() as u64, request_len)
                    .await?;
                if piece.is_empty() {
                    break;
                }
                bytes.extend_from_slice(&piece);
            }
        }
    }
    Ok(Some(bytes))
}

/// Puts the part file over the destination.
///
/// The three ways, in the order they are tried:
///
/// 1. `posix-rename@openssh.com`, when the server offers it — the only
///    rename that overwrites;
/// 2. the v3 `RENAME` — which refuses an existing target, so the target is
///    moved **aside** first and **the window is recorded**;
/// 3. a **direct write**: the part file's bytes are copied over the
///    destination and the part file is removed. The bytes are not lost and
///    the fallback is **logged**.
///
/// ## The **code** says that the target is there
///
/// The v3 `RENAME` refuses an existing target with the status code **9**
/// (`SSH_FX_FILE_ALREADY_EXISTS`), and that **code** is what this function
/// reads. The server's **sentence** is not evidence: OpenSSH's own server
/// answers the code with the one word *"rename"*, and a sentence such as
/// *"the parent directory does not exist"* matches the other way — a client
/// that read the English deleted a good file.
///
/// The destination is moved **aside** and not destroyed, so a rename that
/// fails after the move puts the old file **back**; and the part file is
/// **kept** when the replace fails, because it holds the new bytes.
async fn replace_remote<S>(
    client: &SftpClient<S>,
    temp: &RemotePath,
    destination: &RemotePath,
) -> Result<ReplaceOutcome, SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    if client.server().supports(POSIX_RENAME_EXTENSION)
        && client.posix_rename(temp, destination).await.is_ok()
    {
        return Ok(ReplaceOutcome::Posix);
    }
    match client.rename(temp, destination).await {
        Ok(()) => return Ok(ReplaceOutcome::Plain),
        Err(error) => {
            if target_is_there(&error) {
                // The destination is moved **aside**, not destroyed: the
                // part file holds the new bytes already, and a rename that
                // fails after the move must not leave the destination gone.
                let aside = aside_remote_path(destination);
                match client.rename(destination, &aside).await {
                    Ok(()) => {
                        match client.rename(temp, destination).await {
                            Ok(()) => {
                                // The new file is in place; the old one is
                                // thrown away.
                                let _ = client.remove(&aside).await;
                                return Ok(ReplaceOutcome::MovedAside);
                            }
                            Err(second) => {
                                // The new file could not be put in place: the
                                // old one goes **back**, so the destination
                                // is what it was. The part file **stays** —
                                // it holds the new bytes, and the engine's
                                // cleanup is told to keep it.
                                let _ = client.rename(&aside, destination).await;
                                return Err(second);
                            }
                        }
                    }
                    Err(error) => {
                        // The destination could not be moved aside. It is
                        // **not** removed: nothing says the new bytes can
                        // be put in its place, and a destination that is
                        // gone with a failed rename is a lost file. Both
                        // files stay and the transfer fails.
                        return Err(error);
                    }
                }
            }
        }
    }
    // No usable rename: the bytes are copied over.
    copy_remote_file(client, temp, destination).await?;
    let _ = client.remove(temp).await;
    Ok(ReplaceOutcome::DirectWrite)
}

/// How a server-side copy was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyWay {
    /// One `copy-data` request: the bytes never left the server.
    OnServer,
    /// Read and written back through this machine.
    ThroughClient,
}

/// Copies a file on the server, byte for byte, and says which way it went.
///
/// One `copy-data` request when the server advertises it; the bytes through
/// the client otherwise (and when the server refuses the request). The
/// destination is created or truncated.
pub async fn copy_remote_file<S>(
    client: &SftpClient<S>,
    from: &RemotePath,
    to: &RemotePath,
) -> Result<CopyWay, SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // One request on the server when it offers `copy-data`; the bytes
    // through the client otherwise (and when the server refuses it).
    if client.server().supports(crate::client::COPY_DATA_EXTENSION)
        && client.copy_remote(from, to).await.is_ok()
    {
        return Ok(CopyWay::OnServer);
    }
    let attrs = client.stat(from).await?;
    let size = attrs.size.unwrap_or(0);
    let reader = client
        .open(from, OpenFlags::new(OpenFlags::READ), &Attrs::empty())
        .await?;
    let writer = client
        .open(
            to,
            OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT | OpenFlags::TRUNC),
            &Attrs::empty(),
        )
        .await?;
    let max = client.config().max_read_bytes.max(1);
    let mut done = 0u64;
    while done < size {
        let piece = client.read(&reader, done, max).await?;
        if piece.is_empty() {
            break;
        }
        client.write(&writer, done, &piece).await?;
        done += piece.len() as u64;
    }
    let _ = client.close(&reader).await;
    let _ = client.close(&writer).await;
    Ok(CopyWay::ThroughClient)
}

/// Sets the attributes on the server, and never fails the transfer.
///
/// The **ownership** is the part that may be refused: a server that will not
/// change the owner is asked again without it, and a server that refuses
/// that too is the caller's to record.
async fn set_remote_attrs<S>(
    client: &SftpClient<S>,
    path: &RemotePath,
    attrs: &Attrs,
) -> Result<(), SftpError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    match client.setstat(path, attrs).await {
        Ok(()) => Ok(()),
        Err(first) => {
            if attrs.uid.is_none() && attrs.gid.is_none() {
                return Err(first);
            }
            let mut without = attrs.clone();
            without.uid = None;
            without.gid = None;
            client.setstat(path, &without).await.map_err(|_| first)
        }
    }
}

/// Puts the local file in place.
///
/// ## The old file is never destroyed before the new one is there
///
/// On Windows a rename over an existing file fails, so the destination has
/// to be moved **aside** first: it is renamed to a temporary name in the
/// same directory, the part file is renamed over the destination, and only
/// then is the temporary thrown away.
///
/// The order is the whole point. If the second rename fails — the directory
/// is gone, the file is locked by another process, the disk is full — the
/// destination is **put back**, and the old content is still there. The old
/// code removed the destination and renamed again, and a failure between the
/// two destroyed the old content **and** the only copy of the new bytes: the
/// task failed, the engine asked for a cleanup, and the cleanup deleted the
/// part file.
///
/// The moment in which the destination is not there is **recorded** — it is
/// the window the "aside" opens — and it is true: the old file is beside the
/// destination, not gone.
///
/// The part file is **flushed to the disk before the rename**: the rename
/// publishes a **name**, and a name without the data behind it is the outcome
/// the part file exists to prevent. The flush goes through the backend's
/// [`Flusher`], so a test can count it.
///
/// The answer is `true` when the destination was **moved aside** — the
/// moment in which the file was not there.
pub fn replace_local(
    flusher: &dyn Flusher,
    renamer: &dyn Renamer,
    temp: &Path,
    destination: &Path,
) -> std::io::Result<bool> {
    flusher.flush(temp)?;
    match renamer.rename(temp, destination) {
        Ok(()) => Ok(false),
        Err(error) => {
            if !destination.exists() {
                return Err(error);
            }
            // The destination is moved **aside**, not destroyed.
            let aside = aside_path(destination);
            // A temporary left over from an earlier run would make the
            // rename fail on Windows, so it is thrown away first.
            let _ = fs::remove_file(&aside);
            renamer.rename(destination, &aside)?;
            match renamer.rename(temp, destination) {
                Ok(()) => {
                    // The new file is in place; the old one is thrown away.
                    let _ = fs::remove_file(&aside);
                    Ok(true)
                }
                Err(second) => {
                    // The new file could not be put in place: the old one
                    // goes **back**, so the destination is what it was.
                    let _ = renamer.rename(&aside, destination);
                    Err(second)
                }
            }
        }
    }
}

/// The name the destination is moved **aside** to.
///
/// It is in the **same directory** as the destination — a rename across
/// directories is not a rename on every filesystem — and it carries the
/// process's id, so two programs cannot fight over one name.
fn aside_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(format!(".emuterra-aside-{}", std::process::id()));
    destination.with_file_name(name)
}

/// The **remote** name the destination is moved **aside** to.
///
/// It is the remote half of [`aside_path`]: the same directory (a rename
/// across directories is not a rename on every server) and the same
/// process's id, so two programs cannot fight over one name.
fn aside_remote_path(destination: &RemotePath) -> RemotePath {
    let mut bytes = destination.as_bytes().to_vec();
    bytes.extend_from_slice(format!(".emuterra-aside-{}", std::process::id()).as_bytes());
    RemotePath::new(bytes)
}

/// Reads a piece of a local file.
fn read_local(path: &Path, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![0u8; len];
    let mut read = 0usize;
    while read < len {
        let count = file.read(&mut bytes[read..])?;
        if count == 0 {
            break;
        }
        read += count;
    }
    bytes.truncate(read);
    Ok(bytes)
}

/// Writes a piece of a local file.
///
/// The `truncate` flag is the caller's answer to "is what is in the file
/// ours?": a transfer that starts from the beginning truncates the file
/// **once**, before the first write, **whatever offset that write is at** —
/// a part file an earlier run left behind holds bytes that are not ours. A
/// **resumed** transfer does not truncate: the bytes that are in the file
/// are the chunks that were already transferred, and they are wanted.
fn write_local(path: &Path, offset: u64, bytes: &[u8], truncate: bool) -> std::io::Result<()> {
    let mut file = emuterra_fsutil::open_write_no_follow(path, true, truncate)?;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(bytes)?;
    file.flush()
}

/// The attributes of a local file, as the protocol carries them.
fn local_attrs(meta: &fs::Metadata) -> Attrs {
    let mut attrs = Attrs::empty();
    attrs.size = Some(meta.len());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        attrs.uid = Some(meta.uid());
        attrs.gid = Some(meta.gid());
        attrs.permissions = Some(meta.mode() & 0o7777);
    }
    #[cfg(not(unix))]
    {
        attrs.permissions = Some(if meta.is_dir() { 0o755 } else { 0o644 });
    }
    if let Ok(modified) = meta.modified() {
        if let Ok(since) = modified.duration_since(UNIX_EPOCH) {
            attrs.mtime = Some(since.as_secs() as u32);
        }
    }
    attrs
}

/// Keeps the attributes of a downloaded file.
fn apply_local_attrs(path: &Path, attrs: &Attrs) -> std::io::Result<()> {
    #[cfg(unix)]
    if let Some(mode) = attrs.permissions {
        use std::os::unix::fs::PermissionsExt;
        let file = emuterra_fsutil::open_write_no_follow(path, false, false)?;
        file.set_permissions(fs::Permissions::from_mode(mode & 0o7777))?;
    }
    if let Some(mtime) = attrs.mtime {
        let time = UNIX_EPOCH + Duration::from_secs(u64::from(mtime));
        let file = emuterra_fsutil::open_write_no_follow(path, false, false)?;
        file.set_times(fs::FileTimes::new().set_modified(time))?;
    }
    Ok(())
}

/// The modification time of a local file, in seconds.
fn mtime_of(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The remote path of the file the engine is writing to.
///
/// The engine's path is a **string** and the remote name is **bytes**. The
/// engine names the part file `<name>.emuterra-part-<id>` and the backend
/// takes the **suffix** the engine chose and puts it on the bytes — so the
/// two agree on the name without either of them inventing one.
///
/// The rule is [`crate::path::remote_write_path`]'s, and it is **one**
/// function: the verification asks the same question of the same path, and
/// two answers to "which file is this" are two files.
fn remote_write_path(spec: &TransferSpec, action_path: &str) -> Result<RemotePath, String> {
    crate::path::remote_write_path(&spec.remote, &spec.remote_display, action_path)
}

/// The local path of the file the engine is writing to.
///
/// The same trick as [`remote_write_path`]: the engine's path is a **string**
/// and a local name may hold bytes that are not text, so the **suffix** the
/// engine chose is taken and put on the real file name — and the bytes of the
/// name are the ones that were registered.
///
/// The rule is [`crate::path::local_write_path`]'s, and it is **one**
/// function, for the same reason as the remote one.
fn local_write_path(spec: &TransferSpec, action_path: &str) -> PathBuf {
    crate::path::local_write_path(&spec.local, &spec.local_display, action_path)
}

/// The name of a path — the part after the last slash.
fn last_component(path: &[u8]) -> Vec<u8> {
    match path.iter().rposition(|byte| *byte == b'/') {
        Some(index) => path[index + 1..].to_vec(),
        None => path.to_vec(),
    }
}

/// Joins a name onto a remote path.
fn join_remote(base: &RemotePath, name: &[u8]) -> RemotePath {
    let mut bytes = base.as_bytes().to_vec();
    if !bytes.ends_with(b"/") {
        bytes.push(b'/');
    }
    bytes.extend_from_slice(name);
    RemotePath::new(bytes)
}

/// Whether a refusal says that the destination is already there.
///
/// ## The **code** decides, and not the server's sentence
///
/// SFTP v3 carries the fact as the status code **9**
/// (`SSH_FX_FILE_ALREADY_EXISTS`), and the code is decoded **as itself**
/// ([`StatusCode::FileAlreadyExists`]) so that the answer to *"is the target
/// there?"* is a **number** the protocol defines.
///
/// The server's **sentence** is not evidence, in either direction:
///
/// * OpenSSH's own `sftp-server` answers the code with the one word
///   *"rename"* — which does not contain *"exist"*, so a client that
///   matched the English fell through to a **direct write** and left a
///   **partial** file where the old one had been;
/// * a sentence such as *"the parent directory does not exist"* contains
///   *"exist"* the other way, so the same client **deleted the good file**.
fn target_is_there(error: &SftpError) -> bool {
    matches!(
        error,
        SftpError::Status {
            code: StatusCode::FileAlreadyExists,
            ..
        }
    )
}

/// Whether a refusal says that the disk is full.
///
/// SFTP v3 has **no** code for "out of space".
fn is_no_space(error: &SftpError) -> bool {
    match error {
        SftpError::Status { message, .. } => {
            let lower = message.to_ascii_lowercase();
            lower.contains("no space") || lower.contains("not enough space")
        }
        _ => false,
    }
}

/// Whether the server's refusal names **no** reason.
///
/// OpenSSH's server answers a refused write with the word *"Failure"* and
/// nothing else: SFTP v3 has no code for "out of space" and the server does
/// not send the operating system's sentence for it. A refusal that names no
/// reason is the one the server's own free space has to explain.
fn is_bare_refusal(error: &SftpError) -> bool {
    match error {
        SftpError::Status { message, .. } => {
            let text = message.trim();
            text.is_empty() || text.eq_ignore_ascii_case("failure")
        }
        _ => false,
    }
}

/// The **directory** a path is in.
///
/// The bytes are the server's own; a path without a slash is in the root.
fn parent_of(path: &[u8]) -> Vec<u8> {
    emuterra_transfer::dircache::parent_or_root(path)
}

/// Whether the stream is gone.
fn is_closed(error: &SftpError) -> bool {
    matches!(error, SftpError::Closed)
}

/// The side of a transfer.
fn side_of(direction: Direction) -> Side {
    match direction {
        Direction::Upload => Side::Remote,
        Direction::Download => Side::Local,
    }
}

/// The engine's error for a failure of the server.
fn map_error(error: &SftpError, side: Side) -> TransferError {
    if is_no_space(error) {
        return TransferError::NoSpace { side };
    }
    match error {
        SftpError::Io(_) | SftpError::Closed => TransferError::Transient(error.to_string()),
        _ => TransferError::Permanent(error.to_string()),
    }
}

/// The engine's error for a failure of this machine's own file system.
///
/// A retry cannot change a missing permission, a path that is not a
/// directory or a full disk: those fail the file at once, with the OS
/// message. Anything else (an interrupted call, a would-block) may clear.
///
/// **A full disk is the one that pauses the side**: a disk that is out of
/// room stops every task whose destination is here, with the reason, and
/// not one file at a time.
fn local_io_error(error: &std::io::Error) -> TransferError {
    use std::io::ErrorKind::{
        InvalidInput, IsADirectory, NotADirectory, NotFound, PermissionDenied, ReadOnlyFilesystem,
        StorageFull,
    };
    match error.kind() {
        StorageFull => TransferError::NoSpace { side: Side::Local },
        NotADirectory | IsADirectory | PermissionDenied | ReadOnlyFilesystem | NotFound
        | InvalidInput => TransferError::Permanent(error.to_string()),
        _ => TransferError::Transient(error.to_string()),
    }
}

/// The events of a failure.
fn failed(task: TaskId, chunk: Option<u64>, error: TransferError) -> Vec<Event> {
    vec![Event::Failed { task, chunk, error }]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refused offset write is re-sent whole from the chunk's offset: a
    /// longer file (a later chunk landed first) is cut back, not trusted.
    #[tokio::test]
    async fn refused_offset_write_resends_the_whole_chunk() {
        use crate::client::{ClientConfig, SftpClient};
        use crate::test_server::{Faults, TestServer};
        let root = tempfile::tempdir().expect("a temporary directory");
        std::fs::create_dir_all(root.path().join("srv")).unwrap();
        std::fs::write(root.path().join("srv/f"), b"AAAAAAAAAA").unwrap();
        let faults = Faults {
            refuse_offset_write: true,
            ..Faults::default()
        };
        let server = TestServer::new(root.path(), faults);
        let (client_side, server_side) = tokio::io::duplex(256 * 1024);
        tokio::spawn(server.serve(server_side));
        let config = ClientConfig::from_settings(&emuterra_session::Settings::default());
        let (client, _) = SftpClient::start(client_side, config)
            .await
            .expect("handshake");
        let target = RemotePath::from_text("/srv/f");
        let mut state = TaskState {
            spec: TransferSpec::upload("unused", target.clone(), 6, 0),
            mode: WriteMode::Offset,
            handle: None,
            append_at: 0,
            written: false,
            keep: None,
            atomic_reported: false,
            keep_part: None,
            part_created: false,
            append_cut: None,
        };
        let outcome = upload_write(
            &client,
            &mut state,
            &target,
            2,
            b"bbbb",
            UploadWriteOptions {
                max_write: 32 * 1024,
                truncate: false,
                progress: None,
                stop: None,
            },
        )
        .await
        .expect("the upload goes on");
        assert!(matches!(outcome, UploadOutcome::SwitchedToAppend));
        assert_eq!(std::fs::read(root.path().join("srv/f")).unwrap(), b"AAbbbb");
    }

    /// A write that is stopped sends no further request, and an append stream
    /// that was stopped in a chunk is cut back before the chunk is sent again.
    #[tokio::test]
    async fn a_stopped_chunk_is_written_again_whole_and_a_stopped_read_answers_nothing() {
        use crate::client::{ClientConfig, SftpClient};
        use crate::test_server::{Faults, TestServer};
        let root = tempfile::tempdir().expect("a temporary directory");
        std::fs::create_dir_all(root.path().join("srv")).unwrap();
        let server = TestServer::new(root.path(), Faults::default());
        let (client_side, server_side) = tokio::io::duplex(256 * 1024);
        tokio::spawn(server.serve(server_side));
        let config = ClientConfig::from_settings(&emuterra_session::Settings::default());
        let (client, _) = SftpClient::start(client_side, config)
            .await
            .expect("handshake");
        let target = RemotePath::from_text("/srv/f");
        // Three batches of ten-byte requests, so that there is a next one to hold back.
        let size = 30 * client.config().pipeline_depth.max(1);
        let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        for mode in [WriteMode::Offset, WriteMode::Append] {
            let _ = std::fs::remove_file(root.path().join("srv/f"));
            let mut state = TaskState {
                spec: TransferSpec::upload("unused", target.clone(), size as u64, 0),
                mode,
                handle: None,
                append_at: 0,
                written: false,
                keep: None,
                atomic_reported: false,
                keep_part: None,
                part_created: false,
                append_cut: None,
            };
            let stop = Arc::new(AtomicBool::new(false));
            let pressed = Arc::clone(&stop);
            let press = move |_| pressed.store(true, Ordering::SeqCst);
            let options = |progress, stop| UploadWriteOptions {
                max_write: 10,
                truncate: false,
                progress,
                stop,
            };
            let outcome = upload_write(
                &client,
                &mut state,
                &target,
                0,
                &bytes,
                options(Some(&press), Some(&stop)),
            )
            .await
            .expect("stopped");
            assert!(matches!(outcome, UploadOutcome::Stopped), "{mode:?}");
            let landed = std::fs::read(root.path().join("srv/f")).unwrap().len();
            // One batch: the requests that were already sent.
            let batch = if mode == WriteMode::Offset {
                10 * client.config().pipeline_depth.max(1)
            } else {
                10
            };
            assert_eq!(landed, batch, "{mode:?}");

            let outcome =
                upload_write(&client, &mut state, &target, 0, &bytes, options(None, None))
                    .await
                    .expect("written");
            assert!(matches!(outcome, UploadOutcome::Written), "{mode:?}");
            assert_eq!(std::fs::read(root.path().join("srv/f")).unwrap(), bytes);
        }

        let handle = client
            .open(&target, OpenFlags::new(OpenFlags::READ), &Attrs::empty())
            .await
            .expect("open");
        let stop = AtomicBool::new(true);
        let read = read_remote(
            &client,
            &handle,
            0,
            100,
            ReadOptions {
                max_read: 10,
                pipeline_depth: 1,
                stop: Some(&stop),
            },
        )
        .await
        .expect("stopped");
        assert!(read.is_none());
    }

    /// A destination that cannot be moved aside is **kept**, with the part
    /// file: the fallback does not remove it before the new bytes are in
    /// place.
    #[tokio::test]
    async fn replace_keeps_both_files_when_the_aside_move_fails() {
        use crate::client::{ClientConfig, SftpClient};
        use crate::test_server::{Faults, TestServer};
        let root = tempfile::tempdir().expect("a temporary directory");
        std::fs::create_dir_all(root.path().join("srv")).unwrap();
        std::fs::write(root.path().join("srv/dest"), b"old").unwrap();
        std::fs::write(root.path().join("srv/dest.part"), b"new").unwrap();
        let destination = RemotePath::from_text("/srv/dest");
        // The aside name is taken, so moving the destination aside fails.
        let aside = String::from_utf8(aside_remote_path(&destination).as_bytes().to_vec()).unwrap();
        std::fs::write(root.path().join(aside.trim_start_matches('/')), b"squatter").unwrap();
        let faults = Faults {
            no_posix_rename: true,
            ..Faults::default()
        };
        let server = TestServer::new(root.path(), faults);
        let (client_side, server_side) = tokio::io::duplex(256 * 1024);
        tokio::spawn(server.serve(server_side));
        let config = ClientConfig::from_settings(&emuterra_session::Settings::default());
        let (client, _) = SftpClient::start(client_side, config)
            .await
            .expect("handshake");
        let result = replace_remote(
            &client,
            &RemotePath::from_text("/srv/dest.part"),
            &destination,
        )
        .await;
        assert!(result.is_err(), "the replace fails: {result:?}");
        assert_eq!(std::fs::read(root.path().join("srv/dest")).unwrap(), b"old");
        assert_eq!(
            std::fs::read(root.path().join("srv/dest.part")).unwrap(),
            b"new"
        );
    }

    #[test]
    fn a_name_windows_cannot_hold_is_refused_with_the_reason() {
        let cases: &[(&[u8], &str)] = &[
            (b"a:b", "Windows does not allow"),
            (b"a*b", "Windows does not allow"),
            (b"a?b", "Windows does not allow"),
            (b"a<b", "Windows does not allow"),
            (b"a|b", "Windows does not allow"),
            (b"a\"b", "Windows does not allow"),
            (b"NUL", "Windows reserves"),
            (b"com1", "Windows reserves"),
            (b"trailing.", "Windows drops"),
            (b"trailing ", "Windows drops"),
        ];
        for (name, expected) in cases {
            let problem = local_name_problem(name, NameTarget::Windows)
                .unwrap_or_else(|| panic!("{name:?} is refused on Windows"));
            assert!(
                problem.contains(expected),
                "the reason names the rule: {problem}"
            );
        }
    }

    #[test]
    fn a_name_that_is_not_utf8_is_refused_on_windows_and_kept_elsewhere() {
        let name = b"caf\xFF-1";
        let problem =
            local_name_problem(name, NameTarget::Windows).expect("Windows cannot hold the name");
        assert!(problem.contains("UTF-8"), "the reason says so: {problem}");
        if !cfg!(windows) {
            assert!(
                local_name_problem(name, NameTarget::ThisMachine).is_none(),
                "a Unix machine holds a name that is not UTF-8"
            );
        }
    }

    /// The shared rule refuses drive prefixes, streams, devices
    /// (also with a trailing space) and control characters on Windows.
    #[test]
    fn windows_hostile_names_are_all_refused() {
        for name in [
            &b"C:x"[..],
            b"a:b",
            b"CON",
            b"con.txt",
            b"CON .txt",
            b"COM1",
            b"a.",
            b"a ",
            b"a\x01b",
            b"a\\b",
        ] {
            assert!(
                local_name_problem(name, NameTarget::Windows).is_some(),
                "{name:?} must be refused"
            );
        }
        assert!(local_name_problem(b"console.txt", NameTarget::Windows).is_none());
    }

    #[test]
    fn a_name_with_a_zero_byte_is_refused_everywhere() {
        let problem = local_name_problem(b"a\0b", NameTarget::ThisMachine)
            .expect("a zero byte is refused everywhere");
        assert!(
            problem.contains("zero byte"),
            "the reason says so: {problem}"
        );
    }
}

#[cfg(test)]
mod local_error_tests {
    use super::*;
    use std::io::{Error, ErrorKind};

    /// A local error a retry cannot change fails the file at once, with the
    /// OS message; an interrupted call may clear.
    #[test]
    fn a_local_error_a_retry_cannot_change_is_permanent() {
        for kind in [
            ErrorKind::NotADirectory,
            ErrorKind::IsADirectory,
            ErrorKind::PermissionDenied,
            ErrorKind::ReadOnlyFilesystem,
            ErrorKind::NotFound,
            ErrorKind::InvalidInput,
        ] {
            let error = local_io_error(&Error::new(kind, "the OS message"));
            assert!(
                matches!(&error, TransferError::Permanent(text) if text.contains("the OS message")),
                "{kind:?}: {error:?}"
            );
        }
        assert!(matches!(
            local_io_error(&Error::from(ErrorKind::Interrupted)),
            TransferError::Transient(_)
        ));
    }

    /// A full disk pauses **this** side, with the reason.
    ///
    /// The OS's own sentence says "there is not enough space on the disk",
    /// and the engine's own sentence says which side ran out of room. The
    /// error carries both: the side is what the engine acts on, and the
    /// reason is what the person reads.
    #[test]
    fn a_full_disk_is_the_local_side_running_out_of_room() {
        let error = local_io_error(&Error::new(
            ErrorKind::StorageFull,
            "there is not enough space on the disk",
        ));
        assert!(
            matches!(&error, TransferError::NoSpace { side } if *side == Side::Local),
            "{error:?}"
        );
        assert!(
            error.to_string().contains("out of space"),
            "the reason names the disk: {error}"
        );
    }
}
