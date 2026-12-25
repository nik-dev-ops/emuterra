//! The **in-process SFTP v3 server**, behind the `test-support` feature.
//!
//! ## Why this server is written here
//!
//! OpenSSH's own `sftp-server` is not an option, and this server has to
//! inject the faults **no real server produces on demand** — a refused
//! rename, a refused offset write, a `ENOSPC` after N bytes, a dropped
//! stream at byte N, replies out of order, a name that is not UTF-8.
//!
//! It serves a **temporary directory** and never a real host: the root is
//! the caller's, and every path is resolved **under** it. A path that tries
//! to climb out (`..`) is refused, so a test cannot touch the machine it
//! runs on.
//!
//! ## What is real and what is emulated
//!
//! The **files and the directories are real**: they are files in the
//! temporary directory, and the test reads them back off the disk to check
//! what the server did.
//!
//! The **symbolic links are emulated** in a table inside the server, because
//! making a link needs a privilege on Windows (`CreateSymbolicLink` wants
//! the developer's mode or an administrator's rights) and a test that fails
//! on one platform and passes on another is a test that says nothing. The
//! emulation is faithful in the two ways the protocol can see it: `lstat`
//! reports the **link** and `stat` reports its **target**.
//!
//! ## The faults
//!
//! [`Faults`] is a struct of switches, and every one of them is a thing a
//! real server does on a bad day:
//!
//! * `no_rename` — the v3 `RENAME` is refused;
//! * `no_posix_rename` — `posix-rename@openssh.com` is **not advertised**
//!   and not answered;
//! * `refuse_offset_write` — a write that is not at the end of the file is
//!   refused;
//! * `enospc_after` — the disk is full after N bytes;
//! * `drop_after` — the stream dies after N bytes;
//! * `reverse_replies` — every batch of sixteen answers is sent **in the
//!   reverse order**;
//! * `hold_replies` — the answers are held until a batch is full, so that
//!   several requests pile up on the wire;
//! * `delay_readdir` — a listing takes its time;
//! * `duplicate_entries` — a listing repeats its first entry;
//! * `pad_written_bytes` — the server appends junk to every write, so the
//!   file that lands is not the file that was sent;
//! * `corrupt_written_bytes` — the server flips the first bytes of the file,
//!   so the file that lands holds **other bytes** and is **the same size**.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::codec::{
    decode_payload, CodecError, NameEntry, OpenFlags, Packet, Request, Response, StatusCode,
    PROTOCOL_VERSION,
};
use crate::{Attrs, RemotePath};

/// The bound the server reads with.
///
/// It is the same bound the client uses by default, and it is **not** a
/// number that matters: the server never sends a packet near it.
const BOUND: usize = 1024 * 1024;

/// How many answers are held before a batch is sent.
const BATCH: usize = 16;

/// How long the server waits for another request before it sends the batch
/// it holds.
const BATCH_WAIT: Duration = Duration::from_millis(250);

/// How many entries one `READDIR` answer carries.
const DIR_BATCH: usize = 64;

/// The faults the server can inject.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// The v3 `RENAME` is refused.
    pub no_rename: bool,
    /// `posix-rename@openssh.com` is not advertised and not answered.
    pub no_posix_rename: bool,
    /// `copy-data` is not advertised and not answered.
    pub no_copy_data: bool,
    /// A write that is not at the end of the file is refused.
    pub refuse_offset_write: bool,
    /// The disk is full after this many bytes have been written.
    pub enospc_after: Option<u64>,
    /// A write is refused with the server's **bare** word — "Failure" and
    /// nothing else — after this many bytes have been written.
    ///
    /// It is what OpenSSH's server does when the disk is full: SFTP v3 has
    /// no code for "out of space" and the server sends no sentence with the
    /// refusal, so the client cannot read the reason off the message and
    /// has to ask the server how much room is left.
    pub refused_write_after: Option<u64>,
    /// The file system the server reports has **no room left**.
    ///
    /// It is the answer `statvfs@openssh.com` gives on a full disk.
    pub full_disk: bool,
    /// The stream dies after this many bytes have been written.
    pub drop_after: Option<u64>,
    /// Every batch of sixteen answers is sent in the reverse order.
    pub reverse_replies: bool,
    /// The answers are held until a batch is full.
    pub hold_replies: bool,
    /// A listing takes this long.
    pub delay_readdir: Option<Duration>,
    /// A listing repeats its first entry.
    pub duplicate_entries: bool,
    /// Every `SETSTAT` and `FSETSTAT` is refused.
    ///
    /// It is what a server that will not change the owner of a file does —
    /// and the backend's rule is that **the ownership never fails the
    /// transfer**.
    pub refuse_setstat: bool,
    /// The server appends **this many bytes** to every write.
    ///
    /// The bytes it appends are junk, so the file that lands on the server
    /// is **longer** than the file that was sent — and its tail is not the
    /// bytes that were sent. It is what a bad disk or a broken server does,
    /// and it is the **deterministic** way to ask what a verification does
    /// with bytes that did not arrive: the file is already wrong **before**
    /// the verification reads it, so nothing has to race the runner.
    pub pad_written_bytes: Option<usize>,
    /// The server corrupts the **first bytes of the file** — this many of
    /// them — and the **length is not changed**.
    ///
    /// The bytes are flipped, so the file that lands holds **other bytes**
    /// than the file that was sent, and it is **the same size**: a
    /// verification that compares the two sizes cannot see it, and one that
    /// compares the two hashes can. It is what a server that writes the
    /// wrong bytes does, and it is the **deterministic** way to ask what a
    /// level does with bytes that arrived intact but **wrong**.
    pub corrupt_written_bytes: Option<usize>,
    /// The server answers the handshake and **never answers anything else**.
    ///
    /// It is the fault that proves the client's windows: a server that stops
    /// answering must fail with a **named fault** inside the stall window,
    /// and not leave the window saying *"listing…"* for ever. The handshake
    /// is still answered, so the client is up and the fault is provoked by
    /// the first request after it.
    pub never_answer: bool,
    /// The server **never answers the handshake**.
    ///
    /// The client is waiting for the server's `VERSION` and it never comes
    /// — the connect window's fault.
    pub never_answer_handshake: bool,
    /// The v3 `RENAME` over an existing target is refused with a **message
    /// that mentions existence** and with a code that says nothing of the
    /// kind (`Failure`).
    ///
    /// It is the server that answers *"the parent directory does not
    /// exist"* — and the client that reads the **English** instead of the
    /// **code** takes the destination for a file that is already there and
    /// **deletes it**. The code is the evidence, and this fault is what
    /// proves it.
    pub rename_refusal_mentions_existence: bool,
    /// The server hands out **opaque** handles — bytes that are not text.
    ///
    /// A handle is *"an opaque variable-length string"*, and the server is
    /// free to make it anything: a `NUL`, a byte that is not UTF-8, two
    /// handles that differ in one invalid byte. This fault makes the fixture
    /// issue such handles, and it is what proves that the client keeps them
    /// **as bytes** from the answer to the request and back again — a client
    /// that decoded them as text would send the server a handle it never
    /// issued.
    pub opaque_handles: bool,
    /// A `REMOVE` of a file with one of these **names** is refused with the
    /// server's bare `Failure` — a file a running process holds open (a
    /// database and its write-ahead log) is refused this way.
    pub refuse_remove_names: Vec<String>,
    /// Writes under this **remote path prefix** are refused with
    /// *Permission denied* — a folder only root may change (the plain user's
    /// channel; the pretend `sudo` channel gets faults without it).
    pub root_only_prefix: Option<String>,
}

/// What the server counted.
#[derive(Debug, Default)]
pub struct Stats {
    /// How many requests the server has answered.
    pub requests: AtomicUsize,
    /// How many requests are waiting for an answer right now.
    pub outstanding: AtomicUsize,
    /// The most requests that were ever waiting for an answer at once.
    pub max_outstanding: AtomicUsize,
    /// How many batches were sent in the reverse order.
    pub reversed_batches: AtomicUsize,
    /// How many bytes the server has written.
    pub bytes_written: AtomicUsize,
    /// How many `READ` requests the server has answered.
    pub reads: AtomicUsize,
    /// How many `WRITE` requests the server has answered.
    pub writes: AtomicUsize,
    /// How many `copy-data` requests the server has answered.
    pub copy_data: AtomicUsize,
    /// Whether the server dropped the stream on purpose.
    pub dropped: AtomicBool,
    /// The paths the server was asked to **remove**, in order.
    ///
    /// It is the instrument of the rule "the destination is never removed
    /// before the new bytes are in place": a test asks the server what it
    /// was told to delete, and the answer is a list.
    pub removed: Mutex<Vec<String>>,
}

impl Stats {
    /// The most requests that were waiting for an answer at once.
    pub fn max_outstanding(&self) -> usize {
        self.max_outstanding.load(Ordering::SeqCst)
    }

    /// The paths the server was asked to **remove**, in order.
    pub fn removed(&self) -> Vec<String> {
        self.removed.lock().expect("the lock").clone()
    }
}

/// What the server holds open.
enum Handle {
    /// An open file.
    File {
        /// The file itself.
        file: fs::File,
        /// How many bytes it holds — the length a write has to be at.
        length: u64,
    },
    /// An open directory.
    Dir {
        /// The entries, read when the directory was opened.
        entries: Vec<NameEntry>,
        /// How many of them have been sent.
        index: usize,
    },
}

/// The in-process SFTP server.
pub struct TestServer {
    /// The directory the server serves.
    root: PathBuf,
    /// The faults it injects.
    faults: Faults,
    /// What it counted.
    stats: Arc<Stats>,
    /// The emulated symbolic links: the local path and the target's bytes.
    symlinks: Mutex<HashMap<PathBuf, Vec<u8>>>,
    /// The open handles, keyed by the handle's **bytes**.
    ///
    /// The key is bytes and not text because a handle is opaque bytes: the
    /// server must be able to hand out a handle that is not UTF-8 and still
    /// recognize it when it comes back.
    handles: HashMap<Vec<u8>, Handle>,
    /// The next handle's number.
    next_handle: u64,
}

impl TestServer {
    /// A server that serves a directory.
    pub fn new(root: impl Into<PathBuf>, faults: Faults) -> Self {
        Self {
            root: root.into(),
            faults,
            stats: Arc::new(Stats::default()),
            symlinks: Mutex::new(HashMap::new()),
            handles: HashMap::new(),
            next_handle: 0,
        }
    }

    /// What the server counted.
    ///
    /// The handle is taken **before** the server starts, so a test can
    /// watch it while the server is running.
    pub fn stats(&self) -> Arc<Stats> {
        Arc::clone(&self.stats)
    }

    /// The extensions the server offers.
    pub fn extensions(&self) -> Vec<(String, Vec<u8>)> {
        let mut extensions = vec![
            ("posix-rename@openssh.com".to_string(), b"1".to_vec()),
            ("statvfs@openssh.com".to_string(), b"2".to_vec()),
            ("fstatvfs@openssh.com".to_string(), b"2".to_vec()),
            ("fsync@openssh.com".to_string(), b"1".to_vec()),
            ("limits@openssh.com".to_string(), b"1".to_vec()),
            ("hardlink@openssh.com".to_string(), b"1".to_vec()),
            ("copy-data".to_string(), b"1".to_vec()),
            ("lsetstat@openssh.com".to_string(), b"1".to_vec()),
            ("expand-path@openssh.com".to_string(), b"1".to_vec()),
            ("home-directory".to_string(), b"1".to_vec()),
            ("users-groups-by-id@openssh.com".to_string(), b"1".to_vec()),
        ];
        if self.faults.no_posix_rename {
            extensions.retain(|(name, _)| name != "posix-rename@openssh.com");
        }
        if self.faults.no_copy_data {
            extensions.retain(|(name, _)| name != "copy-data");
        }
        extensions
    }

    /// Serves the protocol over a stream until the stream ends.
    pub async fn serve<S>(mut self, stream: S)
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let mut held: Vec<Packet> = Vec::new();
        let mut written: u64 = 0;

        loop {
            // The next request, or — when a batch is waiting — the batch
            // goes out after a moment of silence.
            let next = if held.is_empty() {
                read_request(&mut reader).await
            } else {
                match tokio::time::timeout(BATCH_WAIT, read_request(&mut reader)).await {
                    Ok(result) => result,
                    Err(_) => {
                        self.flush(&mut held, &mut writer, &mut written, false)
                            .await;
                        continue;
                    }
                }
            };

            let packet = match next {
                Ok(packet) => packet,
                Err(_) => break,
            };
            let request = match packet {
                Packet::Request(request) => request,
                Packet::Response(_) => continue,
            };

            // The handshake is answered at once: the client is waiting
            // for it and nothing else may be sent before it.
            if is_handshake(&request) {
                // The server that never answers the handshake: the request
                // is read and nothing is sent back for it.
                if self.faults.never_answer_handshake {
                    continue;
                }
                let reply = self.handle(request).await;
                if write_reply(&mut writer, &reply, &mut written)
                    .await
                    .is_err()
                {
                    break;
                }
                self.stats
                    .bytes_written
                    .store(written as usize, Ordering::SeqCst);
                continue;
            }

            // The server that never answers: the request is read, it
            // counts, and no answer is sent for it — ever.
            if self.faults.never_answer {
                self.stats.requests.fetch_add(1, Ordering::SeqCst);
                let outstanding = self.stats.outstanding.fetch_add(1, Ordering::SeqCst) + 1;
                self.stats
                    .max_outstanding
                    .fetch_max(outstanding, Ordering::SeqCst);
                continue;
            }

            // The stream dies here, before the request is answered.
            if let Some(limit) = self.faults.drop_after {
                if written >= limit {
                    self.stats.dropped.store(true, Ordering::SeqCst);
                    break;
                }
            }

            self.stats.requests.fetch_add(1, Ordering::SeqCst);
            let outstanding = self.stats.outstanding.fetch_add(1, Ordering::SeqCst) + 1;
            self.stats
                .max_outstanding
                .fetch_max(outstanding, Ordering::SeqCst);

            let reply = self.handle(request).await;

            held.push(reply);
            let batching = self.faults.hold_replies || self.faults.reverse_replies;
            if !batching || held.len() >= BATCH {
                self.flush(&mut held, &mut writer, &mut written, true).await;
                self.stats
                    .bytes_written
                    .store(written as usize, Ordering::SeqCst);
            }
        }
    }

    /// Sends the answers that are held.
    ///
    /// With `reverse` the batch goes out **in the reverse order** — the
    /// fault that proves the client matches the answers by their id and not
    /// by their arrival.
    async fn flush<W>(
        &self,
        held: &mut Vec<Packet>,
        writer: &mut W,
        written: &mut u64,
        reverse: bool,
    ) where
        W: AsyncWrite + Unpin,
    {
        if held.is_empty() {
            return;
        }
        let mut batch = std::mem::take(held);
        if reverse && self.faults.reverse_replies {
            batch.reverse();
            self.stats.reversed_batches.fetch_add(1, Ordering::SeqCst);
        }
        for packet in batch {
            if write_reply(writer, &packet, written).await.is_err() {
                return;
            }
            // The request counts as answered when its answer is **sent**,
            // not when it is computed: a held answer is still an answer
            // the client is waiting for, and that is what the pipeline
            // depth is about.
            self.stats.outstanding.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Answers one request.
    async fn handle(&mut self, request: Request) -> Packet {
        match request {
            Request::Init { .. } => Packet::Response(Response::Version {
                version: PROTOCOL_VERSION,
                extensions: self.extensions(),
            }),
            Request::Open {
                id,
                path,
                flags,
                attrs,
            } => self.open(id, &path, flags, &attrs),
            Request::Close { id, handle } => self.close(id, &handle),
            Request::Read {
                id,
                handle,
                offset,
                length,
            } => self.read(id, &handle, offset, length),
            Request::Write {
                id,
                handle,
                offset,
                data,
            } => self.write(id, &handle, offset, &data).await,
            Request::Lstat { id, path } => self.lstat(id, &path),
            Request::Fstat { id, handle } => self.fstat(id, &handle),
            Request::Setstat { id, path, attrs } => self.setstat(id, &path, &attrs),
            Request::Fsetstat { id, handle, attrs } => self.fsetstat(id, &handle, &attrs),
            Request::Opendir { id, path } => self.opendir(id, &path),
            Request::Readdir { id, handle } => self.readdir(id, &handle).await,
            Request::Remove { id, path } => self.remove(id, &path),
            Request::Mkdir { id, path, attrs } => self.mkdir(id, &path, &attrs),
            Request::Rmdir { id, path } => self.rmdir(id, &path),
            Request::Realpath { id, path } => self.realpath(id, &path),
            Request::Stat { id, path } => self.stat(id, &path),
            Request::Rename { id, old, new } => self.rename(id, &old, &new),
            Request::Readlink { id, path } => self.readlink(id, &path),
            Request::Symlink { id, target, link } => self.symlink(id, &target, &link),
            Request::Extended { id, name, args } => self.extended(id, &name, &args),
        }
    }

    // -- the operations ----------------------------------------------------

    /// Whether `path` is under the root-only prefix (`Faults::root_only_prefix`).
    fn root_only(&self, path: &RemotePath) -> bool {
        self.faults.root_only_prefix.as_ref().is_some_and(|prefix| {
            let text = path.to_string();
            text == *prefix || text.starts_with(&format!("{}/", prefix.trim_end_matches('/')))
        })
    }

    fn open(&mut self, id: u32, path: &RemotePath, flags: OpenFlags, _attrs: &Attrs) -> Packet {
        if self.root_only(path)
            && (flags.contains(OpenFlags::WRITE)
                || flags.contains(OpenFlags::CREAT)
                || flags.contains(OpenFlags::APPEND))
        {
            return failure(id, StatusCode::PermissionDenied, "Permission denied");
        }
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        // **The server does not create the parents.** OpenSSH's own
        // `sftp-server` refuses an `open` in a folder that is not there, and
        // a stand-in that is more forgiving than the real thing hides
        // exactly the class of defect the product has to answer for: the
        // tree's root was never made on the server, and the copy worked
        // here and would fail against a real server.
        let mut options = fs::OpenOptions::new();
        if flags.contains(OpenFlags::READ) {
            options.read(true);
        }
        if flags.contains(OpenFlags::WRITE) {
            options.write(true);
        }
        if flags.contains(OpenFlags::APPEND) {
            options.append(true);
        }
        if flags.contains(OpenFlags::CREAT) {
            options.create(true);
        }
        if flags.contains(OpenFlags::TRUNC) {
            options.truncate(true);
        }
        if flags.contains(OpenFlags::EXCL) {
            options.create_new(true);
        }
        match options.open(&local) {
            Ok(file) => {
                let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
                let handle = self.new_handle(Handle::File { file, length });
                Packet::Response(Response::Handle { id, handle })
            }
            Err(error) => failure(id, io_status(&error), &error.to_string()),
        }
    }

    fn close(&mut self, id: u32, handle: &crate::Handle) -> Packet {
        match self.handles.remove(handle.as_bytes()) {
            Some(_) => ok(id),
            None => failure(id, StatusCode::Failure, "no such handle"),
        }
    }

    fn read(&mut self, id: u32, handle: &crate::Handle, offset: u64, length: u32) -> Packet {
        self.stats.reads.fetch_add(1, Ordering::SeqCst);
        let Some(Handle::File { file, .. }) = self.handles.get_mut(handle.as_bytes()) else {
            return failure(id, StatusCode::Failure, "no such handle");
        };
        if file.seek(std::io::SeekFrom::Start(offset)).is_err() {
            return failure(id, StatusCode::Failure, "the file could not be seeked");
        }
        let mut buffer = vec![0u8; length as usize];
        match file.read(&mut buffer) {
            Ok(0) => Packet::Response(Response::Status {
                id,
                code: StatusCode::Eof,
                message: "end of file".to_string(),
                language: None,
            }),
            Ok(count) => {
                buffer.truncate(count);
                Packet::Response(Response::Data { id, data: buffer })
            }
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    async fn write(&mut self, id: u32, handle: &crate::Handle, offset: u64, data: &[u8]) -> Packet {
        self.stats.writes.fetch_add(1, Ordering::SeqCst);
        let Some(Handle::File { file, length, .. }) = self.handles.get_mut(handle.as_bytes())
        else {
            return failure(id, StatusCode::Failure, "no such handle");
        };
        if self.faults.refuse_offset_write && offset != *length {
            return failure(
                id,
                StatusCode::Failure,
                "the write is not at the end of the file",
            );
        }
        let total = self.stats.bytes_written.load(Ordering::SeqCst) as u64 + data.len() as u64;
        if let Some(limit) = self.faults.enospc_after {
            if total > limit {
                return failure(id, StatusCode::Failure, "No space left on device");
            }
        }
        if let Some(limit) = self.faults.refused_write_after {
            if total > limit {
                // The server's own word and nothing else: the reason is not
                // in the message.
                return failure(id, StatusCode::Failure, "Failure");
            }
        }
        if file.seek(std::io::SeekFrom::Start(offset)).is_err() {
            return failure(id, StatusCode::Failure, "the file could not be seeked");
        }
        // The **corruption** happens here, in the server, and not in a
        // racing write from the test: the bytes that land are the ones the
        // verification will read back.
        let mut payload = data.to_vec();
        if let Some(count) = self.faults.corrupt_written_bytes {
            // The bytes are flipped by their **position in the file**, so the
            // corruption does not depend on how the file was cut into writes.
            for (index, byte) in payload.iter_mut().enumerate() {
                let position = offset + index as u64;
                if position < count as u64 {
                    *byte ^= 0xFF;
                }
            }
        }
        if let Some(count) = self.faults.pad_written_bytes {
            payload.extend(std::iter::repeat_n(0xA5, count));
        }
        match file.write_all(&payload) {
            Ok(()) => {
                *length = (*length).max(offset + data.len() as u64);
                ok(id)
            }
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    fn lstat(&mut self, id: u32, path: &RemotePath) -> Packet {
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        if let Some(target) = self.link_target(&local) {
            // The link itself: the size of a symbolic link is the length of
            // its target, and its permissions say what it is.
            let mut attrs = Attrs::empty();
            attrs.size = Some(target.len() as u64);
            attrs.permissions = Some(0o120_777);
            attrs.mtime = Some(0);
            return Packet::Response(Response::Attrs { id, attrs });
        }
        match fs::symlink_metadata(&local) {
            Ok(meta) => Packet::Response(Response::Attrs {
                id,
                attrs: attrs_of(&meta),
            }),
            Err(error) => failure(id, StatusCode::NoSuchFile, &error.to_string()),
        }
    }

    fn stat(&mut self, id: u32, path: &RemotePath) -> Packet {
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        let followed = self.follow(&local);
        match fs::metadata(&followed) {
            Ok(meta) => Packet::Response(Response::Attrs {
                id,
                attrs: attrs_of(&meta),
            }),
            Err(error) => failure(id, StatusCode::NoSuchFile, &error.to_string()),
        }
    }

    fn fstat(&mut self, id: u32, handle: &crate::Handle) -> Packet {
        let Some(Handle::File { file, .. }) = self.handles.get(handle.as_bytes()) else {
            return failure(id, StatusCode::Failure, "no such handle");
        };
        match file.metadata() {
            Ok(meta) => Packet::Response(Response::Attrs {
                id,
                attrs: attrs_of(&meta),
            }),
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    fn setstat(&mut self, id: u32, path: &RemotePath, attrs: &Attrs) -> Packet {
        if self.faults.refuse_setstat {
            return failure(id, StatusCode::Failure, "setstat is not available");
        }
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        if let Err(error) = apply_attrs(&local, attrs) {
            return failure(id, StatusCode::Failure, &error.to_string());
        }
        ok(id)
    }

    fn fsetstat(&mut self, id: u32, handle: &crate::Handle, attrs: &Attrs) -> Packet {
        if self.faults.refuse_setstat {
            return failure(id, StatusCode::Failure, "setstat is not available");
        }
        let Some(Handle::File { file, length, .. }) = self.handles.get_mut(handle.as_bytes())
        else {
            return failure(id, StatusCode::Failure, "no such handle");
        };
        if let Some(size) = attrs.size {
            if file.set_len(size).is_err() {
                return failure(id, StatusCode::Failure, "the file could not be truncated");
            }
            *length = size;
        }
        ok(id)
    }

    fn opendir(&mut self, id: u32, path: &RemotePath) -> Packet {
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        if !local.is_dir() {
            return failure(id, StatusCode::Failure, "not a directory");
        }
        let mut entries = vec![
            entry_of(&local, b".", &fs::symlink_metadata(&local).ok()),
            entry_of(&local, b"..", &fs::symlink_metadata(&local).ok()),
        ];
        match fs::read_dir(&local) {
            Ok(dir) => {
                for item in dir.flatten() {
                    let name = os_bytes(item.file_name().as_os_str());
                    let meta = item.metadata().ok();
                    entries.push(entry_of(&local, &name, &meta));
                }
            }
            Err(error) => return failure(id, StatusCode::Failure, &error.to_string()),
        }
        // The emulated links that live in this directory.
        for (local_link, target) in self.links().iter() {
            if local_link.parent() == Some(local.as_path()) {
                let name = os_bytes(local_link.file_name().unwrap_or_default());
                let mut attrs = Attrs::empty();
                attrs.size = Some(target.len() as u64);
                attrs.permissions = Some(0o120_777);
                entries.push(NameEntry {
                    name: RemotePath::new(name),
                    longname: String::new(),
                    attrs,
                });
            }
        }
        if self.faults.duplicate_entries {
            if let Some(first) = entries.get(2).cloned() {
                entries.push(first);
            }
        }
        let handle = self.new_handle(Handle::Dir { entries, index: 0 });
        Packet::Response(Response::Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: &crate::Handle) -> Packet {
        if let Some(delay) = self.faults.delay_readdir {
            tokio::time::sleep(delay).await;
        }
        let Some(Handle::Dir { entries, index }) = self.handles.get_mut(handle.as_bytes()) else {
            return failure(id, StatusCode::Failure, "no such handle");
        };
        if *index >= entries.len() {
            return Packet::Response(Response::Status {
                id,
                code: StatusCode::Eof,
                message: "end of directory".to_string(),
                language: None,
            });
        }
        let end = (*index + DIR_BATCH).min(entries.len());
        let batch: Vec<NameEntry> = entries[*index..end].to_vec();
        *index = end;
        Packet::Response(Response::Name { id, names: batch })
    }

    fn remove(&mut self, id: u32, path: &RemotePath) -> Packet {
        if self.root_only(path) {
            return failure(id, StatusCode::PermissionDenied, "Permission denied");
        }
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        self.stats
            .removed
            .lock()
            .expect("the lock")
            .push(path.to_string());
        let name = local
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.faults.refuse_remove_names.contains(&name) {
            return failure(id, StatusCode::Failure, "Failure");
        }
        // An emulated link is unlinked from the table: it is not a file on
        // the disk, and the link itself goes, never its target.
        if self.links().remove(&local).is_some() {
            return ok(id);
        }
        match fs::remove_file(&local) {
            Ok(()) => ok(id),
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    fn mkdir(&mut self, id: u32, path: &RemotePath, attrs: &Attrs) -> Packet {
        if self.root_only(path) {
            return failure(id, StatusCode::PermissionDenied, "Permission denied");
        }
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        // **The server does not create the parents** — see `open`. A `mkdir`
        // whose parent is missing fails, as it fails on OpenSSH's own
        // `sftp-server`.
        let result = match attrs.permissions {
            Some(mode) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    fs::DirBuilder::new().mode(mode & 0o7777).create(&local)
                }
                #[cfg(not(unix))]
                {
                    let _ = mode;
                    fs::create_dir(&local)
                }
            }
            None => fs::create_dir(&local),
        };
        match result {
            Ok(()) => ok(id),
            // OpenSSH's `sftp-server` answers a `mkdir` of a folder that is
            // already there with the bare `SSH_FX_FAILURE` and the sentence
            // "Failure" — no word "exists" — so the fixture does the same.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                failure(id, StatusCode::Failure, "Failure")
            }
            Err(error) => failure(id, io_status(&error), &error.to_string()),
        }
    }

    fn rmdir(&mut self, id: u32, path: &RemotePath) -> Packet {
        if self.root_only(path) {
            return failure(id, StatusCode::PermissionDenied, "Permission denied");
        }
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        match fs::remove_dir(&local) {
            Ok(()) => ok(id),
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    fn realpath(&mut self, id: u32, path: &RemotePath) -> Packet {
        let name = RemotePath::new(normalise(path.as_bytes()));
        Packet::Response(Response::Name {
            id,
            names: vec![NameEntry {
                name,
                longname: String::new(),
                attrs: Attrs::empty(),
            }],
        })
    }

    fn rename(&mut self, id: u32, old: &RemotePath, new: &RemotePath) -> Packet {
        if self.faults.no_rename {
            return failure(id, StatusCode::Failure, "rename is not available");
        }
        let (Some(from), Some(to)) = (self.resolve(old.as_bytes()), self.resolve(new.as_bytes()))
        else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        // The v3 `RENAME` refuses an existing target — that is the whole
        // difference between it and `posix-rename@openssh.com`.
        //
        // The refusal is the status code **9**
        // (`SSH_FX_FILE_ALREADY_EXISTS`) and the message is the **one word**
        // *"rename"* — which is what OpenSSH's own `sftp-server` answers.
        // The message is deliberately **not** a sentence about existence: a
        // client that read the English instead of the code fell through to a
        // direct write and left a partial file where the old one had been.
        if to.exists() {
            if self.faults.rename_refusal_mentions_existence {
                // The refusal of a server that **talks** about existence and
                // whose code says nothing of the kind: the client that
                // matched the English deleted the good file.
                return failure(
                    id,
                    StatusCode::Failure,
                    "the parent directory does not exist",
                );
            }
            return failure(id, StatusCode::FileAlreadyExists, "rename");
        }
        match fs::rename(&from, &to) {
            Ok(()) => ok(id),
            Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
        }
    }

    fn readlink(&mut self, id: u32, path: &RemotePath) -> Packet {
        let Some(local) = self.resolve(path.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        let Some(target) = self.link_target(&local) else {
            return failure(id, StatusCode::Failure, "not a symbolic link");
        };
        Packet::Response(Response::Name {
            id,
            names: vec![NameEntry {
                name: RemotePath::new(target),
                longname: String::new(),
                attrs: Attrs::empty(),
            }],
        })
    }

    fn symlink(&mut self, id: u32, target: &RemotePath, link: &RemotePath) -> Packet {
        let Some(local) = self.resolve(link.as_bytes()) else {
            return failure(id, StatusCode::NoSuchFile, "no such file");
        };
        // The link is **emulated**: making one needs a privilege on
        // Windows, and a test that fails on one platform and passes on
        // another says nothing.
        self.links().insert(local, target.as_bytes().to_vec());
        ok(id)
    }

    fn extended(&mut self, id: u32, name: &str, args: &[u8]) -> Packet {
        match name {
            "posix-rename@openssh.com" => {
                if self.faults.no_posix_rename {
                    return failure(id, StatusCode::OpUnsupported, "no such extension");
                }
                let mut reader = crate::codec::Reader::new(args);
                let (old, new) = match (reader.string(), reader.string()) {
                    (Ok(old), Ok(new)) => (old.to_vec(), new.to_vec()),
                    _ => return failure(id, StatusCode::BadMessage, "malformed request"),
                };
                let (Some(from), Some(to)) = (self.resolve(&old), self.resolve(&new)) else {
                    return failure(id, StatusCode::NoSuchFile, "no such file");
                };
                match fs::rename(&from, &to) {
                    Ok(()) => ok(id),
                    Err(error) => failure(id, StatusCode::Failure, &error.to_string()),
                }
            }
            "copy-data" => {
                if self.faults.no_copy_data {
                    return failure(id, StatusCode::OpUnsupported, "no such extension");
                }
                self.copy_between_handles(id, args)
            }
            "statvfs@openssh.com" | "fstatvfs@openssh.com" => {
                let free = if self.faults.full_disk { 0 } else { 500 };
                let mut numbers: Vec<u8> = Vec::with_capacity(88);
                for value in [
                    4096u64, // f_bsize
                    4096,    // f_frsize
                    1000,    // f_blocks
                    free,    // f_bfree
                    free,    // f_bavail
                    100,     // f_files
                    50,      // f_ffree
                    50,      // f_favail
                    1,       // f_fsid
                    0,       // f_flag
                    255,     // f_namemax
                ] {
                    numbers.extend_from_slice(&value.to_be_bytes());
                }
                Packet::Response(Response::ExtendedReply { id, data: numbers })
            }
            "fsync@openssh.com" => ok(id),
            "limits@openssh.com" => {
                let mut numbers: Vec<u8> = Vec::with_capacity(32);
                for value in [
                    34_000u64, // max-packet-length
                    32_768,    // max-read-length
                    32_768,    // max-write-length
                    64,        // max-open-handles
                ] {
                    numbers.extend_from_slice(&value.to_be_bytes());
                }
                Packet::Response(Response::ExtendedReply { id, data: numbers })
            }
            "expand-path@openssh.com" => {
                let mut reader = crate::codec::Reader::new(args);
                match reader.string() {
                    Ok(path) => {
                        let name = RemotePath::new(normalise(path));
                        Packet::Response(Response::Name {
                            id,
                            names: vec![NameEntry {
                                name,
                                longname: String::new(),
                                attrs: Attrs::empty(),
                            }],
                        })
                    }
                    Err(_) => failure(id, StatusCode::BadMessage, "malformed request"),
                }
            }
            _ => failure(id, StatusCode::OpUnsupported, "no such extension"),
        }
    }

    /// `copy-data`: `string from, u64 from-offset, u64 length (0 = to EOF),
    /// string to, u64 to-offset`.
    fn copy_between_handles(&mut self, id: u32, args: &[u8]) -> Packet {
        let mut reader = crate::codec::Reader::new(args);
        let parsed = (|| {
            let from = reader.string().ok()?.to_vec();
            let from_offset = reader.u64().ok()?;
            let length = reader.u64().ok()?;
            let to = reader.string().ok()?.to_vec();
            let to_offset = reader.u64().ok()?;
            Some((from, from_offset, length, to, to_offset))
        })();
        let Some((from, from_offset, length, to, to_offset)) = parsed else {
            return failure(id, StatusCode::BadMessage, "malformed request");
        };
        let mut bytes = Vec::new();
        match self.handles.get_mut(from.as_slice()) {
            Some(Handle::File { file, .. }) => {
                if file.seek(std::io::SeekFrom::Start(from_offset)).is_err() {
                    return failure(id, StatusCode::Failure, "the file could not be seeked");
                }
                let result = if length == 0 {
                    file.read_to_end(&mut bytes)
                } else {
                    Read::take(&mut *file, length).read_to_end(&mut bytes)
                };
                if let Err(error) = result {
                    return failure(id, StatusCode::Failure, &error.to_string());
                }
            }
            _ => return failure(id, StatusCode::Failure, "no such handle"),
        }
        match self.handles.get_mut(to.as_slice()) {
            Some(Handle::File { file, length, .. }) => {
                if file.seek(std::io::SeekFrom::Start(to_offset)).is_err()
                    || file.write_all(&bytes).is_err()
                {
                    return failure(id, StatusCode::Failure, "the copy could not be written");
                }
                *length = (*length).max(to_offset + bytes.len() as u64);
                self.stats.copy_data.fetch_add(1, Ordering::SeqCst);
                ok(id)
            }
            _ => failure(id, StatusCode::Failure, "no such handle"),
        }
    }

    // -- the helpers -------------------------------------------------------

    /// A new handle — the bytes, and the entry under them.
    ///
    /// With [`Faults::opaque_handles`] the handle is **not** text: it holds
    /// a `NUL` and bytes that are not UTF-8, and two handles differ in a
    /// byte that a lossy decode would collapse into the same replacement
    /// character. A client that decodes a handle as text cannot tell those
    /// two apart — and this is the fixture that proves it.
    fn new_handle(&mut self, handle: Handle) -> crate::Handle {
        self.next_handle += 1;
        let number = self.next_handle;
        let bytes: Vec<u8> = if self.faults.opaque_handles {
            // The distinguishing byte is one that is **not** valid UTF-8 on
            // its own, so two handles are one text under a lossy decode.
            let mut bytes = b"opaque".to_vec();
            bytes.push(0x00);
            bytes.push(0x80 | (number as u8 & 0x3f));
            bytes
        } else {
            format!("h{number}").into_bytes()
        };
        let name = crate::Handle::from_bytes(bytes.clone());
        self.handles.insert(bytes, handle);
        name
    }

    /// The local path of a remote path, **under the root**.
    ///
    /// A path that climbs out with `..` is refused: a test must not be
    /// able to touch the machine it runs on, and the server's root is the
    /// only thing it may touch.
    fn resolve(&self, remote: &[u8]) -> Option<PathBuf> {
        let mut local = self.root.clone();
        for part in remote.split(|byte| *byte == b'/') {
            if part.is_empty() || part == b"." {
                continue;
            }
            if part == b".." {
                return None;
            }
            local = join_component(&local, part);
        }
        Some(local)
    }

    /// The target of an emulated link, if the path is one.
    fn link_target(&self, local: &Path) -> Option<Vec<u8>> {
        self.links().get(local).cloned()
    }

    /// The emulated links, with a poisoned lock taken back.
    ///
    /// A test that panics while the lock is held must not make every later
    /// test fail with "the lock is poisoned" — the map is a table of names
    /// and a panic cannot have left it half written.
    fn links(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Vec<u8>>> {
        self.symlinks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    /// The path a link points at, followed.
    fn follow(&self, local: &Path) -> PathBuf {
        let mut current = local.to_path_buf();
        for _ in 0..16 {
            let Some(target) = self.link_target(&current) else {
                break;
            };
            let Some(next) = self.resolve(&target) else {
                break;
            };
            if next == current {
                break;
            }
            current = next;
        }
        current
    }
}

/// Whether a request belongs to the handshake.
///
/// The handshake is the opening packet and the client's question about the
/// server's limits: both are answered at once, and a fault that kills the
/// stream waits for them — a stream that died **during** the handshake
/// would take the client's `start` with it, and a test that wants to see
/// a request fail wants a request, not a handshake.
fn is_handshake(request: &Request) -> bool {
    match request {
        Request::Init { .. } => true,
        Request::Extended { name, .. } => name == "limits@openssh.com",
        _ => false,
    }
}

/// The answer that says the request worked.
fn ok(id: u32) -> Packet {
    Packet::Response(Response::Status {
        id,
        code: StatusCode::Ok,
        message: String::new(),
        language: None,
    })
}

/// The answer that says the request failed.
fn failure(id: u32, code: StatusCode, message: &str) -> Packet {
    // OpenSSH's server sends the C library's sentence for a missing path, on
    // Windows too; the fixture's own OS sentence there is a different text.
    let message = if code == StatusCode::NoSuchFile && cfg!(windows) {
        "No such file or directory"
    } else {
        message
    };
    Packet::Response(Response::Status {
        id,
        code,
        message: message.to_string(),
        language: None,
    })
}

/// The **status** an operating system's refusal maps to.
///
/// SFTP v3 has no code for "it is already there", so a folder that is
/// already there is a plain failure with the operating system's own
/// sentence — and the product reads that sentence (the rule
/// `already_there`). A path that is not there is `NoSuchFile`, as OpenSSH's
/// own `sftp-server` answers it.
fn io_status(error: &std::io::Error) -> StatusCode {
    // Windows ERROR_PATH_NOT_FOUND (3) is a missing path like ERROR_FILE_NOT_FOUND (2);
    // OpenSSH's Windows server answers both with NO_SUCH_FILE.
    match error.kind() {
        std::io::ErrorKind::NotFound => StatusCode::NoSuchFile,
        _ if matches!(error.raw_os_error(), Some(2 | 3)) && cfg!(windows) => StatusCode::NoSuchFile,
        _ => StatusCode::Failure,
    }
}

/// Reads one request from the stream.
async fn read_request<R>(reader: &mut R) -> Result<Packet, CodecError>
where
    R: AsyncRead + Unpin,
{
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await?;
    let declared = u32::from_be_bytes(header);
    if declared as usize > BOUND {
        return Err(CodecError::TooLarge {
            declared,
            limit: BOUND,
        });
    }
    if declared == 0 {
        return Err(CodecError::Malformed("a packet with no type byte"));
    }
    let mut payload = vec![0u8; declared as usize];
    reader.read_exact(&mut payload).await?;
    decode_payload(&payload)
}

/// Writes one answer to the stream.
async fn write_reply<W>(writer: &mut W, packet: &Packet, written: &mut u64) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let bytes = packet.encode();
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    *written += bytes.len() as u64;
    Ok(())
}

/// The attributes of a file.
fn attrs_of(meta: &fs::Metadata) -> Attrs {
    let mut attrs = Attrs::empty();
    attrs.size = Some(meta.len());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        attrs.uid = Some(meta.uid());
        attrs.gid = Some(meta.gid());
        // The **type bits** are part of the mode the protocol carries: a
        // directory is `0o040755` and a file is `0o100644`, and a client
        // that cannot tell them apart cannot tell a directory from a file.
        // OpenSSH's own server sends the whole `st_mode`.
        attrs.permissions = Some(meta.mode() & 0o170_777);
    }
    #[cfg(not(unix))]
    {
        // Windows has no POSIX mode: the mode a file can carry is the
        // read-only bit and nothing else. The **protocol's** mode is still a
        // number, and its **type bits** are load-bearing: `kind_of` reads
        // `S_IFDIR`/`S_IFREG` out of it, and a client that is told every
        // entry is a plain file plans a folder as a file — it uploads a zero
        // byte file over a directory and calls the tree copied. So the type
        // bits are sent on this platform too, with the mode a Windows file
        // has for each kind (a folder is `0755`, a file `0644`).
        let type_bits = if meta.is_dir() { 0o040_000 } else { 0o100_000 };
        let mode = if meta.is_dir() { 0o755 } else { 0o644 };
        attrs.permissions = Some(type_bits | mode);
    }
    if let Ok(modified) = meta.modified() {
        if let Ok(since) = modified.duration_since(std::time::UNIX_EPOCH) {
            attrs.mtime = Some(since.as_secs() as u32);
        }
    }
    attrs
}

/// Applies the attributes a `SETSTAT` carries.
fn apply_attrs(local: &Path, attrs: &Attrs) -> std::io::Result<()> {
    if let Some(size) = attrs.size {
        fs::File::options().write(true).open(local)?.set_len(size)?;
    }
    #[cfg(unix)]
    if let Some(mode) = attrs.permissions {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(local, fs::Permissions::from_mode(mode & 0o7777))?;
    }
    #[cfg(not(unix))]
    let _ = attrs.permissions;
    Ok(())
}

/// One entry of a listing.
fn entry_of(parent: &Path, name: &[u8], meta: &Option<fs::Metadata>) -> NameEntry {
    let attrs = match meta {
        Some(meta) => attrs_of(meta),
        None => Attrs::empty(),
    };
    let longname = match meta {
        Some(meta) => format!(
            "{} {} {:>8} {}",
            if meta.is_dir() { "d" } else { "-" },
            attrs.permissions.unwrap_or(0),
            meta.len(),
            join_component(parent, name).display(),
        ),
        None => String::new(),
    };
    NameEntry {
        name: RemotePath::new(name.to_vec()),
        longname,
        attrs,
    }
}

/// The canonical form of a remote path.
///
/// It is **lexical**: the path is put in order without touching the disk,
/// because a canonical path of a file that is not there yet is a
/// legitimate question.
fn normalise(remote: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for part in remote.split(|byte| *byte == b'/') {
        if part.is_empty() || part == b"." {
            continue;
        }
        if part == b".." {
            // The last component goes; a path that climbs above the root
            // stays at the root.
            if let Some(index) = out.iter().rposition(|byte| *byte == b'/') {
                out.truncate(index);
            } else {
                out.clear();
            }
            continue;
        }
        if !out.is_empty() {
            out.push(b'/');
        }
        out.extend_from_slice(part);
    }
    if out.is_empty() {
        return b"/".to_vec();
    }
    let mut result = b"/".to_vec();
    result.extend_from_slice(&out);
    result
}

/// Joins one component onto a path, keeping the component's **bytes**.
fn join_component(base: &Path, part: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        base.join(std::ffi::OsStr::from_bytes(part))
    }
    #[cfg(not(unix))]
    {
        // Windows cannot hold a name that is not valid UTF-8, so the
        // bytes are read as text there — and a name that is not text
        // cannot be a name on that platform at all.
        base.join(String::from_utf8_lossy(part).into_owned())
    }
}

/// The bytes of a file name.
fn os_bytes(name: &std::ffi::OsStr) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        name.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        name.to_string_lossy().into_owned().into_bytes()
    }
}
