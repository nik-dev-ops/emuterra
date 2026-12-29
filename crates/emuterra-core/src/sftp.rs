//! The SFTP browser's transport: the channel it rides, the pool of channels and the pool of extra
//! transports.
//!
//! ## Why this is in `emuterra-core` and not in `emuterra-sshfs`
//!
//! Because `emuterra-sshfs` **does not know SSH**: it takes a byte stream and speaks the protocol
//! over it. The **channel** is SSH, so it is opened here, in the crate that already owns the
//! connect orchestration — and the stream is handed over as a plain `AsyncRead + AsyncWrite`.
//!
//! ## The three levels, and where each one lives
//!
//! | Level | What it is | Where |
//! |---|---|---|
//! | — | pipelining **inside** one stream | `emuterra-sshfs`'s client (`transfer.pipeline_depth`) |
//! | — | up to `transfer.max_channels` channels on **one** connection | [`ChannelPool`] |
//! | — | up to `transfer.max_ssh_connections` **extra** connections | [`TransportPool`] |
//!
//! ## The one rule that ties them together
//!
//! **The browser rides the terminal's connection**: a shell and an SFTP channel are served by
//! **one** authentication, and an extra transport asks the person for the password **only** if the
//! session cache is empty. A browser that authenticated again for every channel would ask the
//! person for the password again for every channel, and a person asked three times for one host is
//! a person who will type it wrong.
//!
//! ## What the pools report
//!
//! A pool that cannot give what it was asked for **says why**: the notes are
//! the sentences a status strip shows, and the refusal is the reason the server
//! gave. A pool that failed silently would leave the window saying "listing…"
//! for ever.

use std::sync::Arc;

use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::sync_session::SyncSession;
use emuterra_sshcore::HostKeyVerifier;
pub use emuterra_sshfs::CopyWay;
use emuterra_sshfs::{ClientConfig, SftpClient, SftpError};

mod remove_tree;
pub use remove_tree::{
    remove_moved, remove_tree, Copied, MoveLeft, RemoveFailure, RemoveReport, RemoveStep,
};

use crate::connect::{connect_exec, ConnectError, ConnectOptions};
use crate::password::PasswordSourceFactory;

/// The client's own configuration — the schema's `transfer.*` keys, read by
/// the SFTP crate.
///
/// ## Why it is **re-exported** and not re-declared
///
/// The window must not depend on `emuterra-sshfs` (it is a crate below the
/// core and the closure is measured), and a **second** configuration type
/// would be a second answer to "how big may a request be". So the type is
/// named here once and the window uses this name.
pub use emuterra_sshfs::ClientConfig as SftpClientConfig;

/// The **named** timeout windows — which one ran out.
///
/// Re-exported for the same reason as the configuration: the window must not
/// depend on `emuterra-sshfs`, and the fault it shows has to name the window
/// that fired.
pub use emuterra_sshfs::TimeoutKind;

/// The **named** fault of a listing.
///
/// ## Why the timeout is a **kind** and not a sentence
///
/// *"The window says 'the server stopped answering' instead of 'listing…' for
/// ever"*. The sentence is the same for the idle window and the stall window,
/// and it is **not** the sentence for the connect window — a server that never
/// answered the handshake is a different fact from a server that answered and
/// then went quiet.
///
/// So the fault carries the **kind** (which window ran out) and the sentence
/// is derived from it in **one** place — [`SftpFault::sentence`]. A window
/// that read the English of a message would have to parse it to know what to
/// do next, and the retry policy has to be able to act on the fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpFault {
    /// The server stopped answering — the window that ran out is named.
    Timeout(TimeoutKind),
    /// The server refused the request, in its own words.
    Refused(String),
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
    /// Anything else — the stream failed, the codec failed, the answer was not
    /// the kind this operation expects.
    Other(String),
}

impl SftpFault {
    /// The sentence a pane shows.
    ///
    /// The **idle** and **stall** windows are the same sentence — *"the server
    /// stopped answering"* — because a person cannot act on which of the two
    /// windows fired, and the connect window is a different sentence because
    /// the fact is different: the server never spoke SFTP at all.
    pub fn sentence(&self) -> String {
        match self {
            SftpFault::Timeout(TimeoutKind::Connect) => {
                "the server did not answer the SFTP handshake".to_string()
            }
            SftpFault::Timeout(_) => "the server stopped answering".to_string(),
            SftpFault::Refused(detail) => format!("the server refused the listing: {detail}"),
            SftpFault::NotSftp { sample } => not_sftp_sentence(sample),
            SftpFault::Other(detail) => detail.clone(),
        }
    }

    /// The sentence for a fault of an operation that is **not** a listing
    /// (remove, rename, mkdir, chmod): the same facts as [`sentence`], and
    /// never the word "listing" for a refusal of something else.
    ///
    /// [`sentence`]: SftpFault::sentence
    pub fn request_sentence(&self) -> String {
        match self {
            SftpFault::Refused(detail) => format!("the server refused the request: {detail}"),
            other => other.sentence(),
        }
    }

    /// The catalogue's **row** for this fault, when the fault has one.
    ///
    /// The core does not read the catalogue: it **names** the row and the
    /// data, and the front end that speaks the language reads the row (the
    /// window through `emuterra_session`, the command line through its own
    /// `i18n`). A fault that names no row keeps its own sentence.
    pub fn row(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        match self {
            SftpFault::NotSftp { sample } => Some((NOT_SFTP_ROW, vec![("sample", sample.clone())])),
            _ => None,
        }
    }

    /// Whether this fault is a **timeout** — the answer the retry policy
    /// needs, and the one a caller asks before it retries.
    pub fn is_timeout(&self) -> bool {
        matches!(self, SftpFault::Timeout(_))
    }
}

/// The catalogue's row for a server that answered with text instead of SFTP.
///
/// One row for the window and for the command line: the sentence is the
/// same fact said in two places, and two rows would be two spellings.
pub const NOT_SFTP_ROW: &str = "sftp-fault.not-sftp";

/// The **English** sentence for a server that answered with text.
///
/// The catalogue's row says it in the person's language; this is the
/// sentence a tool reads — a log, a test, a crash report.
fn not_sftp_sentence(sample: &str) -> String {
    format!(
        "The server answered the file browser with text instead of SFTP — usually a \
         ForceCommand or a login script that prints something. The server sent: “{sample}”."
    )
}

/// What a remote entry **is**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteEntryKind {
    /// A directory.
    Directory,
    /// An ordinary file.
    File,
    /// A symbolic link.
    Symlink,
    /// Something else — a socket, a device, a FIFO.
    Other,
}

/// One entry of a remote listing, in the shape the window's pane wants it.
///
/// ## Why this and not the protocol's own `NameEntry`
///
/// The protocol's entry carries **bytes** for the name, and the window's pane
/// model carries a `String`. The conversion happens **here**, once, and a
/// name that is not valid UTF-8 is **escaped** (`caf\xFF-1.log`) — the same
/// spelling the shell's `sftp` command uses, because two spellings of the
/// same name are two names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    /// The name, escaped when it is not valid UTF-8.
    pub name: String,
    /// What it is.
    pub kind: RemoteEntryKind,
    /// Its size in bytes; `0` when the server did not send one.
    pub size: u64,
    /// Its modification time, in seconds since the epoch.
    pub modified: Option<i64>,
    /// The owner's numeric id, when the server sent one.
    pub uid: Option<u32>,
    /// The group's numeric id, when the server sent one.
    pub gid: Option<u32>,
    /// The **permissions** of the entry — the whole mode, the type bits
    /// included, when the server sent them.
    ///
    /// `None` for a listing whose server sent no permissions, and for the
    /// **links**: a link's own mode is not the mode of its target.
    ///
    /// The window's permission editor needs it, and a listing that did not
    /// carry it would have to ask the server again for every row — one round
    /// trip per row for one panel.
    pub permissions: Option<u32>,
    /// The **target** of a symbolic link.
    ///
    /// `None` for everything else, and for a link whose target the server
    /// would not answer.
    pub target: Option<String>,
}

/// A listing, and whether it was **cut**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteListing {
    /// The children, in the order the server sent them.
    pub entries: Vec<RemoteEntry>,
    /// Whether the listing was cut at `transfer.file_list_limit`.
    ///
    /// A listing that says it was cut is not a lie about the directory — it is
    /// a lie about how much of it was read, and it says so.
    pub truncated: bool,
}

/// Something that can list a remote directory.
///
/// ## Why it is a **trait**
///
/// Because the pane's worker must be testable **without a network**: the slow
/// listing, the server that stops answering and the listing that was cut are
/// three facts about a server, and a test that needed a real server for them
/// would be a test that needed a server to exist. The trait is the seam, and
/// the SFTP implementation of it is [`SftpDirectoryLister`].
pub trait DirectoryLister: Send {
    /// List the directory at `path`.
    ///
    /// The path is the server's own: `/srv/log`, and never a local path.
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault>;
}

/// The browser's **remote side**: the listing **and** the file operations.
///
/// ## Why the operations are in the same trait
///
/// Because the window's file-operation panels and the command line's `sftp`
/// commands must perform **the same** operation on the server — one operation,
/// the window and the command line. A trait that only listed would make the panels ask for a
/// second connection, and a second connection is a second authentication.
///
/// The operations are the **client's** own — `mkdir`, `rename`, `remove`,
/// `setstat` and `stat` — the same ones `emt sftp mkdir|mv|rm|chmod|stat`
/// calls through the transfer runner.
pub trait RemoteFiles: DirectoryLister {
    /// A thread-safe signal that cancels requests already in flight, when
    /// this remote side supports it. The Files worker calls it before
    /// detaching during shutdown.
    fn cancellation_handle(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        None
    }

    /// Makes a directory on the server.
    fn mkdir(&mut self, path: &str) -> Result<(), SftpFault>;

    /// Makes an **empty file** on the server, refusing when the name is taken
    /// (the browser's *New file*; `emt sftp touch`).
    ///
    /// The default refuses, for a remote side that cannot write a file.
    fn create_file(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "this remote side cannot create a file".to_string(),
        ))
    }

    /// Moves a file or a directory on the server.
    ///
    /// The **overwriting** rename when the server offers it (`posix-rename`),
    /// and the v3 rename otherwise — and the v3 rename **refuses** a target
    /// that is already there.
    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault>;

    /// Removes a file (**`is_directory` false**) or a directory (**true**).
    fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault>;

    /// Sets the **permissions** of a file on the server — the `chmod` of the
    /// command line.
    ///
    /// `permissions` is the **whole** mode: the type bits are carried over
    /// from the file's own mode, and only the permission bits change.
    fn set_permissions(&mut self, path: &str, permissions: u32) -> Result<(), SftpFault>;

    /// The attributes of a file on the server.
    fn stat(&mut self, path: &str) -> Result<RemoteEntry, SftpFault>;

    /// Copies one **file** to another path on the same server, and says
    /// which way: on the server (`copy-data`) or through this machine.
    ///
    /// The window's *Duplicate* and the command line's `sftp cp` of a file
    /// are this one operation. The default refuses, for a remote side that
    /// has no connection of its own to copy over.
    fn copy_file(&mut self, _src: &str, _dst: &str) -> Result<CopyWay, SftpFault> {
        Err(SftpFault::Other(
            "this remote side cannot copy a file".to_string(),
        ))
    }
}

/// A **boxed** remote side — the trait object the worker takes.
///
/// Its own alias and not a bare `Box<dyn RemoteFiles>` at every call site:
/// the type is long, and a spelling that is written out five times is five
/// chances to spell it differently.
pub type BoxedLister = Box<dyn RemoteFiles>;

impl DirectoryLister for BoxedLister {
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
        (**self).list(path)
    }
}

impl RemoteFiles for BoxedLister {
    fn cancellation_handle(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        (**self).cancellation_handle()
    }

    fn mkdir(&mut self, path: &str) -> Result<(), SftpFault> {
        (**self).mkdir(path)
    }

    fn create_file(&mut self, path: &str) -> Result<(), SftpFault> {
        (**self).create_file(path)
    }

    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault> {
        (**self).rename(old, new)
    }

    fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault> {
        (**self).remove(path, is_directory)
    }

    fn set_permissions(&mut self, path: &str, permissions: u32) -> Result<(), SftpFault> {
        (**self).set_permissions(path, permissions)
    }

    fn stat(&mut self, path: &str) -> Result<RemoteEntry, SftpFault> {
        (**self).stat(path)
    }

    fn copy_file(&mut self, src: &str, dst: &str) -> Result<CopyWay, SftpFault> {
        (**self).copy_file(src, dst)
    }
}

/// The **SFTP** implementation of [`DirectoryLister`] and [`RemoteFiles`].
///
/// ## The runtime it owns
///
/// The client's reader is a task, and a task needs a runtime — so this owns
/// **one** and drives it: every call is a `block_on` on that runtime, and the
/// reader makes progress while the call is waiting for the answer. The runtime
/// is **current-thread** on purpose: the worker that owns this is a thread of
/// its own, and a second thread inside it would be a thread nobody waits for.
///
/// ## Why it is **generic** over the stream
///
/// Because the crate's own tests talk to the in-process SFTP server over a
/// `tokio::io::duplex` stream, and the product talks to it over the SSH
/// channel — and the operations must be **the same code** in both, or the
/// test would prove something the product does not do.
pub struct SftpDirectoryLister<C = SftpSession> {
    /// The client, on the channel the terminal's own connection opened.
    client: SftpClient<C>,
    /// The runtime the client's reader task lives on.
    runtime: std::sync::Arc<tokio::runtime::Runtime>,
}

impl<C> SftpDirectoryLister<C> {
    /// The remote side over a client that is **already** started.
    ///
    /// The client and the runtime are a **pair**: the client's reader task
    /// lives on the runtime, and a runtime that is not the one the reader was
    /// started on would never answer.
    pub fn new(client: SftpClient<C>, runtime: tokio::runtime::Runtime) -> SftpDirectoryLister<C> {
        SftpDirectoryLister {
            client,
            runtime: std::sync::Arc::new(runtime),
        }
    }

    /// The remote side over a client and a runtime **somebody else owns** —
    /// the command line's session, whose transfer runner holds both.
    ///
    /// The same pairing rule as [`SftpDirectoryLister::new`]: the runtime is
    /// the one the client's reader was started on.
    pub fn with_shared_runtime(
        client: SftpClient<C>,
        runtime: std::sync::Arc<tokio::runtime::Runtime>,
    ) -> SftpDirectoryLister<C> {
        SftpDirectoryLister { client, runtime }
    }
}

impl<C> std::fmt::Debug for SftpDirectoryLister<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SftpDirectoryLister")
            .finish_non_exhaustive()
    }
}

/// The stream a client of this type may ride.
pub trait SftpStream:
    tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static
{
}

impl<T> SftpStream for T where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static
{
}

impl<C: SftpStream> DirectoryLister for SftpDirectoryLister<C> {
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        let listing = self
            .runtime
            .block_on(self.client.listdir_cut(&remote))
            .map_err(fault_of)?;
        let mut entries = Vec::with_capacity(listing.entries.len());
        for entry in listing.entries {
            // The **raw** bytes are what the server knows the entry by, and
            // the path of a link is built from them — the escaped name is
            // for a person to read.
            let raw = entry.name.as_bytes().to_vec();
            let name = escape_name(&raw);
            let permissions = entry.attrs.permissions.unwrap_or(0);
            let kind = kind_of(permissions);
            let target = if kind == RemoteEntryKind::Symlink {
                let link = emuterra_sshfs::RemotePath::new(link_path(path, &raw));
                self.runtime
                    .block_on(self.client.readlink(&link))
                    .ok()
                    .map(|target| escape_name(target.as_bytes()))
            } else {
                None
            };
            entries.push(RemoteEntry {
                name,
                kind,
                size: entry.attrs.size.unwrap_or(0),
                modified: entry.attrs.mtime.map(i64::from),
                uid: entry.attrs.uid,
                gid: entry.attrs.gid,
                permissions: entry.attrs.permissions,
                target,
            });
        }
        Ok(RemoteListing {
            entries,
            truncated: listing.truncated,
        })
    }
}

impl<C: SftpStream> RemoteFiles for SftpDirectoryLister<C> {
    fn cancellation_handle(&self) -> Option<std::sync::Arc<dyn Fn() + Send + Sync>> {
        let client = self.client.clone();
        Some(std::sync::Arc::new(move || client.cancel_pending()))
    }

    /// Makes a directory — the `mkdir` of the command line.
    fn mkdir(&mut self, path: &str) -> Result<(), SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        self.runtime
            .block_on(self.client.mkdir(&remote, &emuterra_sshfs::Attrs::empty()))
            .map_err(fault_of)
    }

    /// Makes an empty file: `CREAT | EXCL | WRITE`, then close — a name that
    /// is taken is refused by the server, never truncated.
    fn create_file(&mut self, path: &str) -> Result<(), SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        let flags = emuterra_sshfs::OpenFlags::new(
            emuterra_sshfs::OpenFlags::WRITE
                | emuterra_sshfs::OpenFlags::CREAT
                | emuterra_sshfs::OpenFlags::EXCL,
        );
        self.runtime
            .block_on(async {
                let handle = self
                    .client
                    .open(&remote, flags, &emuterra_sshfs::Attrs::empty())
                    .await?;
                self.client.close(&handle).await
            })
            .map_err(fault_of)
    }

    /// Moves a file or a directory — the `mv` of the command line.
    ///
    /// The **overwriting** rename when the server offers it, and the v3
    /// rename otherwise: the same rule the transfer runner's
    /// `rename_remote` follows, so the window and the command line cannot
    /// disagree about what a move to an existing name does.
    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault> {
        let from = emuterra_sshfs::RemotePath::new(old.as_bytes().to_vec());
        let to = emuterra_sshfs::RemotePath::new(new.as_bytes().to_vec());
        if self.client.server().supports("posix-rename@openssh.com") {
            return self
                .runtime
                .block_on(self.client.posix_rename(&from, &to))
                .map_err(fault_of);
        }
        self.runtime
            .block_on(self.client.rename(&from, &to))
            .map_err(fault_of)
    }

    /// Removes a file or a directory — the `rm` and the `rmdir` of the
    /// command line.
    fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        if is_directory {
            return self
                .runtime
                .block_on(self.client.rmdir(&remote))
                .map_err(fault_of);
        }
        self.runtime
            .block_on(self.client.remove(&remote))
            .map_err(fault_of)
    }

    /// Sets the permissions — the `chmod` of the command line.
    ///
    /// The **type** bits are carried over from the file's own mode: a
    /// `chmod` changes the permissions and not the kind of the thing, and a
    /// server that was sent a mode without the type bits would see a file
    /// where there was a directory.
    fn set_permissions(&mut self, path: &str, permissions: u32) -> Result<(), SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        let current = self
            .runtime
            .block_on(self.client.stat(&remote))
            .map_err(fault_of)?;
        let type_bits = current.permissions.unwrap_or(0) & 0o170_000;
        let mut wanted = emuterra_sshfs::Attrs::empty();
        wanted.permissions = Some(type_bits | (permissions & 0o7777));
        self.runtime
            .block_on(self.client.setstat(&remote, &wanted))
            .map_err(fault_of)
    }

    /// Copies a file on the server — `copy-data` when advertised, the bytes
    /// through the client otherwise (one rule, `copy_remote_file`).
    fn copy_file(&mut self, src: &str, dst: &str) -> Result<CopyWay, SftpFault> {
        let from = emuterra_sshfs::RemotePath::new(src.as_bytes().to_vec());
        let to = emuterra_sshfs::RemotePath::new(dst.as_bytes().to_vec());
        self.runtime
            .block_on(emuterra_sshfs::copy_remote_file(&self.client, &from, &to))
            .map_err(fault_of)
    }

    /// The attributes of a file — the `stat` of the command line.
    fn stat(&mut self, path: &str) -> Result<RemoteEntry, SftpFault> {
        let remote = emuterra_sshfs::RemotePath::new(path.as_bytes().to_vec());
        let attributes = self
            .runtime
            .block_on(self.client.stat(&remote))
            .map_err(fault_of)?;
        let permissions = attributes.permissions.unwrap_or(0);
        Ok(RemoteEntry {
            name: escape_name(name_of(path).as_bytes()),
            kind: kind_of(permissions),
            size: attributes.size.unwrap_or(0),
            modified: attributes.mtime.map(i64::from),
            uid: attributes.uid,
            gid: attributes.gid,
            permissions: attributes.permissions,
            target: None,
        })
    }
}

/// Opens the **lister** of a session's remote side.
///
/// ## One authentication
///
/// The channel is opened on the session's **own connection**, so the browser
/// never asks the person for the password a second time.
///
/// ## It blocks
///
/// The channel is opened through [`open_sftp_stream`], which waits for the
/// driver on a runtime of its own — so this must be called from a thread that
/// is **not** the event loop's. The worker thread is exactly that.
pub fn open_sftp_lister(
    session: &SyncSession,
    settings: &Settings,
) -> Result<BoxedLister, SftpOpenError> {
    let stream = open_sftp_stream(session, settings)?;
    lister_from_stream(stream, ClientConfig::from_settings(settings))
}

/// The lister of a channel that is **already open**.
///
/// ## Why the two doors
///
/// [`open_sftp_lister`] opens the channel and the client in one step, and it
/// **blocks** — the channel is opened through the session's driver, and a
/// driver that is not answering is a driver nobody waits for on the event
/// loop. The window therefore opens the channel on the **connect** thread and
/// hands the stream over here, where the client is built and the worker
/// takes it.
pub fn lister_from_stream(
    stream: emuterra_sshcore::ChannelStream,
    config: SftpClientConfig,
) -> Result<BoxedLister, SftpOpenError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            SftpOpenError::Channel(format!("no runtime for the SFTP client: {error}"))
        })?;
    let (client, _server) = runtime
        .block_on(SftpClient::start(stream, config))
        .map_err(SftpOpenError::Protocol)?;
    Ok(Box::new(SftpDirectoryLister::new(client, runtime)))
}

/// The fault of a client's error — the **named** kind where there is one.
///
/// The refusal keeps the server's **code** and message: the code is the
/// protocol's (`SSH_FX_NO_SUCH_FILE`) and the message is the server's, and the
/// pane's sentence names both. *"expected HANDLE, got STATUS"* named neither.
fn fault_of(error: SftpError) -> SftpFault {
    fault_of_ref(&error)
}

/// The fault of a client's error — **by reference**, the front ends' door.
///
/// The private [`fault_of`] takes the error by value; this one takes it by
/// reference, so a front end can ask about an error it still holds — and
/// name the row the fault has.
pub fn fault_of_ref(error: &SftpError) -> SftpFault {
    match error {
        SftpError::Timeout { kind, .. } => SftpFault::Timeout(*kind),
        SftpError::Status { code, message } => {
            let code = format!("{} ({})", code.protocol_name(), code.to_u32());
            SftpFault::Refused(if message.is_empty() {
                code
            } else {
                format!("{code}: {message}")
            })
        }
        SftpError::NotSftp { sample } => SftpFault::NotSftp {
            sample: sample.clone(),
        },
        other => SftpFault::Other(other.to_string()),
    }
}

/// The path of a child of a directory.
///
/// The **server's** separator is `/`, and the root is `/` — so the join is
/// `/srv/log` + `/` + `file`, and never `/srv/logfile`.
fn link_path(directory: &str, name: &[u8]) -> Vec<u8> {
    let mut path = Vec::with_capacity(directory.len() + 1 + name.len());
    path.extend_from_slice(directory.trim_end_matches('/').as_bytes());
    path.push(b'/');
    path.extend_from_slice(name);
    path
}

/// The name of a path's **last** component.
///
/// `/srv/log` is `log`, and `/` has no name of its own — the root's name is
/// the root.
fn name_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_string();
    }
    match trimmed.rfind('/') {
        Some(index) => trimmed[index + 1..].to_string(),
        None => trimmed.to_string(),
    }
}

/// The kind of an entry, from the permission bits.
///
/// The bits are the **protocol's**: `S_IFMT` masks the type out of the mode,
/// and the three kinds the browser draws are the three the protocol names.
fn kind_of(permissions: u32) -> RemoteEntryKind {
    const S_IFMT: u32 = 0o170000;
    const S_IFDIR: u32 = 0o040000;
    const S_IFLNK: u32 = 0o120000;
    match permissions & S_IFMT {
        S_IFDIR => RemoteEntryKind::Directory,
        S_IFLNK => RemoteEntryKind::Symlink,
        _ if permissions & S_IFMT == 0o100000 => RemoteEntryKind::File,
        _ => RemoteEntryKind::Other,
    }
}

/// A name that is **not** valid UTF-8, escaped.
///
/// The spelling is the shell's own: `caf\xFF-1.log`. A name printed as
/// `U+FFFD` would show two different names as the same text.
fn escape_name(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => {
            let mut out = String::with_capacity(bytes.len());
            for byte in bytes {
                match byte {
                    0x20..=0x7e => out.push(char::from(*byte)),
                    other => out.push_str(&format!("\\x{other:02X}")),
                }
            }
            out
        }
    }
}

/// The SFTP client of this program.
///
/// The stream it runs over is the one this crate opened on the SSH channel, so
/// the type is named here once and every caller uses it.
pub type SftpSession = SftpClient<emuterra_sshcore::ChannelStream>;

/// Why an SFTP session could not be opened.
///
/// The three are kept apart because they are three different facts and they
/// send a reader to three different places: a **channel** that the server
/// refused, a **protocol** the server did not speak, and a **connection**
/// that failed before any of it.
#[derive(Debug)]
pub enum SftpOpenError {
    /// The channel could not be opened, or the server refused the subsystem.
    Channel(String),
    /// The server answered the `sftp` **subsystem** request with
    /// `SSH_MSG_CHANNEL_FAILURE`. The one error `sftp.mode = auto` answers
    /// with SCP; every other error is not a reason to change protocol.
    SubsystemRefused(String),
    /// The server did not speak SFTP.
    Protocol(SftpError),
    /// The connection itself failed.
    Connection(ConnectError),
}

impl std::fmt::Display for SftpOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SftpOpenError::Channel(detail) => {
                write!(f, "the SFTP channel could not be opened: {detail}")
            }
            SftpOpenError::SubsystemRefused(detail) => {
                write!(f, "the server refused the SFTP subsystem: {detail}")
            }
            SftpOpenError::Protocol(error) => {
                write!(f, "the server did not speak SFTP: {error}")
            }
            SftpOpenError::Connection(error) => {
                write!(f, "the connection could not be opened: {error}")
            }
        }
    }
}

impl std::error::Error for SftpOpenError {}

impl SftpOpenError {
    /// The open error of a failed channel open: a refused subsystem keeps its
    /// own variant, every other failure is a channel error.
    fn from_channel(error: emuterra_sshcore::SshError) -> Self {
        match error {
            emuterra_sshcore::SshError::SubsystemRefused { .. } => {
                SftpOpenError::SubsystemRefused(error.to_string())
            }
            other => SftpOpenError::Channel(other.to_string()),
        }
    }

    /// Whether this is the refusal of the subsystem and nothing else.
    pub fn is_subsystem_refused(&self) -> bool {
        matches!(self, SftpOpenError::SubsystemRefused(_))
    }

    /// The catalogue's **row** for this error, when the error has one.
    ///
    /// A server that answered with text instead of SFTP has a row: the
    /// sentence that names the `ForceCommand` and shows what the server
    /// sent. Every other open error keeps its own sentence.
    pub fn row(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        match self {
            SftpOpenError::Protocol(error) => fault_of_ref(error).row(),
            _ => None,
        }
    }
}

/// Opens an SFTP client on the session's **own connection**.
///
/// ## The two ways the server is asked
///
/// The **subsystem** (`sftp`) and — under `ssh.sftp_subsystem = false` — the
/// program `sftp-server` through `exec`. Both ride the same connection, so
/// neither of them authenticates again.
///
/// ## The caller needs a runtime
///
/// The SFTP client's reader is a task, and a task needs a runtime: this
/// function must be called from inside one. The stream itself belongs to the
/// session's own runtime, and may be read and written from another one — the
/// bytes travel through the connection's task.
pub async fn open_sftp(
    session: &SyncSession,
    settings: &Settings,
) -> Result<SftpSession, SftpOpenError> {
    let subsystem = settings.bool_or_default("ssh.sftp_subsystem");
    let stream = session
        .open_sftp(subsystem)
        .await
        .map_err(SftpOpenError::from_channel)?;
    let config = ClientConfig::from_settings(settings);
    let (client, _server) = SftpClient::start(stream, config)
        .await
        .map_err(SftpOpenError::Protocol)?;
    Ok(client)
}

/// Opens the **stream** of an SFTP channel on the session's own connection.
///
/// ## Why the stream and not the client
///
/// [`open_sftp`] hands back a **started** client — the handshake is done.
/// The transfer runner needs the other half: the **stream**, because the
/// backend (`emuterra-sshfs`) starts the client itself, on the runtime it
/// owns. Two clients, two handshakes, two readers — and the second one would
/// be a second answer to "which channel is this transfer on".
///
/// ## The runtime
///
/// The session's driver lives on the runtime that opened the connection, and
/// this function waits for the channel on a runtime of its own: the call is
/// made from a thread that is not the driver's, and a thread that is not the
/// driver's cannot use the driver's runtime.
pub fn open_sftp_stream(
    session: &SyncSession,
    settings: &Settings,
) -> Result<emuterra_sshcore::ChannelStream, SftpOpenError> {
    let subsystem = settings.bool_or_default("ssh.sftp_subsystem");
    open_sftp_stream_with(session, subsystem)
}

/// The same, with the switch **given** rather than read.
///
/// ## Why there are two doors
///
/// Because the window owns no settings: the binary reads the switch and hands
/// it over, and a caller that had to carry the whole schema to open a channel
/// would be carrying a file it does not need.
pub fn open_sftp_stream_with(
    session: &SyncSession,
    subsystem: bool,
) -> Result<emuterra_sshcore::ChannelStream, SftpOpenError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            SftpOpenError::Channel(format!("no runtime for the SFTP channel: {error}"))
        })?;
    runtime
        .block_on(session.open_sftp(subsystem))
        .map_err(SftpOpenError::from_channel)
}

/// The same, through a **channel handle**.
///
/// ## Why the handle and not the session
///
/// Because the session reads and writes the **shell's** bytes, and a second
/// reader of the same queue would take them away from the terminal. The
/// handle opens a channel and reads nothing — and it may travel to a **worker
/// thread**, because opening a channel waits for the driver and the event loop
/// must never wait for a driver.
pub fn open_sftp_stream_over(
    channels: &emuterra_sshcore::sync_session::SessionChannels,
    subsystem: bool,
) -> Result<emuterra_sshcore::ChannelStream, SftpOpenError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            SftpOpenError::Channel(format!("no runtime for the SFTP channel: {error}"))
        })?;
    runtime
        .block_on(channels.open_sftp(subsystem))
        .map_err(SftpOpenError::from_channel)
}

/// The pool of **channels** on one connection.
///
/// ## The refusal, and what it does to the pool
///
/// A server may refuse a channel — `MaxSessions` is the ordinary reason. The
/// pool then **shrinks** to the number of channels that do work and **says
/// why**: the note is the sentence a status strip shows, and the refusal is
/// the reason the server gave. A pool that kept asking would ask a server
/// that has already said no.
pub struct ChannelPool {
    session: Arc<SyncSession>,
    /// How many channels may be open at the same time.
    ceiling: usize,
    /// How many are open now.
    live: usize,
    /// The reason the server refused, when it did.
    refusal: Option<String>,
    /// The sentences a caller may show.
    notes: Vec<String>,
}

impl std::fmt::Debug for ChannelPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelPool")
            .field("ceiling", &self.ceiling)
            .field("live", &self.live)
            .field("refused", &self.refusal.is_some())
            .finish()
    }
}

impl ChannelPool {
    /// The pool over `session`, with the ceiling the settings name.
    ///
    /// `transfer.max_channels` is the **first** reader of that key.
    pub fn new(session: Arc<SyncSession>, settings: &Settings) -> Self {
        // The value is read through the schema, and a number that does not fit
        // in a `usize` is not a number of channels.
        let ceiling =
            usize::try_from(settings.int_or_default("transfer.max_channels").max(1)).unwrap_or(1);
        Self {
            session,
            ceiling,
            live: 0,
            refusal: None,
            notes: Vec::new(),
        }
    }

    /// How many channels may be open at the same time.
    pub fn ceiling(&self) -> usize {
        self.ceiling
    }

    /// How many are open now.
    pub fn live(&self) -> usize {
        self.live
    }

    /// The reason the server refused a channel, when it did.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// The sentences a caller may show.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Opens one more channel and hands back its SFTP client.
    ///
    /// A refusal **shrinks** the pool and is recorded: the ceiling becomes the
    /// number of channels that do work, and the note says why.
    pub async fn acquire(&mut self, settings: &Settings) -> Result<SftpSession, SftpOpenError> {
        if let Some(refusal) = &self.refusal {
            return Err(SftpOpenError::Channel(format!(
                "the server refused another channel: {refusal}"
            )));
        }
        if self.live >= self.ceiling {
            return Err(SftpOpenError::Channel(format!(
                "the channel pool is full: {} of {} channels are in use",
                self.live, self.ceiling
            )));
        }
        match open_sftp(&self.session, settings).await {
            Ok(client) => {
                self.live += 1;
                Ok(client)
            }
            Err(error) => {
                let reason = error.to_string();
                // Shrink to what works: the channels that are open are the ones
                // the server takes.
                self.ceiling = self.live;
                self.refusal = Some(reason.clone());
                self.notes.push(format!(
                    "the server refused another channel ({reason}); the pool is limited to {} channel(s)",
                    self.ceiling
                ));
                Err(error)
            }
        }
    }
}

/// The pool of **extra transports**.
///
/// ## What an extra transport is
///
/// A **second connection** to the same host, opened through the same
/// resolution, the same host-key verifier and the same session cache. It is
/// not a second *channel*: L2 already has those.
///
/// ## The budget
///
/// Two numbers bound it, and the **smaller** one wins: `transfer.max_ssh_connections`
/// says how many extra transports this program may open, and
/// `transfer.multiconn.server_budget` says how many **per host** the server
/// may be asked for. A program that opened eight connections to one host
/// because the setting allowed eight would be a program the server had to
/// refuse.
///
/// ## The password
///
/// The extra transport asks for the password **only** if the session cache is
/// empty — that is what the factory is for, and the reason it exists at all.
pub struct TransportPool {
    resolved: ResolvedHost,
    host_key: Arc<dyn HostKeyVerifier>,
    passwords: Arc<dyn PasswordSourceFactory>,
    /// How many extra transports may be open at the same time.
    ceiling: usize,
    /// How many are open now.
    live: usize,
    /// The reason the last one failed, when it did.
    refusal: Option<String>,
    /// The sentences a caller may show.
    notes: Vec<String>,
}

impl std::fmt::Debug for TransportPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransportPool")
            .field("ceiling", &self.ceiling)
            .field("live", &self.live)
            .field("refused", &self.refusal.is_some())
            .finish()
    }
}

impl TransportPool {
    /// The pool for one host, with the ceiling the settings name.
    ///
    /// `transfer.max_ssh_connections` and `transfer.multiconn.server_budget`
    /// are the **first** readers of those two keys.
    pub fn new(
        resolved: ResolvedHost,
        host_key: Arc<dyn HostKeyVerifier>,
        passwords: Arc<dyn PasswordSourceFactory>,
        settings: &Settings,
    ) -> Self {
        let connections = usize::try_from(
            settings
                .int_or_default("transfer.max_ssh_connections")
                .max(0),
        )
        .unwrap_or(0);
        let budget = usize::try_from(
            settings
                .int_or_default("transfer.multiconn.server_budget")
                .max(0),
        )
        .unwrap_or(0);
        Self {
            resolved,
            host_key,
            passwords,
            ceiling: connections.min(budget),
            live: 0,
            refusal: None,
            notes: Vec::new(),
        }
    }

    /// How many extra transports may be open at the same time.
    pub fn ceiling(&self) -> usize {
        self.ceiling
    }

    /// How many are open now.
    pub fn live(&self) -> usize {
        self.live
    }

    /// The reason the last transport failed, when it did.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// The sentences a caller may show.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Opens one more transport and hands back its SFTP client.
    ///
    /// ## The connection is opened on a **blocking** thread
    ///
    /// Because `connect_exec` is synchronous — it opens the connection on a
    /// thread of its own and waits for it — and this function is `async`: a
    /// blocking call inside an `async` function would stall the runtime it
    /// runs on, and the runtime is the window's.
    ///
    /// ## The passphrase and the agent
    ///
    /// An extra transport opens with the **default** options: it does not ask
    /// for a passphrase of an encrypted key and it does not forward the agent.
    /// Both are decisions about a *new* connection to a host, and both belong
    /// to the person who opened the session — not to a file transfer that
    /// happens to need a second socket.
    pub async fn acquire(&mut self, settings: &Settings) -> Result<SftpSession, SftpOpenError> {
        if self.live >= self.ceiling {
            return Err(SftpOpenError::Channel(format!(
                "the transport pool is full: {} of {} extra transports are in use",
                self.live, self.ceiling
            )));
        }
        let (source, outcome) = self.passwords.password_source();
        let resolved = self.resolved.clone();
        let host_key = Arc::clone(&self.host_key);
        let opened = tokio::task::spawn_blocking(move || {
            connect_exec(&resolved, source, host_key, None, ConnectOptions::default())
        })
        .await
        .map_err(|error| {
            SftpOpenError::Channel(format!(
                "the transport's thread could not be waited for: {error}"
            ))
        });
        let session = match opened {
            Ok(Ok(session)) => session,
            Ok(Err(error)) => {
                // The connection itself failed — a refused host key is the
                // ordinary reason. The pool says why, because a transport
                // that vanished without a word is a transport a person cannot
                // act on.
                let reason = error.to_string();
                self.refusal = Some(reason.clone());
                self.notes.push(format!(
                    "the extra transport could not be opened ({reason})"
                ));
                return Err(SftpOpenError::Connection(error));
            }
            // The thread could not be waited for: the transport never ran.
            Err(error) => return Err(error),
        };
        // The password is remembered now that the connection succeeded — so
        // the **next** transport finds it in the cache and asks the person
        // nothing.
        outcome.connected();

        match open_sftp(&session, settings).await {
            Ok(client) => {
                self.live += 1;
                Ok(client)
            }
            Err(error) => {
                let reason = error.to_string();
                self.refusal = Some(reason.clone());
                self.notes
                    .push(format!("the extra transport could not be used ({reason})"));
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A refusal keeps the server's code and the server's message.**
    #[test]
    fn a_refusal_keeps_the_servers_code_and_message() {
        let fault = fault_of(SftpError::Status {
            code: emuterra_sshfs::StatusCode::NoSuchFile,
            message: "No such file or directory".to_string(),
        });
        assert_eq!(
            fault,
            SftpFault::Refused("SSH_FX_NO_SUCH_FILE (2): No such file or directory".to_string()),
            "the fault must carry the protocol's code and the server's message"
        );
        assert_eq!(
            fault.sentence(),
            "the server refused the listing: SSH_FX_NO_SUCH_FILE (2): No such file or directory",
            "the sentence a person reads must name both"
        );
    }

    /// A refusal with **no message** is still the code, and it does not end in
    /// a dangling colon.
    #[test]
    fn a_refusal_with_no_message_is_the_code_alone() {
        let fault = fault_of(SftpError::Status {
            code: emuterra_sshfs::StatusCode::PermissionDenied,
            message: String::new(),
        });
        assert_eq!(
            fault,
            SftpFault::Refused("SSH_FX_PERMISSION_DENIED (3)".to_string())
        );
    }

    /// **A server that answered with text is a fault of its own kind.**
    ///
    /// The kind is what the front ends act on: the window draws the
    /// catalogue's row and the command line prints it, and both name the
    /// `ForceCommand` and show what the server sent — instead of the number
    /// the greeting's first four bytes spell.
    #[test]
    fn a_server_that_answered_with_text_is_a_fault_of_its_own_kind() {
        let fault = fault_of_ref(&SftpError::NotSftp {
            sample: "Mini welcome to the test server…".to_string(),
        });
        assert_eq!(
            fault,
            SftpFault::NotSftp {
                sample: "Mini welcome to the test server…".to_string()
            }
        );
        let (key, args) = fault.row().expect("the fault names the catalogue's row");
        assert_eq!(key, NOT_SFTP_ROW);
        assert_eq!(
            args,
            vec![("sample", "Mini welcome to the test server…".to_string())]
        );
        let sentence = fault.sentence();
        assert!(
            sentence.contains("Mini welcome to the test server"),
            "the sentence carries what the server sent: {sentence}"
        );
        assert!(
            sentence.contains("ForceCommand"),
            "the sentence names the usual cause: {sentence}"
        );
    }
}
