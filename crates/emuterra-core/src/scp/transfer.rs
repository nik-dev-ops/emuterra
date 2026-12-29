//! `ScpBackend`: one file per SCP exchange.
//!
//! ## The shape
//!
//! The transfer engine's `Backend` trait is **chunk-driven**: `Action::Read` /
//! `Action::Write` carry offsets and channel numbers and may arrive out of
//! order on several channels. SCP is one ordered byte stream per file with no
//! offsets, so fitting it would need a refactor of the engine (a "whole file"
//! action pair, or an in-order writer). Until that is decided, `ScpBackend` is
//! a **standalone pair**, [`ScpBackend::scp_upload`] and
//! [`ScpBackend::scp_download`], with the same part-file guarantees the SFTP
//! side gives:
//!
//! * an upload writes `<name>.emuterra-part-<token>` on the server and renames
//!   it with one `mv -f` after the last ack — a transfer that fails removes the
//!   part file, when the server can still be asked;
//! * a download writes `<name>.emuterra-part-<token>` next to the local
//!   destination, flushes it ([`Flusher`]) and renames it ([`Renamer`]).
//!
//! The local part file is **never** named after what the server sent: the
//! decoder refuses a header name with a separator, `.` or `..`, and the name is
//! not used for a path at all.
//!
//! There is no resume: [`ScpBackend::resume`] always refuses, in words.

use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_sshcore::sync_session::{ChannelStream, SessionChannels};
use emuterra_sshfs::backend::{Flusher, SyncToDisk};
use emuterra_sshfs::scp_proto::{encode_file_header, encode_times, Decoder, Event, ACK};
use emuterra_sshfs::{OsRenamer, Renamer};
use emuterra_transfer::transfer_token;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use super::files::{ConnectionRunner, ExecOutput, ExecRunner, ScpFiles};
use super::quote_path as quote;
use crate::sftp::{RemoteFiles, SftpFault};

/// What a resume request is answered with.
pub const CANNOT_RESUME: &str =
    "SCP cannot resume a transfer: the file is sent again from the start";

const CHUNK: usize = 32 * 1024;

/// The sentence of a transfer stopped by its cancel flag.
pub const CANCELLED: &str = "the transfer was cancelled";

/// The sentence of a transfer whose pipe stopped moving.
pub const STALLED: &str = "the SCP transfer stopped making progress";

/// The longest a pipe may stay without moving: the window SFTP uses.
fn stall_window(settings: &Settings) -> Duration {
    Duration::from_millis(
        settings
            .int_or_default("transfer.timeout.stall_ms")
            .max(1000) as u64,
    )
}

fn cancelled(flag: &Option<Arc<AtomicBool>>) -> bool {
    flag.as_ref()
        .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
}

fn other(text: impl Into<String>) -> SftpFault {
    SftpFault::Other(text.into())
}

/// `(directory, name)` of a remote path.
fn split_remote(path: &str) -> Result<(String, String), SftpFault> {
    let trimmed = path.trim_end_matches('/');
    let (dir, name) = match trimmed.rfind('/') {
        Some(0) => ("/".to_string(), trimmed[1..].to_string()),
        Some(i) => (trimmed[..i].to_string(), trimmed[i + 1..].to_string()),
        None => (".".to_string(), trimmed.to_string()),
    };
    if name.is_empty() || name == "." || name == ".." {
        return Err(other(format!("not a file path: {path:?}")));
    }
    Ok((dir, name))
}

fn secs(time: std::io::Result<std::time::SystemTime>) -> u64 {
    time.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

#[cfg(unix)]
fn local_mode(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn local_mode(_meta: &std::fs::Metadata) -> u32 {
    0o644
}

#[cfg(unix)]
fn apply_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o777))
}

#[cfg(not(unix))]
fn apply_mode(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

/// One SCP pipe, with what bounds a wait on it.
struct Wire<P> {
    pipe: P,
    /// The longest one read or write may take.
    stall: Duration,
    cancel: Option<Arc<AtomicBool>>,
}

/// How often a waiting pipe looks at the cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(20);

/// Waits for `work`, for no longer than `stall`; a cancel ends the wait at once.
async fn bounded<F: Future>(
    work: F,
    stall: Duration,
    cancel: &Option<Arc<AtomicBool>>,
) -> Result<F::Output, SftpFault> {
    let mut work = std::pin::pin!(work);
    let started = Instant::now();
    loop {
        if cancelled(cancel) {
            return Err(other(CANCELLED));
        }
        let left = stall.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(other(STALLED));
        }
        if let Ok(done) = tokio::time::timeout(left.min(CANCEL_POLL), work.as_mut()).await {
            return Ok(done);
        }
    }
}

impl<P: AsyncRead + AsyncWrite + Unpin> Wire<P> {
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, SftpFault> {
        bounded(self.pipe.read(buf), self.stall, &self.cancel)
            .await?
            .map_err(|e| other(format!("the SCP channel failed: {e}")))
    }

    async fn send(&mut self, bytes: &[u8]) -> Result<(), SftpFault> {
        let pipe = &mut self.pipe;
        let write = async {
            pipe.write_all(bytes).await?;
            pipe.flush().await
        };
        bounded(write, self.stall, &self.cancel)
            .await?
            .map_err(|e| other(format!("the SCP channel failed: {e}")))
    }

    async fn close(&mut self) {
        let _ = bounded(self.pipe.shutdown(), self.stall, &self.cancel).await;
    }
}

/// Reads until the decoder yields an event; `None` when the stream ended.
async fn next_event<P: AsyncRead + AsyncWrite + Unpin>(
    wire: &mut Wire<P>,
    decoder: &mut Decoder,
    buf: &mut [u8],
) -> Result<Option<Event>, SftpFault> {
    loop {
        match decoder.next_event() {
            Ok(Some(event)) => return Ok(Some(event)),
            Ok(None) => {}
            Err(error) => return Err(other(error.to_string())),
        }
        let n = wire.read(buf).await?;
        if n == 0 {
            return Ok(None);
        }
        decoder.feed(&buf[..n]);
    }
}

const CLOSED: &str =
    "the server closed the SCP channel before it answered (is `scp` installed on the server?)";

/// Waits for one `\0`; a warning or a fatal reply becomes a fault with the
/// server's text.
async fn expect_ack<P: AsyncRead + AsyncWrite + Unpin>(
    wire: &mut Wire<P>,
    decoder: &mut Decoder,
    buf: &mut [u8],
) -> Result<(), SftpFault> {
    match next_event(wire, decoder, buf).await? {
        Some(Event::Ack) => Ok(()),
        Some(Event::Warning(text) | Event::Fatal(text)) => Err(SftpFault::Refused(text)),
        Some(_) => Err(other("the server sent an unexpected SCP record")),
        None => Err(other(CLOSED)),
    }
}

/// Where the commands of a transfer run.
trait Exec {
    type Pipe: AsyncRead + AsyncWrite + Unpin;
    async fn exec(&self, command: &str) -> Result<Self::Pipe, String>;
}

impl Exec for SessionChannels {
    type Pipe = ChannelStream;

    async fn exec(&self, command: &str) -> Result<ChannelStream, String> {
        self.open_exec(command)
            .await
            .map_err(|error| error.to_string())
    }
}

/// Opens `command` within the stall window.
async fn open<E: Exec>(
    exec: &E,
    command: &str,
    stall: Duration,
    cancel: &Option<Arc<AtomicBool>>,
) -> Result<Wire<E::Pipe>, SftpFault> {
    let pipe = bounded(exec.exec(command), stall, cancel)
        .await?
        .map_err(|e| other(format!("the command could not run: {e}")))?;
    Ok(Wire {
        pipe,
        stall,
        cancel: cancel.clone(),
    })
}

/// What one upload sends, and what bounds it.
struct Upload<'a> {
    local: &'a Path,
    file: File,
    size: u64,
    /// The remote folder, and the command that receives into it.
    command: String,
    /// The part file the server writes.
    part: String,
    times: Vec<u8>,
    header: Vec<u8>,
    stall: Duration,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Progress>,
    cut_after: Option<u64>,
}

/// Removes a part file from the server, as far as that can be done: the
/// failure that left it behind is the one the caller reports.
async fn remove_part<E: Exec>(exec: &E, part: &str, stall: Duration) {
    let Ok(path) = quote(part) else {
        return;
    };
    // No cancel here: a cancelled transfer is one of those that clean up.
    if let Ok(mut wire) = open(exec, &format!("rm -f -- {path}"), stall, &None).await {
        let mut buf = [0u8; 256];
        while wire.read(&mut buf).await.is_ok_and(|n| n > 0) {}
    }
}

/// The SCP exchange of an upload; a failed one takes its part file with it.
async fn upload<E: Exec>(exec: &E, mut job: Upload<'_>) -> Result<(), SftpFault> {
    let outcome = send_file(exec, &mut job).await;
    if outcome.is_err() {
        remove_part(exec, &job.part, job.stall).await;
    }
    outcome
}

async fn send_file<E: Exec>(exec: &E, job: &mut Upload<'_>) -> Result<(), SftpFault> {
    let mut wire = open(exec, &job.command, job.stall, &job.cancel).await?;
    let mut decoder = Decoder::replies();
    let mut buf = vec![0u8; CHUNK];
    expect_ack(&mut wire, &mut decoder, &mut buf).await?;
    wire.send(&job.times).await?;
    expect_ack(&mut wire, &mut decoder, &mut buf).await?;
    wire.send(&job.header).await?;
    expect_ack(&mut wire, &mut decoder, &mut buf).await?;
    let mut sent = 0u64;
    let mut chunk = vec![0u8; CHUNK];
    while sent < job.size {
        if cancelled(&job.cancel) {
            return Err(other(CANCELLED));
        }
        let want = chunk.len().min((job.size - sent) as usize);
        job.file
            .read_exact(&mut chunk[..want])
            .map_err(|e| other(format!("{}: {e}", job.local.display())))?;
        wire.send(&chunk[..want]).await?;
        sent += want as u64;
        if let Some(report) = &job.progress {
            report(sent);
        }
        if job.cut_after.is_some_and(|limit| sent >= limit) {
            return Err(other("the connection was cut"));
        }
    }
    wire.send(&[0]).await?;
    expect_ack(&mut wire, &mut decoder, &mut buf).await?;
    wire.close().await;
    Ok(())
}

/// A command runner whose commands are bounded as the pipes are: the stall
/// window is the longest one may take, and a cancel ends the wait at once. A
/// command given up on keeps its thread until the server or the session ends it.
pub(super) struct Bounded<R> {
    inner: Arc<Mutex<R>>,
    stall: Duration,
    cancel: Option<Arc<AtomicBool>>,
}

impl<R: ExecRunner + 'static> ExecRunner for Bounded<R> {
    fn run(&mut self, command: &str) -> Result<ExecOutput, SftpFault> {
        let inner = Arc::clone(&self.inner);
        let command = command.to_string();
        let (answer, answered) = mpsc::channel();
        std::thread::Builder::new()
            .name("emuterra-scp-command".to_string())
            .spawn(move || {
                let mut runner = inner
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                // Nobody listens when the wait was given up.
                let _ = answer.send(runner.run(&command));
            })
            .map_err(|error| other(format!("the command could not run: {error}")))?;
        let started = Instant::now();
        loop {
            if cancelled(&self.cancel) {
                return Err(other(CANCELLED));
            }
            let left = self.stall.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(other(STALLED));
            }
            match answered.recv_timeout(left.min(CANCEL_POLL)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(other("the command could not run"));
                }
            }
        }
    }
}

/// The SCP transfer backend over a session's own connection.
pub struct ScpBackend {
    channels: SessionChannels,
    runtime: tokio::runtime::Runtime,
    flusher: Arc<dyn Flusher>,
    renamer: Arc<dyn Renamer>,
    cut_after: Option<u64>,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Progress>,
    stall: Duration,
}

/// The callback that receives the bytes done so far, once per chunk.
pub type Progress = Arc<dyn Fn(u64) + Send + Sync>;

impl ScpBackend {
    /// Over the exec channels of an open session.
    pub fn new(channels: SessionChannels) -> Self {
        Self {
            channels,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime"),
            flusher: Arc::new(SyncToDisk),
            renamer: Arc::new(OsRenamer),
            cut_after: None,
            cancel: None,
            progress: None,
            stall: stall_window(&Settings::default()),
        }
    }

    /// A callback given the bytes done so far after every chunk of an upload
    /// or a download (the queue worker turns it into row progress).
    pub fn with_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Takes the stall window from the person's settings.
    pub fn with_settings(mut self, settings: &Settings) -> Self {
        self.stall = stall_window(settings);
        self
    }

    /// Replaces (or removes) the progress callback between files.
    pub fn set_progress(&mut self, progress: Option<Progress>) {
        self.progress = progress;
    }

    /// The cancel flag: when it is set, the transfer stops, its part file is
    /// removed, and the call returns [`CANCELLED`].
    pub fn with_cancel(mut self, flag: Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }

    /// Replaces the flush and rename seams (tests).
    pub fn with_seams(mut self, flusher: Arc<dyn Flusher>, renamer: Arc<dyn Renamer>) -> Self {
        self.flusher = flusher;
        self.renamer = renamer;
        self
    }

    /// Test seam: the next upload drops the channel after this many data
    /// bytes, as a cut connection would.
    pub fn with_cut_after(mut self, bytes: u64) -> Self {
        self.cut_after = Some(bytes);
        self
    }

    /// The file commands that go with a transfer, bounded and cancellable as
    /// the transfer is.
    pub(super) fn files(&self) -> ScpFiles<Bounded<ConnectionRunner>> {
        ScpFiles::with_runner(Bounded {
            inner: Arc::new(Mutex::new(ConnectionRunner::new(self.channels.clone()))),
            stall: self.stall,
            cancel: self.cancel.clone(),
        })
    }

    /// SCP cannot resume; the answer says so.
    pub fn resume(&self) -> Result<(), SftpFault> {
        Err(other(CANNOT_RESUME))
    }

    /// The name of the part file next to `name` for this transfer.
    pub fn part_name(name: &str, transfer_id: &str) -> String {
        format!("{name}.emuterra-part-{}", transfer_token(transfer_id))
    }

    /// Uploads `local` to the remote file path `remote`: the bytes go to a
    /// part file, and `mv -f` publishes the final name after the last ack.
    pub fn scp_upload(
        &mut self,
        local: &Path,
        remote: &str,
        transfer_id: &str,
    ) -> Result<(), SftpFault> {
        let (dir, name) = split_remote(remote)?;
        let part = Self::part_name(&name, transfer_id);
        let file = File::open(local).map_err(|e| other(format!("{}: {e}", local.display())))?;
        let meta = file
            .metadata()
            .map_err(|e| other(format!("{}: {e}", local.display())))?;
        let times = encode_times(secs(meta.modified()), secs(meta.accessed()));
        let header = encode_file_header(local_mode(&meta), meta.len(), &part)
            .map_err(|e| other(e.to_string()))?;
        let join = |leaf: &str| {
            if dir == "/" {
                format!("/{leaf}")
            } else {
                format!("{dir}/{leaf}")
            }
        };
        let part = join(&part);
        let job = Upload {
            local,
            size: meta.len(),
            file,
            command: format!("scp -t -p -- {}", quote(&dir)?),
            part: part.clone(),
            times,
            header,
            stall: self.stall,
            cancel: self.cancel.clone(),
            progress: self.progress.clone(),
            cut_after: self.cut_after.take(),
        };
        self.runtime.block_on(upload(&self.channels, job))?;
        let mut files = self.files();
        let published = files.rename(&part, &join(&name));
        if published.is_err() {
            self.runtime
                .block_on(remove_part(&self.channels, &part, self.stall));
        }
        published
    }

    /// Downloads the remote file `remote` to `local`: the bytes go to a part
    /// file next to `local`, which is flushed and renamed after the trailing
    /// `\0`.
    pub fn scp_download(
        &mut self,
        remote: &str,
        local: &Path,
        transfer_id: &str,
    ) -> Result<(), SftpFault> {
        let command = format!("scp -f -p -- {}", quote(remote)?);
        let leaf = local
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| other(format!("not a file path: {}", local.display())))?;
        let parent = local.parent().unwrap_or_else(|| Path::new(""));
        emuterra_fsutil::check_no_link_below(parent, local)
            .map_err(|error| other(format!("{}: {error}", local.display())))?;
        let part: PathBuf = local.with_file_name(Self::part_name(&leaf, transfer_id));
        let channels = self.channels.clone();
        let flusher = Arc::clone(&self.flusher);
        let renamer = Arc::clone(&self.renamer);
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        let stall = self.stall;
        let outcome = self.runtime.block_on(async {
            let mut wire = open(&channels, &command, stall, &cancel).await?;
            let mut decoder = Decoder::source();
            let mut buf = vec![0u8; CHUNK];
            wire.send(&[ACK]).await?;
            let mut times: Option<(u64, u64)> = None;
            let mut out: Option<File> = None;
            let mut mode = 0o644;
            let mut want = 0u64;
            let mut got = 0u64;
            loop {
                let event = next_event(&mut wire, &mut decoder, &mut buf)
                    .await?
                    .ok_or_else(|| other(CLOSED))?;
                match event {
                    Event::Warning(text) | Event::Fatal(text) => {
                        return Err(SftpFault::Refused(text))
                    }
                    Event::Times { mtime, atime } => {
                        times = Some((mtime, atime));
                        wire.send(&[ACK]).await?;
                    }
                    Event::FileHeader { mode: m, size, .. } => {
                        mode = m;
                        want = size;
                        let file = emuterra_fsutil::open_write_no_follow(&part, true, true)
                            .map_err(|e| other(format!("{}: {e}", part.display())))?;
                        out = Some(file);
                        wire.send(&[ACK]).await?;
                    }
                    Event::Data(bytes) => {
                        if cancelled(&cancel) {
                            return Err(other(CANCELLED));
                        }
                        let file = out.as_mut().ok_or_else(|| other("data without a header"))?;
                        file.write_all(&bytes)
                            .map_err(|e| other(format!("{}: {e}", part.display())))?;
                        got += bytes.len() as u64;
                        if let Some(report) = &progress {
                            report(got);
                        }
                    }
                    Event::DataEnd => break,
                    Event::Ack => return Err(other("the server sent an unexpected SCP record")),
                }
            }
            let file = out.ok_or_else(|| other("the server sent no file"))?;
            if got != want {
                return Err(other("the file ended before its declared size"));
            }
            if let Some((mtime, _)) = times {
                let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(mtime);
                file.set_modified(when)
                    .map_err(|e| other(format!("{}: {e}", part.display())))?;
            }
            drop(file);
            apply_mode(&part, mode).map_err(|e| other(format!("{}: {e}", part.display())))?;
            flusher
                .flush(&part)
                .map_err(|e| other(format!("{}: {e}", part.display())))?;
            renamer
                .rename(&part, local)
                .map_err(|e| other(format!("{}: {e}", local.display())))?;
            wire.send(&[ACK]).await?;
            wire.close().await;
            Ok(())
        });
        // Nothing resumes an SCP part file, so no failure leaves one behind.
        if outcome.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_remote_cases() {
        assert_eq!(split_remote("/a/b").unwrap(), ("/a".into(), "b".into()));
        assert_eq!(split_remote("/b").unwrap(), ("/".into(), "b".into()));
        assert_eq!(split_remote("b").unwrap(), (".".into(), "b".into()));
        assert!(split_remote("/a/..").is_err());
        assert!(split_remote("/").is_err());
    }

    #[test]
    fn the_part_name_follows_the_engine_rule() {
        let name = ScpBackend::part_name("x.bin", "id-1");
        assert!(name.starts_with("x.bin.emuterra-part-"));
        assert_eq!(name, ScpBackend::part_name("x.bin", "id-1"));
    }

    /// A wire to a server that never answers and never reads.
    fn silent(
        stall: Duration,
        cancel: Option<Arc<AtomicBool>>,
    ) -> (Wire<tokio::io::DuplexStream>, tokio::io::DuplexStream) {
        let (pipe, far) = tokio::io::duplex(8);
        (
            Wire {
                pipe,
                stall,
                cancel,
            },
            far,
        )
    }

    /// Waits for `work` no longer than the test is willing to.
    fn finished<T>(work: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                tokio::time::timeout(Duration::from_secs(5), work)
                    .await
                    .expect("the wait on the pipe never ended")
            })
    }

    #[test]
    fn a_read_that_never_answers_ends_after_the_stall_window() {
        let (mut wire, _far) = silent(Duration::from_millis(50), None);
        let mut decoder = Decoder::replies();
        let mut buf = [0u8; 16];
        let error = finished(expect_ack(&mut wire, &mut decoder, &mut buf)).unwrap_err();
        assert_eq!(error.sentence(), STALLED);
    }

    #[test]
    fn a_write_that_is_never_taken_ends_after_the_stall_window() {
        let (mut wire, _far) = silent(Duration::from_millis(50), None);
        let error = finished(wire.send(&[7; 64])).unwrap_err();
        assert_eq!(error.sentence(), STALLED);
    }

    #[test]
    fn a_cancel_ends_a_wait_at_once() {
        let flag = Arc::new(AtomicBool::new(false));
        let (mut wire, _far) = silent(Duration::from_secs(3600), Some(flag.clone()));
        let setter = std::thread::spawn(move || {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        let mut buf = [0u8; 16];
        let error = finished(wire.read(&mut buf)).unwrap_err();
        setter.join().unwrap();
        assert_eq!(error.sentence(), CANCELLED);
    }

    /// A server that records the commands it is given. `scp -t` acknowledges
    /// everything; any other command ends at once.
    #[derive(Default)]
    struct FakeServer {
        seen: std::sync::Mutex<Vec<String>>,
    }

    impl Exec for FakeServer {
        type Pipe = tokio::io::DuplexStream;

        async fn exec(&self, command: &str) -> Result<Self::Pipe, String> {
            self.seen.lock().unwrap().push(command.to_string());
            let (near, mut far) = tokio::io::duplex(1 << 16);
            if command.starts_with("scp -t") {
                tokio::spawn(async move {
                    let mut taken = [0u8; 4096];
                    far.write_all(&[ACK; 4]).await.unwrap();
                    while far.read(&mut taken).await.is_ok_and(|n| n > 0) {}
                });
            }
            Ok(near)
        }
    }

    /// An upload that fails takes its part file back off the server.
    #[test]
    fn a_failed_upload_removes_its_part_file() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("x.bin");
        std::fs::write(&local, vec![1u8; 3 * CHUNK]).unwrap();
        for cancel in [None, Some(Arc::new(AtomicBool::new(false)))] {
            let server = FakeServer::default();
            // With a flag, the transfer is cancelled after its first chunk;
            // without one, the connection is cut there.
            let flag = cancel.clone();
            let progress: Option<Progress> = flag.map(|flag| {
                Arc::new(move |_| flag.store(true, std::sync::atomic::Ordering::Relaxed))
                    as Progress
            });
            let job = Upload {
                local: &local,
                file: File::open(&local).unwrap(),
                size: 3 * CHUNK as u64,
                command: "scp -t -p -- '/srv'".to_string(),
                part: "/srv/x.bin.emuterra-part-1".to_string(),
                times: Vec::new(),
                header: Vec::new(),
                stall: Duration::from_secs(5),
                cut_after: cancel.is_none().then_some(1),
                cancel,
                progress,
            };
            let error = finished(upload(&server, job)).unwrap_err();
            assert!(
                error.sentence() == CANCELLED || error.sentence() == "the connection was cut",
                "the first error is kept: {error:?}"
            );
            assert_eq!(
                server.seen.lock().unwrap().last().map(String::as_str),
                Some("rm -f -- '/srv/x.bin.emuterra-part-1'")
            );
        }
    }

    /// A runner whose command does not end until the test lets go of it.
    struct Stuck(std::sync::mpsc::Receiver<()>);

    impl ExecRunner for Stuck {
        fn run(&mut self, _command: &str) -> Result<ExecOutput, SftpFault> {
            let _ = self.0.recv();
            Ok(ExecOutput::default())
        }
    }

    /// The answer to a command that never ends, within what the test waits.
    fn stuck_command(stall: Duration, cancel: Option<Arc<AtomicBool>>) -> String {
        let (release, held) = std::sync::mpsc::channel();
        let mut runner = Bounded {
            inner: Arc::new(Mutex::new(Stuck(held))),
            stall,
            cancel,
        };
        let (answer, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || answer.send(runner.run("mv -f -- 'a' 'b'")));
        let outcome = answered.recv_timeout(Duration::from_secs(5));
        drop(release);
        outcome
            .expect("the command was still being waited for")
            .unwrap_err()
            .sentence()
    }

    #[test]
    fn a_command_that_never_ends_is_bounded_by_the_stall_window() {
        assert_eq!(stuck_command(Duration::from_millis(50), None), STALLED);
    }

    #[test]
    fn a_cancel_ends_the_wait_for_a_command() {
        let flag = Some(Arc::new(AtomicBool::new(true)));
        assert_eq!(stuck_command(Duration::from_secs(3600), flag), CANCELLED);
    }
}
