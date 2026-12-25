//! The SFTP client: the request-id table, the pipelining and the twenty
//! operations.
//!
//! ## What the client is
//!
//! The codec ([`crate::codec`]) turns bytes into packets and back. The client
//! is the part that **talks**: it numbers the requests, keeps the table of
//! the ones that are waiting, and hands each answer to the request it
//! answers.
//!
//! ## The rule that shapes everything here: a reply is matched by its id
//!
//! SFTP servers **may** answer out of order — the protocol says so, and
//! OpenSSH's own server does it when it can. A client that matched the
//! answers by **arrival order** would give every caller the wrong answer
//! the moment a server pipelines, and the failure would be silent: a `stat`
//! would answer with another file's attributes, and a `read` with another
//! file's bytes.
//!
//! So every request carries an id, every answer carries the id of the
//! request it answers, and the client looks the answer up **by that id**
//! ([`Shared::pending`]). The test that proves it is
//! `replies_out_of_order_reach_their_requests`: the test server answers a
//! batch of sixteen in the reverse order, and every caller still gets its
//! own answer.
//!
//! ## The pipeline depth is a ceiling, not a number
//!
//! At most `transfer.pipeline_depth` requests are in flight at any moment.
//! That is not a wish: the depth is a **semaphore**, and a request takes a
//! permit before it is written and gives it back when its answer arrives. A
//! caller that issues a hundred requests at once therefore has four (the
//! schema's default) on the wire and the other ninety-six waiting for a
//! permit — and the server never sees more than the depth.
//!
//! ## The stream
//!
//! The client takes a **byte stream**: `S: AsyncRead + AsyncWrite`. It does
//! not know about SSH, it does not know about `russh`, and it does not open a
//! socket. The channel is opened in `emuterra-core` and handed over.
//!
//! The stream is **split**: one half is read by the reader task, the other
//! half is written by the callers. A reply is therefore read while another
//! request is being written, which is what makes the pipelining possible
//! at all.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::{oneshot, watch, Mutex, Semaphore};

use crate::codec::{
    decode_payload, looks_like_text, text_sample, CodecError, NameEntry, OpenFlags, Packet,
    Request, Response, StatusCode, PROTOCOL_VERSION, TEXT_SAMPLE_CHARS,
};
use crate::{Attrs, Handle, RemotePath, SftpLimits};

/// The name of OpenSSH's extension that tells the client the server's
/// limits.
pub const LIMITS_EXTENSION: &str = "limits@openssh.com";
/// The name of OpenSSH's extension that renames over an existing file.
pub const POSIX_RENAME_EXTENSION: &str = "posix-rename@openssh.com";
/// The name of OpenSSH's extension that copies bytes between two handles on
/// the server; it has no `@openssh.com` suffix.
pub const COPY_DATA_EXTENSION: &str = "copy-data";
/// The name of OpenSSH's extension that reports the capacity of a file
/// system.
pub const STATVFS_EXTENSION: &str = "statvfs@openssh.com";
/// The name of OpenSSH's extension that flushes an open handle.
pub const FSYNC_EXTENSION: &str = "fsync@openssh.com";

/// Which window ran out.
///
/// The three windows are the schema's (`transfer.timeout.connect_ms`,
/// `transfer.timeout.idle_ms` and `transfer.timeout.stall_ms`), and the
/// fault names **which** of them fired — because the answer to "the server
/// stopped answering" is a number in the settings, and the number is
/// different for each window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutKind {
    /// The handshake was not answered.
    ///
    /// The window is `transfer.timeout.connect_ms`: the client opened the
    /// session and the server never said which version it speaks.
    Connect,
    /// The server did not answer the request in the idle window.
    ///
    /// The window is `transfer.timeout.idle_ms`: this request had to be
    /// answered and it was not.
    Idle,
    /// The server stopped showing progress in the stall window.
    ///
    /// The window is `transfer.timeout.stall_ms`: the server had to show
    /// some sign of life and it did not.
    Stall,
}

/// What went wrong.
#[derive(Debug)]
pub enum SftpError {
    /// The server refused the request.
    ///
    /// The code is the protocol's own, and the message is the server's own
    /// sentence — the client does not translate it, because a server that
    /// says *"No space left on device"* means something a person can act
    /// on and a translated *"the write failed"* does not.
    Status {
        /// The protocol's code.
        code: StatusCode,
        /// The server's sentence.
        message: String,
    },
    /// The stream failed.
    Io(std::io::Error),
    /// A packet could not be read.
    Codec(CodecError),
    /// The answer was not the kind this operation expects.
    ///
    /// A server that answers a `stat` with a handle is not broken in a way
    /// the client can repair, and guessing would be worse than saying so.
    Unexpected(String),
    /// The server does not offer the extension this operation needs.
    NotAdvertised(String),
    /// The request was larger than the client is allowed to send.
    TooLarge {
        /// The size of the request.
        len: usize,
        /// The size the client allows.
        limit: usize,
    },
    /// The stream ended before the answer came.
    Closed,
    /// The server stopped answering, and the window that ran out is named.
    ///
    /// The fault is **named** and not a sentence: the retry policy's
    /// backoff has to be able to act on it, and the window it was waiting
    /// for has to be answerable by the program and not only by a person
    /// reading the text.
    Timeout {
        /// Which window ran out.
        kind: TimeoutKind,
        /// How long the client waited.
        after: Duration,
    },
    /// The server answered with **text** instead of speaking SFTP.
    ///
    /// A `ForceCommand`, a login script that prints a banner, or a shell
    /// that ignores the subsystem request: the bytes that came are prose,
    /// and the first four of them were read as the length of a packet.
    ///
    /// The sample is what the server sent — **sanitised**, and cut — so a
    /// person can read what the server said instead of a number.
    NotSftp {
        /// What the server sent.
        sample: String,
    },
    /// The listing was cut at the limit and the caller cannot carry a cut.
    ///
    /// The client refuses a cut listing to a caller that cannot say "this
    /// is part of the directory" — a caller that acted on a part of a
    /// listing would act on a directory it has not really seen. A caller
    /// that can carry the cut asks for [`SftpClient::listdir_cut`].
    ListingTruncated {
        /// How many entries the listing held.
        shown: usize,
        /// The limit it was cut at.
        limit: usize,
    },
}

impl fmt::Display for SftpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The **code and the sentence**, both: a server that refuses says
            // which fault it is in the protocol's own word and in its own
            // message, and a person reading the pane can act on either.
            Self::Status { code, message } => {
                if message.is_empty() {
                    write!(
                        f,
                        "the server refused the request: {} ({})",
                        code.protocol_name(),
                        code.to_u32()
                    )
                } else {
                    write!(
                        f,
                        "the server refused the request: {} ({}): {message}",
                        code.protocol_name(),
                        code.to_u32()
                    )
                }
            }
            Self::Io(error) => write!(f, "the stream failed: {error}"),
            Self::Codec(error) => write!(f, "the packet could not be read: {error}"),
            Self::Unexpected(what) => write!(f, "the answer was not the expected one: {what}"),
            Self::NotAdvertised(name) => {
                write!(f, "the server does not offer the extension {name}")
            }
            Self::TooLarge { len, limit } => {
                write!(f, "the request is {len} bytes, above the limit of {limit}")
            }
            Self::Closed => write!(f, "the stream ended before the answer came"),
            Self::NotSftp { sample } => {
                write!(f, "the server answered with text instead of SFTP: {sample}")
            }
            Self::Timeout { kind, after } => match kind {
                TimeoutKind::Connect => write!(
                    f,
                    "the server did not answer the handshake within the connect window of {} ms",
                    after.as_millis()
                ),
                TimeoutKind::Idle => write!(
                    f,
                    "the server stopped answering within the idle window of {} ms",
                    after.as_millis()
                ),
                TimeoutKind::Stall => write!(
                    f,
                    "the server stopped answering within the stall window of {} ms",
                    after.as_millis()
                ),
            },
            Self::ListingTruncated { shown, limit } => write!(
                f,
                "the directory has more than {limit} entries and the listing was cut at {shown}"
            ),
        }
    }
}

impl std::error::Error for SftpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Codec(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CodecError> for SftpError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl From<std::io::Error> for SftpError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// A directory's children, and whether the listing was cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// The children, in the order the server sent them.
    ///
    /// `.` and `..` and the repeats are left out.
    pub entries: Vec<NameEntry>,
    /// Whether the listing was **cut** at `transfer.file_list_limit`.
    ///
    /// The server may have had more entries than the client shows: the
    /// client stopped reading at the limit, because holding the rest is
    /// the thing the limit exists to prevent. A listing that says it was
    /// cut is not a lie about the directory — it is a lie about how much of
    /// it was read, and it says so.
    pub truncated: bool,
}

/// What the server said about itself in its `VERSION` packet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerVersion {
    /// The protocol version the server speaks.
    pub version: u32,
    /// The extensions the server offers, in the order it offered them.
    pub extensions: Vec<(String, Vec<u8>)>,
}

impl ServerVersion {
    /// Whether the server offers an extension.
    pub fn supports(&self, name: &str) -> bool {
        self.extensions.iter().any(|(offered, _)| offered == name)
    }

    /// The data beside an extension's name — the version string, usually.
    pub fn extension(&self, name: &str) -> Option<&[u8]> {
        self.extensions
            .iter()
            .find(|(offered, _)| offered == name)
            .map(|(_, data)| data.as_slice())
    }
}

/// The numbers the client works under.
///
/// The three of them are the schema's: the packet bound, the depth of the
/// pipeline and the size of one request. The client's **own** copy of the
/// default does not exist — [`ClientConfig::from_settings`] reads the
/// schema, and the server's `limits@openssh.com` may lower the request size
/// further.
///
/// They are plain numbers here: the schema is read **once**, at the door
/// ([`ClientConfig::from_settings`]), and the client's request path never
/// reads the schema and never learns a key's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientConfig {
    /// The largest packet that may be read, in bytes.
    pub max_packet_bytes: usize,
    /// How many requests may be in flight at once.
    pub pipeline_depth: usize,
    /// The largest request that may be sent, in bytes.
    pub request_bytes: usize,
    /// The largest read that may be asked for, in bytes.
    ///
    /// It starts as the request size and is lowered by the server's
    /// `limits@openssh.com` when the server says what it can take.
    pub max_read_bytes: usize,
    /// How long the handshake may take.
    ///
    /// It comes from `transfer.timeout.connect_ms`. Zero means **no
    /// window**: the handshake waits for ever.
    pub connect_timeout: Duration,
    /// How long the server has to answer one request.
    ///
    /// It comes from `transfer.timeout.idle_ms`, whose schema says
    /// *"0 = no timeout"*. Zero means no window.
    pub idle_timeout: Duration,
    /// How long the server has to show any sign of life.
    ///
    /// It comes from `transfer.timeout.stall_ms`. Zero means no window.
    pub stall_timeout: Duration,
    /// How many entries one listing may hold.
    ///
    /// It comes from `transfer.file_list_limit`, the same row limit the
    /// directory cache holds. Zero means **no limit**.
    pub list_limit: usize,
}

impl ClientConfig {
    /// Reads the configuration out of the settings.
    pub fn from_settings(settings: &emuterra_session::Settings) -> Self {
        Self::from_limits(SftpLimits::from_settings(settings))
    }

    /// The configuration as the limits carry it.
    pub fn from_limits(limits: SftpLimits) -> Self {
        Self {
            max_packet_bytes: limits.max_packet_bytes,
            pipeline_depth: limits.pipeline_depth,
            request_bytes: limits.request_bytes,
            max_read_bytes: limits.request_bytes,
            connect_timeout: limits.connect_timeout,
            idle_timeout: limits.idle_timeout,
            stall_timeout: limits.stall_timeout,
            list_limit: super::capped_rows(limits.list_limit),
        }
    }

    /// The window one request may take, and the fault it raises.
    ///
    /// The two windows are **two deadlines and the smaller one governs**:
    /// the idle window is how long the server has to answer *this* request,
    /// and the stall window is how long it has to show *any* sign of life —
    /// and an answer is a sign of life. So a request that is not answered
    /// within the smaller of the two raises the fault that names that
    /// window, and with the shipped defaults (idle 30 s, stall 15 s) a
    /// server that stops answering fails in **15 s**, inside the stall
    /// window.
    ///
    /// A window of zero means **no deadline** (the schema says so), but an
    /// in-flight request still accepts an explicit cancellation when its
    /// owner closes the Files pane.
    pub fn request_window(&self) -> Option<(Duration, TimeoutKind)> {
        let idle = self.idle_timeout;
        let stall = self.stall_timeout;
        match (idle.is_zero(), stall.is_zero()) {
            (true, true) => None,
            (true, false) => Some((stall, TimeoutKind::Stall)),
            (false, true) => Some((idle, TimeoutKind::Idle)),
            (false, false) => {
                if stall <= idle {
                    Some((stall, TimeoutKind::Stall))
                } else {
                    Some((idle, TimeoutKind::Idle))
                }
            }
        }
    }
}

/// The state every request shares.
struct Shared<S> {
    /// The writing half of the stream.
    write: Mutex<WriteHalf<S>>,
    /// The requests that are waiting for an answer, **by id**.
    pending: Mutex<HashMap<u32, oneshot::Sender<Result<Response, SftpError>>>>,
    /// The permits of the pipeline: one per request that may be in flight.
    permits: Semaphore,
    /// The number of the next request.
    ///
    /// It is in the **shared** state and not in the client, because a
    /// cloned client that numbered its own requests would hand out the
    /// same id twice — and two requests with one id are two requests of
    /// which only one can be answered.
    next_id: AtomicU32,
    /// The bounds the client works under.
    config: ClientConfig,
    /// What the server said about itself.
    server: ServerVersion,
    /// A session-wide signal that wakes requests even when both timeout
    /// windows are disabled.
    cancelled: watch::Sender<bool>,
    /// Set by the reader task, under the `pending` lock, when the stream's
    /// read half is gone: a request that is registered after that can never
    /// be answered and is refused instead of waiting.
    closed: AtomicBool,
}

/// Takes a request's id out of the pending table when the request's future
/// ends **or is dropped**, so a cancelled caller leaks no entry.
struct PendingGuard<S: Send + 'static> {
    shared: Arc<Shared<S>>,
    id: u32,
}

impl<S: Send + 'static> Drop for PendingGuard<S> {
    fn drop(&mut self) {
        if let Ok(mut pending) = self.shared.pending.try_lock() {
            pending.remove(&self.id);
        } else if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let shared = Arc::clone(&self.shared);
            let id = self.id;
            runtime.spawn(async move {
                shared.pending.lock().await.remove(&id);
            });
        }
    }
}

/// The SFTP client.
///
/// It is cheap to clone and every operation takes `&self`, so **many
/// requests may be in flight at once** — that is the pipelining, and the
/// depth that bounds it is the semaphore inside.
pub struct SftpClient<S> {
    shared: Arc<Shared<S>>,
}

impl<S> Clone for SftpClient<S> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl<S> SftpClient<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// Opens a session: the handshake, the limits and the reader.
    ///
    /// The handshake is three steps, in this order:
    ///
    /// 1. the client sends `INIT` with the version it speaks;
    /// 2. the server answers with `VERSION`, its version and the
    ///    extensions it offers;
    /// 3. **if the server offers `limits@openssh.com`**, the client asks
    ///    for the limits and lowers its own request size to what the
    ///    server can take. A server that does not offer it leaves the
    ///    client's own `transfer.request_kb` in force.
    ///
    /// The whole handshake is bounded by `transfer.timeout.connect_ms`: a
    /// server that accepts the connection and never says which version it
    /// speaks is a **named fault** and not a caller that waits for ever.
    /// A window of zero means no window.
    ///
    /// The answer is the client and what the server said about itself.
    pub async fn start(
        stream: S,
        config: ClientConfig,
    ) -> Result<(Self, ServerVersion), SftpError> {
        let window = config.connect_timeout;
        if window.is_zero() {
            return Self::handshake(stream, config).await;
        }
        match tokio::time::timeout(window, Self::handshake(stream, config)).await {
            Ok(result) => result,
            Err(_) => Err(SftpError::Timeout {
                kind: TimeoutKind::Connect,
                after: window,
            }),
        }
    }

    /// The handshake itself: the opening packet, the server's answer and
    /// the server's limits.
    async fn handshake(
        stream: S,
        mut config: ClientConfig,
    ) -> Result<(Self, ServerVersion), SftpError> {
        let (mut reader, mut writer) = tokio::io::split(stream);

        // 1. the opening packet.
        let init = Packet::Request(Request::Init {
            version: PROTOCOL_VERSION,
        });
        write_packet(&mut writer, &init).await?;

        // 2. the server's answer.
        let packet = read_one(&mut reader, config.max_packet_bytes).await?;
        let server = match packet {
            Packet::Response(Response::Version {
                version,
                extensions,
            }) => ServerVersion {
                version,
                extensions,
            },
            other => {
                return Err(SftpError::Unexpected(format!(
                    "the server's first packet is not a VERSION: {other:?}"
                )))
            }
        };

        // 3. the server's limits, if it offers them.
        if server.supports(LIMITS_EXTENSION) {
            let request = Packet::Request(Request::Extended {
                id: 0,
                name: LIMITS_EXTENSION.to_string(),
                args: Vec::new(),
            });
            write_packet(&mut writer, &request).await?;
            let reply = read_one(&mut reader, config.max_packet_bytes).await?;
            match reply {
                Packet::Response(Response::ExtendedReply { data, .. }) => {
                    if let Some(limits) = ServerLimits::decode(&data) {
                        config.request_bytes =
                            config.request_bytes.min(limits.max_write_length as usize);
                        config.max_read_bytes =
                            config.max_read_bytes.min(limits.max_read_length as usize);
                    }
                }
                other => {
                    return Err(SftpError::Unexpected(format!(
                        "the answer to the limits request is not a reply: {other:?}"
                    )))
                }
            }
        }
        // A request of zero bytes would be a request that carries nothing;
        // the server's own limits are a ceiling and never a floor.
        config.request_bytes = config.request_bytes.max(1);
        config.max_read_bytes = config.max_read_bytes.max(1);

        let (cancelled, _) = watch::channel(false);
        let shared = Arc::new(Shared {
            write: Mutex::new(writer),
            pending: Mutex::new(HashMap::new()),
            permits: Semaphore::new(config.pipeline_depth.max(1)),
            next_id: AtomicU32::new(1),
            config,
            server: server.clone(),
            cancelled,
            closed: AtomicBool::new(false),
        });

        // The reader task: it owns the reading half and answers the
        // requests **by id**.
        let reader_shared = Arc::clone(&shared);
        tokio::spawn(async move {
            read_loop(reader, reader_shared).await;
        });

        Ok((Self { shared }, server))
    }

    /// What the server said about itself.
    pub fn server(&self) -> &ServerVersion {
        &self.shared.server
    }

    /// Cancels in-flight requests. Used when the Files pane that owns this
    /// client is closed, including when the user disabled both deadlines.
    pub fn cancel_pending(&self) {
        self.shared.cancelled.send_replace(true);
    }

    /// The configuration the client works under.
    pub fn config(&self) -> &ClientConfig {
        &self.shared.config
    }

    /// How many requests are in flight right now.
    ///
    /// It is a number a person can watch: the depth is the ceiling, and
    /// this is what is under it.
    pub fn in_flight(&self) -> usize {
        let depth = self.shared.config.pipeline_depth;
        let available = self.shared.permits.available_permits();
        depth.saturating_sub(available)
    }

    /// Sends one request and waits for its answer.
    async fn call(&self, build: impl FnOnce(u32) -> Request) -> Result<Response, SftpError> {
        // The permit is taken **before** the request is written and given
        // back when the answer arrives: that is the pipeline depth, and it
        // is a ceiling the client keeps and not a number the caller
        // promises.
        let _permit = self
            .shared
            .permits
            .acquire()
            .await
            .map_err(|_| SftpError::Closed)?;

        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        {
            let mut pending = self.shared.pending.lock().await;
            // The reader sets `closed` under this same lock, so a request
            // is either refused here or drained by the reader — it never
            // waits for an answer that cannot come.
            if self.shared.closed.load(Ordering::Acquire) {
                return Err(SftpError::Closed);
            }
            pending.insert(id, sender);
        }
        let _guard = PendingGuard {
            shared: Arc::clone(&self.shared),
            id,
        };

        // The packet is written by a task of its own: a caller that is
        // dropped half-way (select, timeout, abort) must not leave half a
        // packet in the stream, which would misframe every later request.
        let bytes = Packet::Request(build(id)).encode();
        let shared = Arc::clone(&self.shared);
        let write = tokio::spawn(async move {
            let mut writer = shared.write.lock().await;
            writer.write_all(&bytes).await?;
            writer.flush().await
        });
        match write.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(SftpError::Io(error)),
            Err(_) => return Err(SftpError::Closed),
        }

        // The wait for the answer is **bounded**: the window is the
        // smaller of the idle window and the stall window, and it names
        // itself in the fault it raises. A server that stops answering is
        // a named fault and not a caller that waits for ever — and the
        // request is taken out of the table, so the reader does not answer
        // a caller that timed out or whose owner cancelled it.
        let window = self.shared.config.request_window();
        let mut cancelled = self.shared.cancelled.subscribe();
        let response = tokio::select! {
            result = async move {
                match window {
                    Some((window, kind)) => match tokio::time::timeout(window, receiver).await {
                        Ok(received) => answer(received),
                        Err(_) => Err(SftpError::Timeout { kind, after: window }),
                    },
                    None => answer(receiver.await),
                }
            } => result,
            _ = async move {
                if *cancelled.borrow() {
                    return;
                }
                let _ = cancelled.changed().await;
            } => Err(SftpError::Closed),
        };
        self.shared.pending.lock().await.remove(&id);
        response
    }

    /// The attributes of a path, **following** a symbolic link.
    pub async fn stat(&self, path: &RemotePath) -> Result<Attrs, SftpError> {
        let response = self
            .call(|id| Request::Stat {
                id,
                path: path.clone(),
            })
            .await?;
        expect_attrs(response)
    }

    /// The attributes of a path, **without** following a symbolic link.
    pub async fn lstat(&self, path: &RemotePath) -> Result<Attrs, SftpError> {
        let response = self
            .call(|id| Request::Lstat {
                id,
                path: path.clone(),
            })
            .await?;
        expect_attrs(response)
    }

    /// The attributes of an open handle.
    pub async fn fstat(&self, handle: &Handle) -> Result<Attrs, SftpError> {
        let response = self
            .call(|id| Request::Fstat {
                id,
                handle: handle.clone(),
            })
            .await?;
        expect_attrs(response)
    }

    /// Sets the attributes of a path.
    pub async fn setstat(&self, path: &RemotePath, attrs: &Attrs) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Setstat {
                id,
                path: path.clone(),
                attrs: attrs.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Sets the attributes of an open handle.
    pub async fn fsetstat(&self, handle: &Handle, attrs: &Attrs) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Fsetstat {
                id,
                handle: handle.clone(),
                attrs: attrs.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// The canonical form of a path.
    ///
    /// The answer is a `NAME` with **one** entry — that is what the draft
    /// says and what OpenSSH's server sends.
    pub async fn realpath(&self, path: &RemotePath) -> Result<RemotePath, SftpError> {
        let response = self
            .call(|id| Request::Realpath {
                id,
                path: path.clone(),
            })
            .await?;
        match refusal_of(response)? {
            Response::Name { names, .. } => match names.into_iter().next() {
                Some(entry) => Ok(entry.name),
                None => Err(SftpError::Unexpected(
                    "the canonical path came back empty".to_string(),
                )),
            },
            other => Err(unexpected("NAME", &other)),
        }
    }

    /// Opens a directory and returns its handle.
    pub async fn opendir(&self, path: &RemotePath) -> Result<Handle, SftpError> {
        let response = self
            .call(|id| Request::Opendir {
                id,
                path: path.clone(),
            })
            .await?;
        match refusal_of(response)? {
            Response::Handle { handle, .. } => Ok(handle),
            other => Err(unexpected("HANDLE", &other)),
        }
    }

    /// Reads the next entries of an open directory.
    ///
    /// `Ok(None)` is the **end of the directory** — the protocol's `EOF`
    /// status, which is not an error and not an empty listing.
    pub async fn readdir(&self, handle: &Handle) -> Result<Option<Vec<NameEntry>>, SftpError> {
        let response = self
            .call(|id| Request::Readdir {
                id,
                handle: handle.clone(),
            })
            .await?;
        match refusal_of(response)? {
            Response::Name { names, .. } => Ok(Some(names)),
            Response::Status {
                code: StatusCode::Eof,
                ..
            } => Ok(None),
            other => Err(unexpected("NAME", &other)),
        }
    }

    /// Lists a directory: every entry, with `.` and `..` and the repeats
    /// left out.
    ///
    /// A listing that showed them would show a directory with a file called
    /// `.` in it.
    ///
    /// A listing that was **cut** at `transfer.file_list_limit` is
    /// **refused** here with a named fault: this method cannot tell a whole
    /// listing from a part of one, and a caller that acted on a part of
    /// one would act on a directory it has not really seen. A caller that
    /// can carry the cut asks for [`SftpClient::listdir_cut`].
    pub async fn listdir(&self, path: &RemotePath) -> Result<Vec<NameEntry>, SftpError> {
        let listing = self.listdir_cut(path).await?;
        if listing.truncated {
            return Err(SftpError::ListingTruncated {
                shown: listing.entries.len(),
                limit: super::capped_rows(self.shared.config.list_limit),
            });
        }
        Ok(listing.entries)
    }

    /// Lists a directory and says whether the listing was cut.
    ///
    /// The listing is **cut** at `transfer.file_list_limit` — the same row
    /// limit the directory cache holds. The client stops reading there,
    /// because holding the rest is the thing the limit exists to prevent,
    /// and the answer says so: `truncated` is true and the server may have
    /// had more entries than the client shows.
    ///
    /// The listing is also bounded in **time**: a server that answers every
    /// request and never makes progress is stopped by the stall window
    /// (`transfer.timeout.stall_ms`), because a listing that goes on for
    /// ever is the same fault as one that is never answered.
    pub async fn listdir_cut(&self, path: &RemotePath) -> Result<Listing, SftpError> {
        let handle = self.opendir(path).await?;
        let limit = super::capped_rows(self.shared.config.list_limit);
        let stall = self.shared.config.stall_timeout;
        let mut entries: Vec<NameEntry> = Vec::new();
        let mut seen: std::collections::HashSet<Vec<u8>> = std::collections::HashSet::new();
        let mut truncated = false;
        let mut progress = tokio::time::Instant::now();
        loop {
            match self.readdir(&handle).await {
                Ok(Some(batch)) => {
                    let mut added = 0usize;
                    for entry in batch {
                        let name = entry.name.as_bytes().to_vec();
                        if name == b"." || name == b".." {
                            continue;
                        }
                        if !seen.insert(name) {
                            continue;
                        }
                        entries.push(entry);
                        added += 1;
                        if entries.len() >= limit {
                            truncated = true;
                            break;
                        }
                    }
                    if truncated {
                        break;
                    }
                    if added > 0 {
                        progress = tokio::time::Instant::now();
                    } else if !stall.is_zero() && progress.elapsed() >= stall {
                        // The server answers and answers and makes no
                        // progress: the stall window is over.
                        let _ = self.close(&handle).await;
                        return Err(SftpError::Timeout {
                            kind: TimeoutKind::Stall,
                            after: stall,
                        });
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let _ = self.close(&handle).await;
                    return Err(error);
                }
            }
        }
        self.close(&handle).await?;
        Ok(Listing { entries, truncated })
    }

    /// Closes a handle.
    pub async fn close(&self, handle: &Handle) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Close {
                id,
                handle: handle.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Opens a file and returns its handle.
    pub async fn open(
        &self,
        path: &RemotePath,
        flags: OpenFlags,
        attrs: &Attrs,
    ) -> Result<Handle, SftpError> {
        let response = self
            .call(|id| Request::Open {
                id,
                path: path.clone(),
                flags,
                attrs: attrs.clone(),
            })
            .await?;
        match refusal_of(response)? {
            Response::Handle { handle, .. } => Ok(handle),
            other => Err(unexpected("HANDLE", &other)),
        }
    }

    /// Reads bytes from an open handle.
    ///
    /// The length is capped at what the server said it can take
    /// (`limits@openssh.com`) or at the client's own request size — a
    /// server that cannot hold the answer would answer with a short packet
    /// at best and with a broken connection at worst.
    pub async fn read(
        &self,
        handle: &Handle,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, SftpError> {
        let length = length.min(self.shared.config.max_read_bytes).max(1) as u32;
        let response = self
            .call(|id| Request::Read {
                id,
                handle: handle.clone(),
                offset,
                length,
            })
            .await?;
        match refusal_of(response)? {
            // A server that answers with MORE than was asked for breaks the
            // offsets of every later request: refuse it.
            Response::Data { data, .. } if data.len() > length as usize => {
                Err(SftpError::Unexpected(format!(
                    "the server sent {} bytes for a read of {length}",
                    data.len()
                )))
            }
            Response::Data { data, .. } => Ok(data),
            Response::Status {
                code: StatusCode::Eof,
                ..
            } => Ok(Vec::new()),
            other => Err(unexpected("DATA", &other)),
        }
    }

    /// Writes bytes to an open handle.
    ///
    /// The data must fit into one request: the **caller** chunks the file,
    /// because a client that silently cut a write in half would leave a
    /// file that is half written and says so.
    pub async fn write(&self, handle: &Handle, offset: u64, data: &[u8]) -> Result<(), SftpError> {
        if data.len() > self.shared.config.request_bytes {
            return Err(SftpError::TooLarge {
                len: data.len(),
                limit: self.shared.config.request_bytes,
            });
        }
        let response = self
            .call(|id| Request::Write {
                id,
                handle: handle.clone(),
                offset,
                data: data.to_vec(),
            })
            .await?;
        expect_status(response)
    }

    /// Removes a file.
    pub async fn remove(&self, path: &RemotePath) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Remove {
                id,
                path: path.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Makes a directory.
    pub async fn mkdir(&self, path: &RemotePath, attrs: &Attrs) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Mkdir {
                id,
                path: path.clone(),
                attrs: attrs.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Removes a directory.
    pub async fn rmdir(&self, path: &RemotePath) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Rmdir {
                id,
                path: path.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Renames a file.
    ///
    /// The v3 `RENAME` **refuses** an existing target, and the fallback
    /// for the atomic replace is [`SftpClient::posix_rename`] when
    /// the server offers it.
    pub async fn rename(&self, old: &RemotePath, new: &RemotePath) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Rename {
                id,
                old: old.clone(),
                new: new.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// Renames a file **over** an existing one.
    ///
    /// This is OpenSSH's `posix-rename@openssh.com`, and it exists because
    /// the v3 `RENAME` refuses an existing target while the atomic replace
    /// of D10 needs a rename that overwrites. A server that does not offer
    /// the extension is told so, and **not** worked around: the fallback
    /// (remove, then rename) opens a window in which the file is not there,
    /// and the window is the caller's to record.
    pub async fn posix_rename(&self, old: &RemotePath, new: &RemotePath) -> Result<(), SftpError> {
        if !self.shared.server.supports(POSIX_RENAME_EXTENSION) {
            return Err(SftpError::NotAdvertised(POSIX_RENAME_EXTENSION.to_string()));
        }
        let mut args = crate::codec::Writer::new();
        args.string(old.as_bytes());
        args.string(new.as_bytes());
        let response = self
            .call(|id| Request::Extended {
                id,
                name: POSIX_RENAME_EXTENSION.to_string(),
                args: args.into_bytes(),
            })
            .await?;
        expect_status(response)
    }

    /// Copies bytes between two open handles **on the server**.
    ///
    /// This is OpenSSH's `copy-data`: no byte passes through the client. A
    /// `read_length` of `0` copies to the end of the source. A server that
    /// does not offer the extension is told so, and the caller keeps its
    /// own read-and-write path.
    pub async fn copy_data(
        &self,
        read_handle: &Handle,
        read_offset: u64,
        read_length: u64,
        write_handle: &Handle,
        write_offset: u64,
    ) -> Result<(), SftpError> {
        if !self.shared.server.supports(COPY_DATA_EXTENSION) {
            return Err(SftpError::NotAdvertised(COPY_DATA_EXTENSION.to_string()));
        }
        let mut args = crate::codec::Writer::new();
        args.string(read_handle.as_bytes());
        args.u64(read_offset);
        args.u64(read_length);
        args.string(write_handle.as_bytes());
        args.u64(write_offset);
        let response = self
            .call(|id| Request::Extended {
                id,
                name: COPY_DATA_EXTENSION.to_string(),
                args: args.into_bytes(),
            })
            .await?;
        expect_status(response)
    }

    /// Copies a whole file to another path on the same server, with one
    /// `copy-data` request, and keeps the source's permission bits.
    ///
    /// The destination is created or truncated. A server without the
    /// extension is refused with [`SftpError::NotAdvertised`] before any
    /// file is opened.
    pub async fn copy_remote(&self, src: &RemotePath, dst: &RemotePath) -> Result<(), SftpError> {
        if !self.shared.server.supports(COPY_DATA_EXTENSION) {
            return Err(SftpError::NotAdvertised(COPY_DATA_EXTENSION.to_string()));
        }
        let attrs = self.stat(src).await?;
        let reader = self
            .open(src, OpenFlags::new(OpenFlags::READ), &Attrs::empty())
            .await?;
        let writer = match self
            .open(
                dst,
                OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT | OpenFlags::TRUNC),
                &Attrs::empty(),
            )
            .await
        {
            Ok(writer) => writer,
            Err(error) => {
                let _ = self.close(&reader).await;
                return Err(error);
            }
        };
        let copied = self.copy_data(&reader, 0, 0, &writer, 0).await;
        let _ = self.close(&reader).await;
        let closed = self.close(&writer).await;
        copied?;
        closed?;
        if let Some(permissions) = attrs.permissions {
            let mode = Attrs {
                permissions: Some(permissions & 0o7777),
                ..Attrs::empty()
            };
            // The mode is a courtesy: a server that refuses it has still
            // copied the bytes.
            let _ = self.setstat(dst, &mode).await;
        }
        Ok(())
    }

    /// Makes a symbolic link.
    ///
    /// The **target** and the **link** are two arguments, and the wire
    /// order is OpenSSH's — the target first.
    pub async fn symlink(&self, target: &RemotePath, link: &RemotePath) -> Result<(), SftpError> {
        let response = self
            .call(|id| Request::Symlink {
                id,
                target: target.clone(),
                link: link.clone(),
            })
            .await?;
        expect_status(response)
    }

    /// The target of a symbolic link.
    pub async fn readlink(&self, path: &RemotePath) -> Result<RemotePath, SftpError> {
        let response = self
            .call(|id| Request::Readlink {
                id,
                path: path.clone(),
            })
            .await?;
        match refusal_of(response)? {
            Response::Name { names, .. } => match names.into_iter().next() {
                Some(entry) => Ok(entry.name),
                None => Err(SftpError::Unexpected(
                    "the link's target came back empty".to_string(),
                )),
            },
            other => Err(unexpected("NAME", &other)),
        }
    }

    /// The capacity of the file system a path is on.
    ///
    /// This is OpenSSH's `statvfs@openssh.com`; a server that does not
    /// offer it is told so.
    pub async fn statvfs(&self, path: &RemotePath) -> Result<StatVfs, SftpError> {
        if !self.shared.server.supports(STATVFS_EXTENSION) {
            return Err(SftpError::NotAdvertised(STATVFS_EXTENSION.to_string()));
        }
        let mut args = crate::codec::Writer::new();
        args.string(path.as_bytes());
        let response = self
            .call(|id| Request::Extended {
                id,
                name: STATVFS_EXTENSION.to_string(),
                args: args.into_bytes(),
            })
            .await?;
        match refusal_of(response)? {
            Response::ExtendedReply { data, .. } => StatVfs::decode(&data).ok_or_else(|| {
                SftpError::Unexpected(
                    "the capacity came back in a shape this client does not read".to_string(),
                )
            }),
            other => Err(unexpected("EXTENDED_REPLY", &other)),
        }
    }

    /// Flushes an open handle to the disk.
    ///
    /// This is OpenSSH's `fsync@openssh.com`.
    pub async fn fsync(&self, handle: &Handle) -> Result<(), SftpError> {
        if !self.shared.server.supports(FSYNC_EXTENSION) {
            return Err(SftpError::NotAdvertised(FSYNC_EXTENSION.to_string()));
        }
        let mut args = crate::codec::Writer::new();
        args.string(handle.as_bytes());
        let response = self
            .call(|id| Request::Extended {
                id,
                name: FSYNC_EXTENSION.to_string(),
                args: args.into_bytes(),
            })
            .await?;
        expect_status(response)
    }
}

/// The capacity of a file system, as `statvfs@openssh.com` reports it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatVfs {
    /// The file system block size.
    pub block_size: u64,
    /// The fundamental block size.
    pub fragment_size: u64,
    /// The number of blocks.
    pub blocks: u64,
    /// The number of free blocks.
    pub blocks_free: u64,
    /// The number of blocks available to this user.
    pub blocks_available: u64,
    /// The number of inodes.
    pub files: u64,
    /// The number of free inodes.
    pub files_free: u64,
    /// The number of inodes available to this user.
    pub files_available: u64,
    /// The file system id.
    pub fsid: u64,
    /// The mount flags.
    pub flag: u64,
    /// The longest a name may be.
    pub name_max: u64,
}

impl StatVfs {
    /// Reads the eleven numbers out of an `EXTENDED_REPLY`.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 88 {
            return None;
        }
        let mut numbers = [0u64; 11];
        for (index, slot) in numbers.iter_mut().enumerate() {
            let start = index * 8;
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&data[start..start + 8]);
            *slot = u64::from_be_bytes(bytes);
        }
        Some(Self {
            block_size: numbers[0],
            fragment_size: numbers[1],
            blocks: numbers[2],
            blocks_free: numbers[3],
            blocks_available: numbers[4],
            files: numbers[5],
            files_free: numbers[6],
            files_available: numbers[7],
            fsid: numbers[8],
            flag: numbers[9],
            name_max: numbers[10],
        })
    }
}

/// The four numbers `limits@openssh.com` reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerLimits {
    /// The largest packet the server accepts, in bytes.
    pub max_packet_length: u64,
    /// The largest read the server answers, in bytes.
    pub max_read_length: u64,
    /// The largest write the server accepts, in bytes.
    pub max_write_length: u64,
    /// How many handles the server allows at once.
    pub max_open_handles: u64,
}

impl ServerLimits {
    /// Reads the four numbers out of an `EXTENDED_REPLY`.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() < 32 {
            return None;
        }
        let mut numbers = [0u64; 4];
        for (index, slot) in numbers.iter_mut().enumerate() {
            let start = index * 8;
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&data[start..start + 8]);
            *slot = u64::from_be_bytes(bytes);
        }
        Some(Self {
            max_packet_length: numbers[0],
            max_read_length: numbers[1],
            max_write_length: numbers[2],
            max_open_handles: numbers[3],
        })
    }
}

/// The answer that came back, as the fault it is.
///
/// The three shapes are the three ways a request can end: the answer, the
/// stream's own fault, and the stream that ended before the answer came
/// (the sender was dropped, which is how the reader says goodbye).
fn answer(
    received: Result<Result<Response, SftpError>, oneshot::error::RecvError>,
) -> Result<Response, SftpError> {
    match received {
        Ok(Ok(response)) => Ok(response),
        Ok(Err(error)) => Err(error),
        Err(_) => Err(SftpError::Closed),
    }
}

/// The id of the request an answer belongs to.
fn response_id(response: &Response) -> Option<u32> {
    match response {
        Response::Version { .. } => None,
        Response::Status { id, .. }
        | Response::Handle { id, .. }
        | Response::Data { id, .. }
        | Response::Name { id, .. }
        | Response::Attrs { id, .. }
        | Response::ExtendedReply { id, .. } => Some(*id),
    }
}

/// The attributes of an answer that must carry them.
///
/// A server that **refuses** the request answers with a status, and that is
/// the server's refusal — not an answer of the wrong kind. A client that
/// turned a refusal into "the answer was not the expected one" would lose
/// the sentence that says what went wrong.
fn expect_attrs(response: Response) -> Result<Attrs, SftpError> {
    match refusal_of(response)? {
        Response::Attrs { attrs, .. } => Ok(attrs),
        other => Err(unexpected("ATTRS", &other)),
    }
}

/// A `STATUS` that is **not** the protocol's end-of-data is the server's
/// refusal, and it is passed on as one.
///
/// ## Why every "expect a kind" match goes through this
///
/// The refusal was the whole fact, and it was the one thing the sentence did
/// not carry.
///
/// `EOF` is not a refusal: `read` and `readdir` answer it to mean "no more", so
/// it passes through and the two callers match it themselves.
fn refusal_of(response: Response) -> Result<Response, SftpError> {
    match response {
        Response::Status {
            code: StatusCode::Eof,
            ..
        } => Ok(response),
        Response::Status { code, message, .. } => Err(SftpError::Status { code, message }),
        other => Ok(other),
    }
}

/// The answer to a request that must be a status.
fn expect_status(response: Response) -> Result<(), SftpError> {
    match response {
        Response::Status {
            code: StatusCode::Ok,
            ..
        } => Ok(()),
        Response::Status { code, message, .. } => Err(SftpError::Status { code, message }),
        other => Err(unexpected("STATUS", &other)),
    }
}

/// The error for an answer of the wrong kind.
fn unexpected(want: &str, got: &Response) -> SftpError {
    SftpError::Unexpected(format!("expected {want}, got {}", kind_of(got)))
}

/// The name of the kind of an answer.
fn kind_of(response: &Response) -> &'static str {
    match response {
        Response::Version { .. } => "VERSION",
        Response::Status { .. } => "STATUS",
        Response::Handle { .. } => "HANDLE",
        Response::Data { .. } => "DATA",
        Response::Name { .. } => "NAME",
        Response::Attrs { .. } => "ATTRS",
        Response::ExtendedReply { .. } => "EXTENDED_REPLY",
    }
}

/// Reads one packet from an async stream.
///
/// The declared length is checked against the bound **before the payload is
/// read**, exactly as the synchronous reader does: a server that declares
/// four gigabytes must cost a refusal and not an allocation.
async fn read_one<R>(reader: &mut R, bound: usize) -> Result<Packet, SftpError>
where
    R: AsyncRead + Unpin,
{
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await?;
    let declared = u32::from_be_bytes(header);
    if declared as usize > bound {
        // The server may be **printing** instead of speaking SFTP: a
        // `ForceCommand`, a login script that says something, a banner.
        // The bytes that came are read as a sample, and when they are
        // text the fault says so — a person cannot act on "the packet
        // declares 1298752370 bytes", but they can act on the banner the
        // server printed.
        let (extra, truncated) = read_sample(reader).await;
        if looks_like_text(&header) || looks_like_text(&extra) {
            let mut bytes = header.to_vec();
            bytes.extend_from_slice(&extra);
            return Err(SftpError::NotSftp {
                sample: text_sample(&bytes, truncated),
            });
        }
        return Err(SftpError::Codec(CodecError::TooLarge {
            declared,
            limit: bound,
        }));
    }
    if declared == 0 {
        return Err(SftpError::Codec(CodecError::Malformed(
            "a packet with no type byte",
        )));
    }
    let mut payload = vec![0u8; declared as usize];
    reader.read_exact(&mut payload).await?;
    Ok(decode_payload(&payload)?)
}

/// Reads a sample of what the server printed, when it printed.
///
/// The sample is what came **after** the header (the header is the caller's
/// own), and the wait for it is **bounded**: a server that printed nothing
/// more must not hold the caller for ever — the sample is a courtesy, not a
/// protocol.
///
/// The second value says whether more may have come than the sample shows.
async fn read_sample<R>(reader: &mut R) -> (Vec<u8>, bool)
where
    R: AsyncRead + Unpin,
{
    /// How long the sample may wait for the rest of the text.
    const WAIT: Duration = Duration::from_millis(250);

    let mut extra = Vec::new();
    let room = TEXT_SAMPLE_CHARS;
    let mut buffer = [0u8; TEXT_SAMPLE_CHARS];
    let mut ended = false;
    let _ = tokio::time::timeout(WAIT, async {
        while extra.len() < room {
            match reader.read(&mut buffer).await {
                Ok(0) => {
                    ended = true;
                    break;
                }
                Ok(read) => extra.extend_from_slice(&buffer[..read]),
                Err(_) => break,
            }
        }
    })
    .await;
    // The sample is cut when the room was filled, or when the server had
    // **not** ended: more may still come than the sample shows.
    let truncated = extra.len() >= room || !ended;
    (extra, truncated)
}

/// Writes one packet to a stream.
async fn write_packet<W>(writer: &mut W, packet: &Packet) -> Result<(), SftpError>
where
    W: AsyncWrite + Unpin,
{
    writer.write_all(&packet.encode()).await?;
    writer.flush().await?;
    Ok(())
}

/// The reader task: it answers the requests **by id**.
///
/// When the stream ends, every request that is still waiting is failed —
/// a caller that waits for an answer that can never come is a caller that
/// hangs for ever, and the client's own rule is that a broken stream fails
/// the requests rather than the person.
async fn read_loop<S>(mut reader: ReadHalf<S>, shared: Arc<Shared<S>>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    loop {
        let packet = read_one(&mut reader, shared.config.max_packet_bytes).await;
        let response = match packet {
            Ok(Packet::Response(response)) => response,
            Ok(Packet::Request(_)) => continue,
            Err(_) => break,
        };
        let Some(id) = response_id(&response) else {
            continue;
        };
        let sender = { shared.pending.lock().await.remove(&id) };
        if let Some(sender) = sender {
            let _ = sender.send(Ok(response));
        }
    }
    // The stream is gone: nothing that is waiting can be answered any more.
    let mut pending = shared.pending.lock().await;
    shared.closed.store(true, Ordering::Release);
    for (_, sender) in pending.drain() {
        let _ = sender.send(Err(SftpError::Closed));
    }
}
