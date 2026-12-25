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
//!   it with one `mv -f` after the last ack — a cut transfer leaves only the
//!   part file;
//! * a download writes `<name>.emuterra-part-<token>` next to the local
//!   destination, flushes it ([`Flusher`]) and renames it ([`Renamer`]).
//!
//! The local part file is **never** named after what the server sent: the
//! decoder refuses a header name with a separator, `.` or `..`, and the name is
//! not used for a path at all.
//!
//! There is no resume: [`ScpBackend::resume`] always refuses, in words.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_sshcore::sync_session::{ChannelStream, SessionChannels};
use emuterra_sshfs::backend::{Flusher, SyncToDisk};
use emuterra_sshfs::scp_proto::{encode_file_header, encode_times, Decoder, Event, ACK};
use emuterra_sshfs::{OsRenamer, Renamer};
use emuterra_transfer::transfer_token;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::files::ScpFiles;
use super::quote_path as quote;
use crate::sftp::{RemoteFiles, SftpFault};

/// What a resume request is answered with.
pub const CANNOT_RESUME: &str =
    "SCP cannot resume a transfer: the file is sent again from the start";

const CHUNK: usize = 32 * 1024;

type Pipe = ChannelStream;

/// The sentence of a transfer stopped by its cancel flag.
pub const CANCELLED: &str = "the transfer was cancelled";

fn cancelled(flag: &Option<Arc<std::sync::atomic::AtomicBool>>) -> bool {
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

/// Reads until the decoder yields an event; `None` when the stream ended.
async fn next_event(
    pipe: &mut Pipe,
    decoder: &mut Decoder,
    buf: &mut [u8],
) -> Result<Option<Event>, SftpFault> {
    loop {
        match decoder.next_event() {
            Ok(Some(event)) => return Ok(Some(event)),
            Ok(None) => {}
            Err(error) => return Err(other(error.to_string())),
        }
        let n = pipe
            .read(buf)
            .await
            .map_err(|e| other(format!("the SCP channel failed: {e}")))?;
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
async fn expect_ack(
    pipe: &mut Pipe,
    decoder: &mut Decoder,
    buf: &mut [u8],
) -> Result<(), SftpFault> {
    match next_event(pipe, decoder, buf).await? {
        Some(Event::Ack) => Ok(()),
        Some(Event::Warning(text) | Event::Fatal(text)) => Err(SftpFault::Refused(text)),
        Some(_) => Err(other("the server sent an unexpected SCP record")),
        None => Err(other(CLOSED)),
    }
}

async fn send(pipe: &mut Pipe, bytes: &[u8]) -> Result<(), SftpFault> {
    pipe.write_all(bytes)
        .await
        .map_err(|e| other(format!("the SCP channel failed: {e}")))?;
    pipe.flush()
        .await
        .map_err(|e| other(format!("the SCP channel failed: {e}")))
}

/// The SCP transfer backend over a session's own connection.
pub struct ScpBackend {
    channels: SessionChannels,
    runtime: tokio::runtime::Runtime,
    flusher: Arc<dyn Flusher>,
    renamer: Arc<dyn Renamer>,
    cut_after: Option<u64>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    progress: Option<Progress>,
}

/// The callback that receives the bytes done so far, once per chunk.
pub type Progress = Arc<dyn Fn(u64) + Send + Sync>;

impl ScpBackend {
    /// Over the exec channels of an open session.
    pub fn new(channels: SessionChannels) -> Self {
        Self {
            channels,
            runtime: tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime"),
            flusher: Arc::new(SyncToDisk),
            renamer: Arc::new(OsRenamer),
            cut_after: None,
            cancel: None,
            progress: None,
        }
    }

    /// A callback given the bytes done so far after every chunk of an upload
    /// or a download (the queue worker turns it into row progress).
    pub fn with_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    /// Replaces (or removes) the progress callback between files.
    pub fn set_progress(&mut self, progress: Option<Progress>) {
        self.progress = progress;
    }

    /// A flag checked between chunks: when it is set, an upload stops and
    /// leaves only its part file on the server, and a download removes its
    /// local part file; either way the call returns [`CANCELLED`].
    pub fn with_cancel(mut self, flag: Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }

    fn cancelled(&self) -> bool {
        cancelled(&self.cancel)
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
        let mut file = File::open(local).map_err(|e| other(format!("{}: {e}", local.display())))?;
        let meta = file
            .metadata()
            .map_err(|e| other(format!("{}: {e}", local.display())))?;
        let times = encode_times(secs(meta.modified()), secs(meta.accessed()));
        let header = encode_file_header(local_mode(&meta), meta.len(), &part)
            .map_err(|e| other(e.to_string()))?;
        let command = format!("scp -t -p -- {}", quote(&dir)?);
        let channels = self.channels.clone();
        let cut_after = self.cut_after.take();
        let cancel = self.cancel.clone();
        let progress = self.progress.clone();
        let size = meta.len();
        self.runtime.block_on(async {
            let mut pipe = channels
                .open_exec(&command)
                .await
                .map_err(|e| other(format!("the command could not run: {e}")))?;
            let mut decoder = Decoder::replies();
            let mut buf = vec![0u8; CHUNK];
            expect_ack(&mut pipe, &mut decoder, &mut buf).await?;
            send(&mut pipe, &times).await?;
            expect_ack(&mut pipe, &mut decoder, &mut buf).await?;
            send(&mut pipe, &header).await?;
            expect_ack(&mut pipe, &mut decoder, &mut buf).await?;
            let mut sent = 0u64;
            let mut chunk = vec![0u8; CHUNK];
            while sent < size {
                if cancelled(&cancel) {
                    return Err(other(CANCELLED));
                }
                let want = chunk.len().min((size - sent) as usize);
                file.read_exact(&mut chunk[..want])
                    .map_err(|e| other(format!("{}: {e}", local.display())))?;
                send(&mut pipe, &chunk[..want]).await?;
                sent += want as u64;
                if let Some(report) = &progress {
                    report(sent);
                }
                if cut_after.is_some_and(|limit| sent >= limit) {
                    return Err(other("the connection was cut"));
                }
            }
            send(&mut pipe, &[0]).await?;
            expect_ack(&mut pipe, &mut decoder, &mut buf).await?;
            let _ = pipe.shutdown().await;
            Ok::<(), SftpFault>(())
        })?;
        let join = |leaf: &str| {
            if dir == "/" {
                format!("/{leaf}")
            } else {
                format!("{dir}/{leaf}")
            }
        };
        let mut files = ScpFiles::over(self.channels.clone());
        files.rename(&join(&part), &join(&name))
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
        let outcome = self.runtime.block_on(async {
            let mut pipe = channels
                .open_exec(&command)
                .await
                .map_err(|e| other(format!("the command could not run: {e}")))?;
            let mut decoder = Decoder::source();
            let mut buf = vec![0u8; CHUNK];
            send(&mut pipe, &[ACK]).await?;
            let mut times: Option<(u64, u64)> = None;
            let mut out: Option<File> = None;
            let mut mode = 0o644;
            let mut want = 0u64;
            let mut got = 0u64;
            loop {
                let event = next_event(&mut pipe, &mut decoder, &mut buf)
                    .await?
                    .ok_or_else(|| other(CLOSED))?;
                match event {
                    Event::Warning(text) | Event::Fatal(text) => {
                        return Err(SftpFault::Refused(text))
                    }
                    Event::Times { mtime, atime } => {
                        times = Some((mtime, atime));
                        send(&mut pipe, &[ACK]).await?;
                    }
                    Event::FileHeader { mode: m, size, .. } => {
                        mode = m;
                        want = size;
                        let file = emuterra_fsutil::open_write_no_follow(&part, true, true)
                            .map_err(|e| other(format!("{}: {e}", part.display())))?;
                        out = Some(file);
                        send(&mut pipe, &[ACK]).await?;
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
            send(&mut pipe, &[ACK]).await?;
            let _ = pipe.shutdown().await;
            Ok(())
        });
        if outcome.is_err() && self.cancelled() {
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
}
