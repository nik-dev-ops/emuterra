//! The **runner**: the transfer engine and the SFTP backend, driven together.
//!
//! ## What this module is
//!
//! The engine ([`emuterra_transfer`]) is **sans-IO**: it is fed events and it
//! answers actions, and it never opens a socket, never spawns a thread and
//! never reads a clock. The backend ([`emuterra_sshfs::backend::SftpBackend`])
//! is the other half: it knows how to move the bytes over SFTP. **Neither of
//! them drives the other** — a driver has to exist, and this is it.
//!
//! The driver is three things, and they are three things because each of them
//! has a rule that would otherwise be in two places:
//!
//! * the **loop** — the engine is asked what to do, the backend does it, and
//!   the backend's answers go back into the engine;
//! * the **journal** — the record a killed transfer leaves behind, written
//!   through the journal's own atomic writer and read back by
//!   [`TransferRunner::resume`];
//!
//! ## The verification is a hook, and not a step after the transfer
//!
//! The engine asks its verifier before it renames the part file over the
//! destination, and the answer decides whether the rename happens at all. A
//! verification that ran *after* the rename would report a mismatch about a
//! file that had already been replaced. So the verifier here is the engine's
//! hook, and the bytes it compares are the bytes **in the part file**, which
//! is where they are before the rename.
//!
//! ## The level is the **request's**
//!
//! [`TransferRequest::verify`] is the level the caller asked for — the command
//! line's `--verify` — and it is the level the verifier compares at. The
//! settings file (`transfer.verify`) is the **default** and not the answer: a
//! runner that took the level from the settings alone would make `--verify` a
//! no-op, and the `full` level unreachable from the command line. A **resume**
//! carries no level of its own — the journal has no field for one — so it
//! falls back to the settings' own.
//!
//! ## The journal now names its direction by **its destination**
//!
//! The two crates used to name the flow oppositely:
//! `emuterra_sshfs::backend::Direction::Upload` moves the bytes **from this
//! machine to the server**, while
//! `emuterra_transfer::journal::TransferDirection::Upload` moved them **from
//! the server to this machine**. The journal's variants are
//! [`TransferDirection::ToServer`] and [`TransferDirection::ToLocal`] now, so
//! both crates name where the bytes **end** and no reader has to hold two
//! conventions. The mapping is still written down **here**, in one place —
//! [`journal_direction`] and [`direction_of`] — so that the journal's field is
//! written with the value that makes [`emuterra_transfer::Engine::restore`]
//! rebuild the same task, and the wire strings stay the format's own
//! (`"upload"` = [`TransferDirection::ToLocal`], `"download"` =
//! [`TransferDirection::ToServer`]).
//!
//! ## Nothing here is a front end
//!
//! The runner draws nothing and prints nothing: it reports through a channel
//! ([`Progress`]) and answers with a [`TransferReport`]. The window and the
//! command line share the same runner, and a rule that lived
//! in one of them would be a rule the other one does not keep.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshfs::backend::{Direction as BackendDirection, SftpBackend, TransferSpec};
use emuterra_sshfs::{Attrs, NameEntry, OpenFlags, RemotePath, SftpClient, SftpError, StatVfs};
use emuterra_transfer::engine::{
    Action, Engine, Event, FileState, FileTask, Side, TaskId, TaskView, Verification,
};
use emuterra_transfer::journal::{
    Journal, JournalSink as JournalFile, JournalState, JournalTask, SourceFacts, TransferDirection,
};
use emuterra_transfer::verify::{
    Checksum, ChecksumAlgo, Hasher, VerificationFacts, Verifier as LevelVerifier, Verify,
    VerifyOutcome,
};
use emuterra_transfer::Backend;
use tokio::io::{AsyncRead, AsyncWrite};

/// How many rounds in a row may pass without a byte moving or a state
/// changing before a run is ended as stalled. A round that makes progress
/// resets the count, so a long legitimate transfer never reaches it; a
/// backoff is at most minutes of synthetic time (50 ms per quiet round).
const MAX_QUIET_ROUNDS: usize = 100_000;

/// A byte stream the transfer backend can run over.
///
/// The **two** traits of the stream in **one** trait, because a trait object
/// may name only one non-auto trait — and the backend needs a reader and a
/// writer.
pub trait SftpReadWrite: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> SftpReadWrite for T {}

/// The stream of an SFTP channel, **boxed**.
///
/// The box is what lets a front end hold the channel without naming the SSH
/// crate's types: `emuterra-core` is the layer that knows SSH, and a front end
/// that has to name `emuterra_sshcore::ChannelStream` has learned something it
/// has no business knowing.
pub type SftpStream = Box<dyn SftpReadWrite>;

/// How many SFTP channels the queue uses.
///
/// The number is the **ceiling of files in flight** (`transfer.max_files`) plus
/// **one**: every file that is in flight has a channel of its own, and the
/// runner keeps a channel of its own for the checks it makes on the
/// destination (the verification), so that a check does not wait behind the
/// bytes of a file.
pub fn channel_count(settings: &Settings) -> usize {
    usize::try_from(settings.int_or_default("transfer.max_files").max(1)).unwrap_or(1) + 1
}

/// Opens a connection to a host and hands back the SFTP channel's stream.
///
/// The **connection** is opened for commands — no shell, no terminal — and the
/// channel is opened on **that** connection, so the transfer rides one
/// authentication.
pub fn open_channel(
    resolved: &emuterra_sshconf::ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    settings: &Settings,
) -> Result<SftpStream, TransferError> {
    let session = crate::connect::connect_exec(
        resolved,
        passwords,
        host_key,
        None,
        // `ssh_config(5)`: an `IdentityFile` that is not there is a warning and the next
        // method is tried, as the window does (`connect.rs::identity_files_for`).
        crate::connect::ConnectOptions {
            missing_identity_is_fatal: false,
            ..crate::connect::ConnectOptions::default()
        },
    )
    .map_err(|error| match error {
        crate::ConnectError::HostKey { detail, .. } => {
            TransferError::HostKey(detail.unwrap_or_else(|| "the key is not known".to_string()))
        }
        crate::ConnectError::Auth { detail } => TransferError::Auth(detail),
        other => TransferError::Backend(other.to_string()),
    })?;
    let stream = crate::sftp::open_sftp_stream(&session, settings)
        .map_err(|error| TransferError::Backend(error.to_string()))?;
    // The session may be dropped here: the channel's own guard keeps the driver
    // and its runtime alive.
    Ok(Box::new(stream))
}

/// The SCP side's handle types, for the front ends that do not name the SSH crate.
pub use emuterra_sshcore::sync_session::{SessionChannels, SyncSession};

mod helpers;
mod runner;
mod stops;
mod verify;
pub use self::helpers::*;
pub use self::runner::*;
pub use self::stops::TransferStops;
use self::verify::*;

/// The remote side a command opened by the mode (`sftp.mode`).
pub enum RemoteWay {
    /// The SFTP channels' streams — the engine's runner takes them.
    ///
    /// There is **more than one** when the queue moves several files at the
    /// same time: every file in flight has a channel of its own.
    Sftp {
        /// The streams of the channels.
        streams: Vec<SftpStream>,
        /// The sentences the opening had to say — a server that refused a
        /// channel, most of the time.
        notes: Vec<String>,
    },
    /// SCP: exec channels on the session's own connection.
    Scp {
        /// The handle the exec channels are opened through.
        channels: emuterra_sshcore::sync_session::SessionChannels,
        /// `true` when SFTP was asked first and the subsystem was refused.
        fell_back: bool,
        /// The session, kept so the connection stays up while the commands
        /// run.
        session: emuterra_sshcore::sync_session::SyncSession,
    },
}

/// [`open_channel`] by the **mode**: `sftp` opens the SFTP stream (no
/// fallback), `scp` opens no SFTP at all, `auto` falls back to SCP only when
/// the server refused the subsystem.
pub fn open_remote(
    resolved: &emuterra_sshconf::ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    settings: &Settings,
    mode: crate::scp::SftpMode,
    legacy_algorithms: bool,
) -> Result<RemoteWay, TransferError> {
    let session = crate::connect::connect_exec(
        resolved,
        passwords,
        host_key,
        None,
        // `ssh_config(5)`: an `IdentityFile` that is not there is a warning and the next
        // method is tried, as the window does (`connect.rs::identity_files_for`).
        crate::connect::ConnectOptions {
            missing_identity_is_fatal: false,
            legacy_algorithms,
            ..crate::connect::ConnectOptions::default()
        },
    )
    .map_err(|error| match error {
        crate::ConnectError::HostKey { detail, .. } => {
            TransferError::HostKey(detail.unwrap_or_else(|| "the key is not known".to_string()))
        }
        crate::ConnectError::Auth { detail } => TransferError::Auth(detail),
        other => TransferError::Backend(other.to_string()),
    })?;
    match crate::scp::choose(mode, || crate::sftp::open_sftp_stream(&session, settings))
        .map_err(|error| TransferError::Backend(error.to_string()))?
    {
        crate::scp::Way::Sftp(stream) => {
            // The **first** channel is open: the rest are opened now, and a
            // server that refuses one keeps the channels it has.
            let mut streams: Vec<SftpStream> = vec![Box::new(stream)];
            let mut notes: Vec<String> = Vec::new();
            for _ in 1..channel_count(settings) {
                match crate::sftp::open_sftp_stream(&session, settings) {
                    Ok(stream) => streams.push(Box::new(stream)),
                    Err(error) => {
                        notes.push(format!(
                            "the server refused another SFTP channel: {error}; \
                             the queue uses {} channel(s)",
                            streams.len()
                        ));
                        break;
                    }
                }
            }
            Ok(RemoteWay::Sftp { streams, notes })
        }
        crate::scp::Way::Scp { fell_back } => Ok(RemoteWay::Scp {
            channels: emuterra_sshcore::sync_session::SessionChannels::of(&session),
            fell_back,
            session,
        }),
    }
}

/// [`open_remote`] for **sudo**: the SFTP channel runs `sudo -n --
/// <sftp-server>` on an `exec` channel of the same connection.
///
/// One channel: a root channel is not multiplied. `sudo` asks nothing of the
/// terminal; a password is asked through `asker` and stored only when the
/// person said *Remember*. SCP is not a way here: the caller refuses
/// `--scp` before it gets this far.
pub fn open_remote_sudo(
    resolved: &emuterra_sshconf::ResolvedHost,
    passwords: Box<dyn emuterra_sshcore::PasswordSource>,
    host_key: Arc<dyn emuterra_sshcore::HostKeyVerifier>,
    settings: &Settings,
    store: Option<&dyn emuterra_secrets::SecretStore>,
    asker: &dyn crate::sftp_sudo::SudoAsker,
    legacy_algorithms: bool,
) -> Result<RemoteWay, TransferError> {
    use crate::sftp_sudo as sudo;
    let session = crate::connect::connect_exec(
        resolved,
        passwords,
        host_key,
        None,
        crate::connect::ConnectOptions {
            missing_identity_is_fatal: false,
            legacy_algorithms,
            ..crate::connect::ConnectOptions::default()
        },
    )
    .map_err(|error| match error {
        crate::ConnectError::HostKey { detail, .. } => {
            TransferError::HostKey(detail.unwrap_or_else(|| "the key is not known".to_string()))
        }
        crate::ConnectError::Auth { detail } => TransferError::Auth(detail),
        other => TransferError::Backend(other.to_string()),
    })?;
    let channels = emuterra_sshcore::sync_session::SessionChannels::of(&session);
    let paths = sudo::configured_paths(settings);
    let prepared =
        sudo::prepare(&channels, &paths).map_err(|error| TransferError::Backend(error.reason()))?;
    let password = if prepared.needs_password {
        let key =
            emuterra_secrets::SecretKey::sudo(&resolved.hostname, resolved.port, &resolved.user);
        let secret = sudo::password_for(store, &key, asker, &resolved.hostname, &resolved.user)
            .ok_or_else(|| TransferError::Backend(sudo::SudoError::Declined.reason()))?;
        Some(secret)
    } else {
        None
    };
    let stream = sudo::open_stream(&channels, &prepared, password.as_ref())
        .map_err(|error| TransferError::Backend(error.reason()))?;
    Ok(RemoteWay::Sftp {
        streams: vec![Box::new(stream)],
        notes: vec![format!("SFTP runs through sudo ({})", prepared.server_path)],
    })
}

/// Which way the bytes move — **the runner's own words**.
///
/// The two crates below use the opposite names for the same flow; the mapping
/// is written out in [`journal_direction`] and [`direction_of`] and nowhere
/// else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// From this machine to the server.
    Upload,
    /// From the server to this machine.
    Download,
}

impl Direction {
    /// The word the runner uses for it.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Upload => "upload",
            Direction::Download => "download",
        }
    }

    /// The direction the **backend** uses.
    ///
    /// The backend's `Upload` is this machine to the server — the ordinary
    /// meaning — and it is the opposite of the journal's (see the module's
    /// header).
    fn backend(self) -> BackendDirection {
        match self {
            Direction::Upload => BackendDirection::Upload,
            Direction::Download => BackendDirection::Download,
        }
    }

    /// Whether the **destination** is on this machine.
    fn destination_is_local(self) -> bool {
        matches!(self, Direction::Download)
    }
}

/// One file to move.
#[derive(Debug, Clone)]
pub struct TransferFile {
    /// The path on this machine.
    pub local: PathBuf,
    /// The path on the server, as **bytes**.
    pub remote: RemotePath,
    /// The size of the source, in bytes.
    pub size: u64,
    /// The source's modification time, in **seconds** since the epoch.
    pub mtime: u64,
}

/// What happens to a file that is on **both** sides of a **merged** tree.
///
/// The **merge** is the rule of a folder copied onto a folder that is there
/// already: the files that are only in the source are **added**, and the
/// files that are on both sides follow the person's **own** conflict choice
/// (the window's `sftp.copy_mode` and the row's question). The rule is
/// carried by the **tree**, because a tree is the one thing that merges —
/// a single file is not merged with anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictRule {
    /// The source replaces the destination.
    ///
    /// The default: a copy that replaces what is there is what a copy has
    /// always done, and a person who asked for something else says so.
    #[default]
    Overwrite,
    /// The destination is left as it is.
    ///
    /// The file is **not** copied, and the run says so — the sentence names
    /// the file that collided.
    Skip,
    /// The source replaces the destination **only when the source is
    /// newer**. A file that is not newer is left as it is, and the run says
    /// so.
    OverwriteIfNewer,
    /// A **shorter** destination is continued from where it ends. A
    /// destination that is not shorter than the source — or a folder — is
    /// replaced as with [`ConflictRule::Overwrite`].
    Resume,
}

/// One **tree** to copy.
///
/// A tree is **not** a second kind of transfer: the walk turns it into
/// ordinary files, and every one of them is an ordinary task — its own
/// chunks, its own verification, its own journal entry. The two roots are:
///
/// * for an **upload**, the folder on this machine and the folder it is
///   copied **into** on the server;
/// * for a **download**, the folder on the server and the folder it is
///   copied **into** on this machine.
///
/// The two roots are the **folder itself**, not the folder that holds it:
/// a tree whose root is `/srv/docs` puts `/srv/docs/a.txt` where `/srv/docs`
/// already holds one — that is the **merge**.
#[derive(Debug, Clone)]
pub struct TransferTree {
    /// The root of the tree on the server, as bytes.
    pub remote: RemotePath,
    /// The root of the tree on this machine.
    pub local: PathBuf,
    /// What happens to a file that is on both sides.
    pub conflict: ConflictRule,
}

/// What a caller asks for.
#[derive(Debug, Clone)]
pub struct TransferRequest {
    /// The alias of the host — the name the journal carries.
    pub session: String,
    /// The resolved `user@host:port` — the **store key** the journal carries.
    ///
    /// A key may be shown; a value never is, and this is a key.
    pub target: String,
    /// Which way the bytes move.
    pub direction: Direction,
    /// The files to move.
    pub files: Vec<TransferFile>,
    /// The trees to move — each of them a list of ordinary files.
    pub trees: Vec<TransferTree>,
    /// How far a file is verified (`transfer.verify`).
    pub verify: Verify,
}

/// What happened to one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The bytes are there and the verification passed.
    Done,
    /// The transfer stopped, and this is why.
    Failed(String),
    /// The person stopped it.
    Cancelled,
}

/// What the verification said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    /// The level that was **applied** — `length` when `remote-hash` fell back.
    pub level: Verify,
    /// Whether the comparison passed.
    pub passed: bool,
    /// The note, when a level was downgraded.
    pub note: Option<String>,
    /// The detail of a failure.
    pub detail: Option<String>,
}

/// A file that arrived: where it was read from and written to, and what the
/// source was when it was queued. A move checks its originals against this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedFile {
    /// The path on this machine.
    pub local: PathBuf,
    /// The path on the server.
    pub remote: String,
    /// The size of the source.
    pub size: u64,
    /// The modification time of the source, in seconds; `0` when unknown.
    pub mtime: u64,
}

/// What one file ended as.
#[derive(Debug, Clone)]
pub struct FileReport {
    /// The file's name — the path the bytes are read from.
    pub name: String,
    /// What happened to it.
    pub outcome: Outcome,
    /// How many bytes moved.
    pub done: u64,
    /// How many bytes there are.
    pub total: u64,
    /// The verification's answer, when one was made.
    pub verification: Option<VerificationReport>,
}

/// What a run did.
#[derive(Debug, Clone, Default)]
pub struct TransferReport {
    /// One row per file, in the order the files were queued.
    pub files: Vec<FileReport>,
    /// The sentences the backend and the verifier had to say.
    pub notes: Vec<String>,
    /// The folders that were asked for and not copied at all.
    pub refused_trees: Vec<RefusedTree>,
}

/// A folder that was not copied in full: what its destination holds could not
/// be listed, so the conflict rule could not be kept, or a part of its source
/// could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedTree {
    /// The destination, as a person reads it.
    pub destination: String,
    /// Why — the system's or the server's words.
    pub reason: String,
    /// Whether it is the source that could not be read; the readable part is
    /// then copied.
    pub source_unread: bool,
}

impl RefusedTree {
    /// The catalogue key of the sentence that says this.
    pub fn message_key(&self) -> &'static str {
        if self.source_unread {
            "fault.transfer.folder-incomplete"
        } else {
            "fault.transfer.folder-refused"
        }
    }
}

impl TransferReport {
    /// Whether every file is done and no folder was refused.
    pub fn all_done(&self) -> bool {
        self.refused_trees.is_empty()
            && self
                .files
                .iter()
                .all(|file| matches!(file.outcome, Outcome::Done))
    }

    /// The files that did not make it.
    pub fn failures(&self) -> Vec<&FileReport> {
        self.files
            .iter()
            .filter(|file| !matches!(file.outcome, Outcome::Done))
            .collect()
    }
}

/// What the transfer is doing, as it happens.
///
/// The runner **draws nothing** and prints nothing: a front end that wants to
/// show the progress reads this, and a front end that does not simply does not
/// ask for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// A file's transfer has started.
    Started {
        /// The file's name.
        name: String,
        /// How many bytes there are.
        total: u64,
    },
    /// Some of a file's bytes have moved.
    Advanced {
        /// The file's name.
        name: String,
        /// How many bytes are there.
        done: u64,
        /// How many bytes there are.
        total: u64,
    },
    /// A file is finished — `ok` says whether it passed.
    Finished {
        /// The file's name.
        name: String,
        /// Whether the file made it.
        ok: bool,
    },
}

/// Where the progress goes.
///
/// It is a **callback** and not a channel, and the reason is the **order**:
/// the runner calls it on the thread that drives the transfer, so what a
/// consumer does with an event happens **before** the runner's next step —
/// before the verification that reads the file back and before the rename
/// that puts it in place. A consumer that acts on the progress (a person
/// watching a bar, a test that looks at the file the bytes are in) therefore
/// acts on the state the event described and not on a state that has already
/// moved on.
///
/// A front end that wants the events on **its own** thread makes a channel of
/// its own and sends them there from the callback.
pub type ProgressSink = Box<dyn FnMut(Progress) + Send>;
/// A thread-safe row-progress observer, called while SFTP writes are in flight.
pub type LiveProgressSink = Arc<dyn Fn(TaskId, u64) + Send + Sync>;

/// Why the runner could not do what it was asked.
#[derive(Debug)]
pub enum TransferError {
    /// The SFTP channel could not be opened, or the protocol failed.
    Backend(String),
    /// The server answered with **text** instead of speaking SFTP.
    ///
    /// A `ForceCommand`, a login script that prints something, a banner: the
    /// bytes that came are prose, and the first four of them were read as the
    /// length of a packet. The sample is what the server said — cut, and
    /// **sanitised** — so a person can read it.
    NotSftp {
        /// What the server sent.
        sample: String,
    },
    /// The journal could not be written.
    Journal(String),
    /// The **host key** was refused.
    ///
    /// Its own variant and not a transport string: a host key nobody has
    /// compared is the one failure a person can act on, and a front end has to
    /// be able to tell it from "the port is refused" without matching on
    /// English.
    HostKey(String),
    /// The **authentication** was refused.
    ///
    /// Its own variant, for the same reason as the host key's.
    Auth(String),
}

impl TransferError {
    /// The **catalogue row** that says this fault, and the arguments it takes.
    ///
    /// The crate does **not** read the catalogue itself: it names the row and
    /// the data, and the front end that speaks the language reads the row.
    pub fn sentence(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        Some(match self {
            TransferError::Backend(detail) => {
                ("fault.transfer.backend", vec![("detail", detail.clone())])
            }
            TransferError::NotSftp { sample } => {
                (crate::sftp::NOT_SFTP_ROW, vec![("sample", sample.clone())])
            }
            TransferError::Journal(detail) => {
                ("fault.transfer.journal", vec![("detail", detail.clone())])
            }
            TransferError::HostKey(detail) => {
                ("fault.transfer.host-key", vec![("detail", detail.clone())])
            }
            TransferError::Auth(detail) => {
                ("fault.transfer.auth", vec![("detail", detail.clone())])
            }
        })
    }
}

/// The transfer error of the **backend's** error.
///
/// The one error that keeps its **kind** is the server that answered with
/// text instead of speaking SFTP: the row that says it names the
/// `ForceCommand` and shows what the server sent, and a string would lose
/// both.
fn backend_error(error: emuterra_sshfs::BackendError) -> TransferError {
    match error {
        emuterra_sshfs::BackendError::Sftp(SftpError::NotSftp { sample }) => {
            TransferError::NotSftp { sample }
        }
        other => TransferError::Backend(other.to_string()),
    }
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransferError::Backend(detail) => write!(f, "the transfer could not run: {detail}"),
            TransferError::NotSftp { sample } => {
                write!(f, "the server answered with text instead of SFTP: {sample}")
            }
            TransferError::Journal(detail) => {
                write!(f, "the journal could not be written: {detail}")
            }
            TransferError::HostKey(detail) => {
                write!(f, "the host key was not accepted: {detail}")
            }
            TransferError::Auth(detail) => {
                write!(f, "the authentication was refused: {detail}")
            }
        }
    }
}

impl std::error::Error for TransferError {}

#[cfg(test)]
mod lane_tests {
    //! The **lane that dies**: a task whose lane is gone must fail with the
    //! error, and the queue must keep moving.
    //!
    //! The server is the in-process SFTP server of `emuterra-sshfs` over an
    //! in-memory channel — no host, no network. The dead lane is a lane whose
    //! jobs channel is closed: the thread's inbox loses its last sender and
    //! the thread ends, which is exactly the state a lane that fell over
    //! leaves behind.

    use super::*;
    use emuterra_sshfs::test_server::{Faults, TestServer};

    /// A server over one half of an in-memory channel, on a thread of its
    /// own — the runtime lives as long as the server does.
    fn serve(root: &Path, stream: tokio::io::DuplexStream) -> std::thread::JoinHandle<()> {
        let server = TestServer::new(root, Faults::default());
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime for the server");
            runtime.block_on(server.serve(stream));
        })
    }

    /// A lane whose send fails **fails its task**, and the other lane's file
    /// still moves: the queue never waits for an answer that cannot come.
    #[test]
    fn a_dead_lane_fails_its_task_and_the_queue_keeps_moving() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dir.path().join("served");
        std::fs::create_dir_all(root.join("served")).expect("the served directory");
        let bytes = vec![7u8; 4096];
        let first = dir.path().join("first.bin");
        let second = dir.path().join("second.bin");
        std::fs::write(&first, &bytes).expect("the first file");
        std::fs::write(&second, &bytes).expect("the second file");

        let mut settings = Settings::default();
        settings
            .set("transfer.parallel_files", "2")
            .expect("the key is in the schema");
        settings
            .set("transfer.max_files", "2")
            .expect("the key is in the schema");
        settings
            .set("transfer.chunk_size_kb", "256")
            .expect("the key is in the schema");
        settings
            .set("transfer.adaptive.enabled", "false")
            .expect("the key is in the schema");

        let (client_first, server_first) = tokio::io::duplex(256 * 1024);
        let (client_second, server_second) = tokio::io::duplex(256 * 1024);
        let (client_third, server_third) = tokio::io::duplex(256 * 1024);
        let _first_server = serve(&root, server_first);
        let _second_server = serve(&root, server_second);
        let _third_server = serve(&root, server_third);

        let mut runner = TransferRunner::new(&settings, client_first).expect("the runner");
        runner
            .add_lane(client_second)
            .expect("the first lane opens");
        runner
            .add_lane(client_third)
            .expect("the second lane opens");

        // **Kill lane 0**: its jobs channel is closed, so the lane thread's
        // inbox loses its last sender and the thread ends — the state a lane
        // that fell over leaves behind.
        let (dead, gone) = mpsc::channel::<Job>();
        drop(gone);
        let old = std::mem::replace(&mut runner.workers[0].jobs, dead);
        drop(old);

        let request = TransferRequest {
            session: "fixture".to_string(),
            target: "root@192.0.2.10:22".to_string(),
            direction: Direction::Upload,
            files: vec![
                TransferFile {
                    local: first,
                    remote: RemotePath::new(b"/served/first.bin".to_vec()),
                    size: bytes.len() as u64,
                    mtime: 0,
                },
                TransferFile {
                    local: second,
                    remote: RemotePath::new(b"/served/second.bin".to_vec()),
                    size: bytes.len() as u64,
                    mtime: 0,
                },
            ],
            trees: Vec::new(),
            verify: Verify::Length,
        };
        runner.enqueue(&request);

        // The queue is driven the way the window drives it — one action at a
        // time — and it must come to rest, not wait for ever.
        let deadline = Instant::now() + Duration::from_secs(10);
        while runner.step_one(Instant::now()) {
            assert!(
                Instant::now() < deadline,
                "the queue hung on the dead lane: outstanding={} pending={} {:?}",
                runner.outstanding,
                runner.pending.len(),
                runner.snapshot()
            );
        }

        let snapshot = runner.snapshot();
        let failed = snapshot
            .iter()
            .filter(|view| matches!(view.state, FileState::Failed { .. }))
            .count();
        let done = snapshot
            .iter()
            .filter(|view| matches!(view.state, FileState::Done { .. }))
            .count();
        assert_eq!(failed, 1, "the dead lane's task failed: {snapshot:?}");
        assert_eq!(done, 1, "the other lane's file moved: {snapshot:?}");
        assert!(
            runner.notes.iter().any(|note| note.contains("lane")),
            "the failure is said out loud: {:?}",
            runner.notes
        );
    }
}

#[cfg(test)]
mod direction_tests {
    //! The **crossing** between the runner's direction and the journal's.
    //!
    //! Two enums, two crates, and one function each way: the journal's variants
    //! say where the bytes **end** (`ToServer`/`ToLocal`), and the runner's
    //! `Direction` keeps the ordinary `Upload`/`Download` words the command line
    //! prints. The test is here rather than in an integration file because the
    //! two functions are private — the mapping is not a second API, it is the
    //! one place the two vocabularies meet.

    use super::{direction_of, journal_direction, Direction};
    use emuterra_transfer::journal::TransferDirection;

    #[test]
    fn the_crossing_names_the_destination_in_both_vocabularies() {
        assert_eq!(
            journal_direction(Direction::Upload),
            TransferDirection::ToServer,
            "the runner's upload reads here and writes on the server"
        );
        assert_eq!(
            journal_direction(Direction::Download),
            TransferDirection::ToLocal,
            "the runner's download reads on the server and writes here"
        );
        for direction in [Direction::Upload, Direction::Download] {
            assert_eq!(
                direction_of(journal_direction(direction)),
                direction,
                "the crossing has to round-trip, or a resume moves the file the wrong way"
            );
        }
    }
}

#[cfg(test)]
mod lane_panic_tests {
    use super::{guarded_perform, Event, TaskId};

    #[test]
    fn a_panicking_lane_job_answers_with_a_failure() {
        let events = guarded_perform(TaskId(7), || panic!("backend bug"));
        assert!(
            matches!(events.as_slice(), [Event::Failed { task, .. }] if *task == TaskId(7)),
            "the panic becomes a Failed event so the runner's count drops"
        );
    }
}
