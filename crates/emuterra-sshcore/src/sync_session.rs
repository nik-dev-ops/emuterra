//! A **synchronous** face on an SSH channel, for a render loop that is not async.
//!
//! ## Why this exists
//!
//! `russh` is `async`, and everything above the transport in this project is
//! deliberately **not**: `Session::pump` is called from a `winit` event loop and
//! must return immediately. Awaiting a channel inside a redraw would either block
//! the window or drag a runtime into a thread winit owns.
//!
//! So the bridge is one thread with a current-thread runtime on it, and two
//! channels — the same shape the Windows ConPTY reader uses, for the same
//! reason: a blocking source behind a non-blocking face, with no `unsafe` and no
//! new dependency.
//!
//! ## The two channels are not the same kind, on purpose
//!
//! * **In, to the driver** — `tokio::sync::mpsc`, so `tokio::select!` can wait on
//!   the commands *and* on `next_event()` without one starving the other.
//! * **Out, to the caller** — `std::sync::mpsc`, because the caller is
//!   synchronous and `try_recv` is exactly `WouldBlock`.
//!
//! The obvious alternative — a `std::sync::mpsc` on the way in too, read through
//! `spawn_blocking` — leaks a blocked OS thread per redraw, and spawning one per
//! `select!` iteration is worse: a chatty channel would spawn thousands.
//!
//! ## The contract
//!
//! * [`SyncSession::read`] never blocks. Nothing to read is `WouldBlock`; the
//!   child closing is `Ok(0)` — "nothing yet" is not an end.
//! * [`SyncSession::write`] reports what it *queued*, not what the server
//!   accepted: the second is asynchronous by nature, and a terminal that needs
//!   that confirmation waits for the channel to close.

use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::io::{AsyncRead, AsyncWrite};

use crate::config::WindowSize;
use crate::engine::{Connection, SessionChannel};
use crate::error::SshError;
use crate::session::ChannelEvent;

/// The name of the **subsystem** that carries SFTP.
///
/// It is a name the protocol defines and a server either offers or does not —
/// the same kind of fact as [`crate::SSH_PORT`], and not a setting.
pub const SFTP_SUBSYSTEM: &str = "sftp";

/// The program that serves SFTP when the server has **no subsystem** for it.
///
/// OpenSSH's `sftp-server` is the program `ssh.sftp_subsystem = false` runs
/// through `exec`; it is the server's own name for it and not ours.
pub const SFTP_EXEC_COMMAND: &str = "sftp-server";

/// A stream that can be **read and written**.
///
/// ## Why it is a trait of its own
///
/// Because a trait object may carry **one** non-auto trait: `dyn AsyncRead +
/// AsyncWrite` does not compile, and `Unpin` — which the SFTP client needs —
/// is not an auto trait either. So the two are put behind one trait, and the
/// `Pin` in [`ChannelStream`] is what makes the value `Unpin`.
pub trait ByteStream: AsyncRead + AsyncWrite {}

impl<T> ByteStream for T where T: AsyncRead + AsyncWrite {}

/// A bidirectional byte stream over an SSH channel.
///
/// ## Why it is a **struct** and not a `Box<dyn …>`
///
/// Because the SFTP client wants a stream that is **`Unpin`** (`tokio`'s
/// `split` needs it), and `Unpin` is not an auto trait: it cannot be a bound of
/// a trait object. A struct that holds a `Pin<Box<dyn …>>` **is** `Unpin` — the
/// `Pin` says "this is not going to move" — and it forwards the two traits to
/// what it holds.
pub struct ChannelStream {
    /// The stream. **`Option`** because [`Drop`] takes it, and a `Drop` impl
    /// cannot move a field out of `self`; it is `Some` for the whole life of
    /// the stream except inside that drop.
    inner: Option<Pin<Box<dyn ByteStream + Send + 'static>>>,
    /// Keeps the connection's runtime alive while this stream lives — see
    /// [`ConnectionGuard`]. `None` for a stream over a fixture.
    _guard: Option<Arc<ConnectionGuard>>,
    /// Keeps the pooled host alive while this channel stream is in use.
    _lease: Option<Arc<dyn Send + Sync>>,
}

/// Keeps a connection's **runtime** alive while anything that rides it lives.
///
/// ## Why the guard and not the session
///
/// The runtime that services `russh` is owned by the thread `spawn_connect`
/// started, and it must end when the connection is no longer needed — not
/// before. The session is **not** the last user of its connection: every
/// `ChannelStream` and every [`SessionChannels`] is.
///
/// So the thread awaits a signal that fires when the **last `Arc` of this
/// guard** drops. The session holds one, every channel holds one, and the
/// runtime outlives them all. A session dropped with no channels ends the
/// runtime at once; a channel that outlives its session keeps it alive.
pub struct ConnectionGuard {
    /// The driver's queue: the guard stops the driver when the last holder goes.
    to_driver: tokio::sync::mpsc::Sender<Command>,
    /// The sender the connect thread awaits; taken and fired on drop.
    closed: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

/// Queues a `Stop` for the driver **without ever losing it**.
///
/// `try_send` alone dropped the `Stop` when the queue was full — a flooded session with
/// keystrokes waiting is exactly when it is — and a lost `Stop` is a connection that lives
/// until the process ends. On `Full` the send is finished on a thread of its own, which may
/// block; `drop` and `close` themselves never do.
fn send_stop(to_driver: &tokio::sync::mpsc::Sender<Command>) {
    if let Err(tokio::sync::mpsc::error::TrySendError::Full(stop)) =
        to_driver.try_send(Command::Stop)
    {
        let to_driver = to_driver.clone();
        let _ = std::thread::Builder::new()
            .name("emuterra-ssh-stop".into())
            .spawn(move || {
                let _ = to_driver.blocking_send(stop);
            });
    }
}

impl ConnectionGuard {
    /// The guard whose drop stops the driver and tells the connect thread that
    /// the runtime may end.
    fn new(
        to_driver: tokio::sync::mpsc::Sender<Command>,
        closed: tokio::sync::oneshot::Sender<()>,
    ) -> Self {
        Self {
            to_driver,
            closed: std::sync::Mutex::new(Some(closed)),
        }
    }
}

impl std::fmt::Debug for ConnectionGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectionGuard").finish_non_exhaustive()
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        // The **last** user of the connection: stop the driver, then let the
        // connect thread end its runtime. `try_send` because `drop` must not
        // block, and a driver that is already gone has nothing to tell.
        send_stop(&self.to_driver);
        // `drop` must not panic: a poisoned lock means another thread
        // panicked, and the receiver then sees the sender go with the mutex —
        // which is the same answer.
        if let Ok(mut closed) = self.closed.lock() {
            if let Some(closed) = closed.take() {
                let _ = closed.send(());
            }
        }
    }
}

impl ChannelStream {
    /// Wraps a stream so that it can be handed over as a [`ChannelStream`].
    pub fn new<S>(stream: S) -> Self
    where
        S: AsyncRead + AsyncWrite + Send + 'static,
    {
        Self {
            inner: Some(Box::pin(stream)),
            _guard: None,
            _lease: None,
        }
    }

    fn hold_lease(&mut self, lease: Option<Arc<dyn Send + Sync>>) {
        self._lease = lease;
    }
}

impl std::fmt::Debug for ChannelStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nothing of the stream is printed: it carries the bytes of a session.
        f.debug_struct("ChannelStream").finish_non_exhaustive()
    }
}

impl ChannelStream {
    /// The stream under the poll methods; it is gone only while `drop` runs.
    fn inner(&mut self) -> Pin<&mut (dyn ByteStream + Send + 'static)> {
        self.inner
            .as_mut()
            .expect("a ChannelStream is empty only while it is being dropped")
            .as_mut()
    }
}

impl AsyncRead for ChannelStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.inner().poll_read(cx, buf)
    }
}

impl AsyncWrite for ChannelStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        self.inner().poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.inner().poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.inner().poll_shutdown(cx)
    }
}

/// **Dropping outside a runtime must not panic.**
///
/// A `russh` channel's destructor is a destructor with an **async** half: it
/// sends `ChannelMsg::Close` through `tokio::spawn`, which panics outside the
/// context of a Tokio runtime (`there is no reactor running`). The window's
/// event loop is not a runtime.
///
/// So an empty field and this `Drop`: with a runtime in scope the stream drops
/// where it is (the ordinary path); without one it is moved to a thread that
/// has a runtime of its own, and the close message is drained before that
/// runtime ends. A destructor that cannot run its async half must not take the
/// caller with it.
impl Drop for ChannelStream {
    fn drop(&mut self) {
        let Some(inner) = self.inner.take() else {
            return;
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            drop(inner);
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("emuterra-channel-close".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    // No runtime could be made. The stream is dropped without
                    // its close message, which is the connection's own end to
                    // deal with; leaking it instead would outlive the program.
                    drop(inner);
                    return;
                };
                runtime.block_on(async move {
                    drop(inner);
                    // `russh`'s destructor spawns the close here; one yield gives
                    // that task the turn it exists for.
                    tokio::task::yield_now().await;
                });
                runtime.shutdown_timeout(std::time::Duration::from_millis(50));
            });
        // A thread that cannot be started is a machine out of threads; the
        // closure (and the stream with it) is dropped by `spawn`'s failure
        // path, and a destructor has no better answer than that.
        let _ = spawned;
    }
}

/// Boxes a stream so that it can be handed over as a [`ChannelStream`].
fn boxed_stream<S>(stream: S) -> ChannelStream
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    ChannelStream::new(stream)
}

/// How many reads may be queued on the way out before the driver **waits**.
///
/// A buffer, not a user-facing budget: it exists so that "the terminal draws more
/// slowly than the program writes" (`yes`, `seq 1 10000000`) costs a bounded
/// amount of memory. When it is full the driver stops reading the channel and
/// SSH's flow control slows the server — see [`enqueue`]: a chunk is never
/// dropped, because a terminal's output is one stream of escape sequences.
const INBOX: usize = 16;

/// How many commands may be queued for the driver.
///
/// More than one, because one is not enough: the driver is busy for as long as
/// an `await` on the network takes, and a keystroke that arrives in that window
/// must **wait in line**, not be refused. Refusing it is what an earlier version
/// did, and a real server reproduced it immediately — `stty size` came back
/// `WouldBlock: the ssh driver is busy` because a `window-change` was in flight.
const OUTBOX: usize = 64;

/// What the driver sends to the reader.
///
/// ## Why it is an enum and not a `Vec<u8>`
///
/// Because the driver has two ways to stop, and the reader has to be able to
/// tell them apart: the **end** of the stream (an empty chunk) and a **fault**
/// (the driver panicked). With one type the two were the same thing, and a
/// panic in the driver ended the session **silently** — the queue's sender was
/// dropped, the reader saw the end of the stream, and the window showed a
/// session that was dead and healthy at the same time.
enum Inbox {
    /// Bytes from the server. An **empty** chunk is the end of the stream.
    Data(Vec<u8>),
    /// The driver **panicked**: the reason, and nothing more will come.
    Fault(String),
}

/// The words a panic carried, when it carried any.
///
/// A payload is `&'static str` or `String` when it came from `panic!` with a
/// message, and a `Box<dyn Any>` otherwise — so the words are there most of
/// the time, and they are the difference between "index out of bounds" and
/// "the driver failed".
///
/// ## Why the payload is taken **by value**
///
/// Because `downcast_ref` on a `&(dyn Any + Send)` does **not** find the
/// payload's type: the trait object's lifetime bound is the reference's and
/// not `'static`, and the answer is `None` for a payload that is a `String`.
///
/// That was measured, not guessed: an earlier version of this function took
/// `&(dyn Any + Send)` and every panic came out as "it panicked" with no
/// words at all — which is the one answer a person cannot use, and the test
/// that asks for the words is what found it. Taking the box and using
/// `Box::downcast` is the one spelling that works, and the box is cheap to
/// move.
fn panic_words(payload: Box<dyn std::any::Any + Send>) -> Option<String> {
    match payload.downcast::<String>() {
        Ok(words) => Some(*words),
        Err(payload) => match payload.downcast::<&'static str>() {
            Ok(words) => Some((*words).to_string()),
            Err(_) => None,
        },
    }
}

/// The reason a session's server died of a panic.
///
/// It **names** the panic, because "the session ended" and "the session ended
/// because the code that served it panicked" send a reader to different places,
/// and only the second one is a defect of this program.
fn panic_reason(payload: Box<dyn std::any::Any + Send>) -> String {
    match panic_words(payload) {
        Some(words) => format!("it panicked: {words}"),
        None => "it panicked".to_string(),
    }
}

/// How long a keystroke may wait for the driver before the caller is told.
///
/// Bounded, because this runs on the render thread: a terminal that blocks
/// its event loop on a stalled network is the fault this whole type exists
/// to avoid. A remote that cannot take a keystroke for a quarter of a second
/// is not a session worth keeping open.
const SEND_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

/// Commands for the driver.
enum Command {
    Write(Vec<u8>),
    Resize(WindowSize),
    /// Run a command on the server and hand the output back.
    Run {
        command: String,
        stdin: Vec<u8>,
        reply: std::sync::mpsc::SyncSender<io::Result<ExecBytes>>,
    },
    /// Open a channel and ask for the **SFTP subsystem** (or `exec sftp-server`),
    /// and hand the channel's stream back.
    ///
    /// It is a command and not a method on the session because the channel must
    /// be opened **by the driver**: only the driver is on the runtime that
    /// services the connection, and a channel opened anywhere else would have
    /// no task to serve it.
    Sftp {
        /// `true` asks for the subsystem, `false` runs `sftp-server` through
        /// `exec` (`ssh.sftp_subsystem = false`).
        subsystem: bool,
        /// The stream, or the reason there is none.
        reply: tokio::sync::oneshot::Sender<Result<ChannelStream, SshError>>,
    },
    /// Run a command on a channel of its own and hand the channel's **live
    /// stream** back (SCP: a two-way pipe that is read and written while the
    /// command runs).
    Exec {
        command: String,
        reply: tokio::sync::oneshot::Sender<Result<ChannelStream, SshError>>,
    },
    /// The **end of the input**: the remote's program sees the end of its
    /// standard input, as OpenSSH sends it.
    ///
    /// It is not the end of the session: the remote's program may still have
    /// output to send and a status to report, and the session must wait for
    /// both. Only a **terminal** input ends the session when it goes — a
    /// terminal that is gone takes the session with it.
    Eof,
    /// The handle is gone; close the channel and stop.
    Stop,
}

/// The body of the driver's thread, with the `catch_unwind` at its top.
///
/// ## Why the catch is here
///
/// A panic in the code that serves this session used to end it **silently**:
/// the queue's sender was dropped, the reader saw the end of the stream, and
/// the window showed a session that was dead and healthy at the same time.
/// Caught here, the reason travels down the queue as a **fault**, and the
/// window can say what happened — and close that tab rather than leaving a
/// dead pane that looks alive.
///
/// ## Why it is a **function**
///
/// Because the test-support driver that panics on purpose has to go through
/// the **same** catch: a second copy of it would be a second answer to "what
/// happens when a session's server falls over", and the copy is the one
/// nobody runs.
fn driver_thread<F>(run: F, fault_sender: SyncSender<Inbox>)
where
    F: FnOnce() + Send + 'static,
{
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
    if let Err(payload) = outcome {
        let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
    }
}

/// A future that catches a panic raised while it is being polled.
///
/// ## Why this is here and not a dependency
///
/// `futures_util::FutureExt::catch_unwind` does exactly this, and
/// `futures-util` is already in this crate's closure — but it would be a
/// **direct** dependency for one function, and this repository's rule is that
/// a package enters no closure. Thirty lines of `std` are cheaper than that,
/// and they are here rather than in a helper crate for the same reason the
/// fixture server is not: a second implementation of a thing is a second
/// answer to one question.
///
/// ## Why a panic has to be caught at all
///
/// `tokio::spawn` catches the panic of a task and turns it into a
/// `JoinError` — and the handle to that error is thrown away here, so the
/// session would end **silently**: the queue's sender is dropped, the reader
/// sees the end of the stream, and the window shows a session that is dead
/// and healthy at the same time.
struct CatchUnwind<F> {
    inner: std::pin::Pin<Box<F>>,
}

impl<F> CatchUnwind<F> {
    fn new(inner: F) -> Self {
        Self {
            inner: Box::pin(inner),
        }
    }
}

impl<F: std::future::Future> std::future::Future for CatchUnwind<F> {
    type Output = Result<F::Output, Box<dyn std::any::Any + Send>>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        // `CatchUnwind<F>` is `Unpin` whatever `F` is — the only field is a
        // `Pin<Box<_>>` — so `get_mut` is safe here and no `unsafe` is needed.
        let this = self.get_mut();
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            this.inner.as_mut().poll(cx)
        })) {
            Ok(std::task::Poll::Ready(value)) => std::task::Poll::Ready(Ok(value)),
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Err(payload) => std::task::Poll::Ready(Err(payload)),
        }
    }
}

/// What a command on the server printed.
///
/// Three fields because three questions are asked of a command: what it wrote
/// to the standard output, what it wrote to the standard error, and what it
/// exited with. A caller that only had the output could not tell "the command
/// failed" from "the command said so".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunOutput {
    /// The standard output, as text.
    pub stdout: String,
    /// The standard error, as text.
    pub stderr: String,
    /// The exit status of the command.
    pub status: u32,
}

impl RunOutput {
    /// Whether the command succeeded.
    pub fn ok(&self) -> bool {
        self.status == 0
    }
}

/// What a command printed, as **bytes**.
///
/// ## Why this is a type of its own
///
/// Because [`RunOutput`] is **text**: its two streams are `String`s, and a
/// `String` cannot hold a byte that is not UTF-8 — the bytes are replaced by
/// `U+FFFD` on the way in. A command that prints a **binary** file (a `tar`
/// stream, a PNG, anything at all) is therefore not printable through
/// [`RunOutput`], and a program that pipes bytes around — `emt exec` is
/// exactly that — needs the bytes themselves.
///
/// The status is the **same** answer in both types, and it is the answer a
/// caller acts on: "the command said so" and "the command failed" look the
/// same in the output and are not the same thing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExecBytes {
    /// The standard output, byte for byte.
    pub stdout: Vec<u8>,
    /// The standard error, byte for byte.
    pub stderr: Vec<u8>,
    /// The exit status of the command.
    pub status: u32,
}

impl ExecBytes {
    /// The text of the two streams — the lossy reading of the bytes.
    ///
    /// It is what [`RunOutput`] carries, and it is **lossy on purpose**: a
    /// caller that wants the bytes asks for [`ExecBytes`].
    pub fn as_text(&self) -> RunOutput {
        RunOutput {
            stdout: String::from_utf8_lossy(&self.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&self.stderr).into_owned(),
            status: self.status,
        }
    }
}

/// A synchronous handle on one SSH channel.
pub struct SyncSession {
    to_driver: tokio::sync::mpsc::Sender<Command>,
    /// Shared with the driver, which needs the **receiver** to be able to drop
    /// the oldest chunk when the queue is full. A `std::sync::mpsc::Receiver`
    /// cannot be cloned, so it lives behind a mutex — held only for the length of
    /// one `try_recv`, which is why this is not a contention problem worth solving
    /// with a lock-free ring.
    inbox: Arc<Mutex<Receiver<Inbox>>>,
    /// Chunks dropped by the driver because this side fell behind. Shared rather
    /// than returned, because the driver is the only side that can see a full
    /// queue — and a number the caller cannot read is a number nobody looks at.
    dropped: Arc<AtomicU64>,
    /// Bytes taken from `inbox` but not yet handed to a caller.
    pending: Vec<u8>,
    /// Set once EOF is seen, so `read` keeps answering `Ok(0)` instead of
    /// falling back to `WouldBlock` after the driver has gone.
    eof: bool,
    /// Why the driver's thread **panicked**, when it did.
    ///
    /// `None` while the driver is alive, and after an ordinary end. It is the
    /// one fact that separates "the remote closed the channel" from "the code
    /// that served this session fell over", and the window has to be able to
    /// say which one happened.
    fault: Option<String>,
    /// Keeps the connection's runtime alive — see [`ConnectionGuard`].
    ///
    /// The session is one of the guard's holders, not its owner: every
    /// `ChannelStream` and every [`SessionChannels`] holds one too, and the
    /// runtime ends when the last of them drops.
    guard: Option<Arc<ConnectionGuard>>,
    /// Keeps a shared SSH host and its jump chain alive while this session uses it.
    _lease: Option<Arc<dyn Send + Sync>>,
    /// What the driver learned about the link: the last round trip and the
    /// algorithms that were negotiated. Read by the status strip.
    link: Arc<LinkStats>,
}

/// What a session knows about its link, shared with the driver.
///
/// `rtt_ms` is `0` while there is no measurement and holds `ms + 1` after one,
/// so a reply that took under a millisecond is still a measurement and the
/// reader never has to tell "none" from "0 ms" by a second flag.
///
/// ## Why the remote's exit status rides here
///
/// Because this is the one box the driver already shares with the handle, and
/// the driver is the only side that sees the channel's `exit-status`. A second
/// shared value would have to be threaded through every constructor of
/// [`SyncSession`], which is eight call sites for one number — and one shared
/// box that says two things is better than two boxes, one of which nobody
/// reads.
#[derive(Debug)]
pub struct LinkStats {
    rtt_ms_plus_one: AtomicU32,
    negotiated: Mutex<Option<crate::transport::Negotiated>>,
    /// How the connection authenticated; `None` for a session without a
    /// connection of its own.
    auth_method: Mutex<Option<crate::engine::AuthMethodUsed>>,
    /// The remote's exit status, or [`NO_EXIT_STATUS`] before the remote says one.
    exit_status: AtomicU32,
}

/// The sentinel of [`LinkStats::exit_status`].
///
/// A status of `0` is a status — "the program succeeded" is an answer — so the
/// sentinel cannot be `0`, and this is the one value an SSH server cannot send
/// (`exit-status` carries a `uint32`, and no shell exits with `u32::MAX`).
const NO_EXIT_STATUS: u32 = u32::MAX;

impl Default for LinkStats {
    fn default() -> Self {
        Self {
            rtt_ms_plus_one: AtomicU32::new(0),
            negotiated: Mutex::new(None),
            auth_method: Mutex::new(None),
            exit_status: AtomicU32::new(NO_EXIT_STATUS),
        }
    }
}

impl LinkStats {
    /// The last measured round trip in milliseconds, or `None` before the first reply.
    pub fn rtt_ms(&self) -> Option<u32> {
        self.rtt_ms_plus_one.load(Ordering::Relaxed).checked_sub(1)
    }

    /// Records a measured round trip.
    pub fn record_rtt(&self, rtt: std::time::Duration) {
        let ms = u32::try_from(rtt.as_millis()).unwrap_or(u32::MAX - 1);
        self.rtt_ms_plus_one.store(ms + 1, Ordering::Relaxed);
    }

    /// Records what the connection negotiated.
    pub fn set_negotiated(&self, negotiated: crate::transport::Negotiated) {
        *self.negotiated.lock().expect("link stats lock") = Some(negotiated);
    }

    /// Records how the connection authenticated.
    pub fn set_auth_method(&self, method: crate::engine::AuthMethodUsed) {
        *self.auth_method.lock().expect("link stats lock") = Some(method);
    }

    /// How the connection authenticated, or `None` when the session holds no
    /// connection of its own (so nothing is known).
    pub fn auth_method(&self) -> Option<crate::engine::AuthMethodUsed> {
        self.auth_method.lock().expect("link stats lock").clone()
    }

    /// The private key **file** that authenticated this session, when the
    /// session authenticated with a key file. `None` for an agent, a password,
    /// keyboard-interactive, or a session whose connection is not known: the
    /// caller must then treat the key as unknown, not as absent.
    pub fn authenticated_key_file(&self) -> Option<std::path::PathBuf> {
        match self.auth_method() {
            Some(crate::engine::AuthMethodUsed::PublicKeyFile(path)) => Some(path),
            _ => None,
        }
    }

    /// The legacy algorithm the session negotiated, or `None` for a modern one
    /// (and for a session that holds no connection, which negotiated nothing it can name).
    pub fn legacy_algorithm(&self) -> Option<String> {
        self.negotiated
            .lock()
            .expect("link stats lock")
            .as_ref()
            .and_then(|n| n.legacy_algorithm().map(str::to_string))
    }

    /// The status the remote's program **ended with**, or `None` while it has
    /// not said (and for a session that reports no status at all).
    pub fn exit_status(&self) -> Option<u32> {
        match self.exit_status.load(Ordering::Relaxed) {
            NO_EXIT_STATUS => None,
            code => Some(code),
        }
    }

    /// Records the remote's exit status — **the first one wins**, because a
    /// server that sends two says the first one is the program's.
    pub fn record_exit_status(&self, code: u32) {
        let _ = self.exit_status.compare_exchange(
            NO_EXIT_STATUS,
            code,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }
}

/// How often the driver times a ping — five seconds, held in **milliseconds**
/// because the seam below is an `AtomicU64` and a `static` cannot hold a
/// `Duration` built from a cast.
const PING_EVERY: u64 = 5_000;

/// The period a session's ticker runs at, in milliseconds.
///
/// The product never changes it: it is `PING_EVERY` from the moment the process
/// starts. It is a process value rather than a constructor argument because the
/// driver is started by `SyncSession::on_current_runtime*`, and threading a
/// cadence through those doors would put a test's number in a product signature.
/// A test that has to *see* the first sample cannot afford five seconds of wall
/// clock, so it sets a short period, says what it measured, and puts the default
/// back.
static PING_PERIOD_MS: AtomicU64 = AtomicU64::new(PING_EVERY);

/// The period the next session will ping at.
pub fn ping_period() -> std::time::Duration {
    std::time::Duration::from_millis(PING_PERIOD_MS.load(Ordering::Relaxed))
}

/// Sets the period the next session will ping at and hands back the one it
/// replaces.
///
/// **A test seam, not a setting.** It is not in the schema and nothing in the
/// window or the command line calls it; the value that ships is `PING_EVERY`.
/// It is process-wide on purpose — see [`ping_period`] for why — so a test that
/// sets it restores it when it is done.
pub fn set_ping_period(period: std::time::Duration) -> std::time::Duration {
    let previous = ping_period();
    PING_PERIOD_MS.store(
        u64::try_from(period.as_millis()).unwrap_or(u64::MAX),
        Ordering::Relaxed,
    );
    previous
}

impl std::fmt::Debug for SyncSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nothing from the channels is printed: they hold the user's keystrokes
        // and the remote's output, and neither belongs in a log line. The
        // **fault** is printed, because it is a reason a person has to read and
        // it holds nothing but the words of a panic.
        f.debug_struct("SyncSession")
            .field("eof", &self.eof)
            .field("fault", &self.fault)
            .field("dropped_chunks", &self.dropped_chunks())
            .finish()
    }
}

impl SyncSession {
    /// Take over `channel` and drive it from a thread of our own.
    ///
    /// The channel must already have a PTY and a shell requested
    /// ([`SessionChannel::request_pty`], [`SessionChannel::shell`]).
    ///
    /// ## The runtime that opened the connection must outlive this
    ///
    /// `russh` services the connection with tasks on the runtime that opened it.
    /// Drop that runtime — which is exactly what a `runtime.block_on(..)` inside a
    /// helper does when the helper returns — and the connection stops being
    /// serviced: the session then answers `WouldBlock` for ever, with no error
    /// anywhere and an apparently healthy window.
    ///
    /// Not hypothetical. This is why an earlier version of the `ssh` example
    /// opened an empty window while every test of this type passed:
    /// `#[tokio::test]` keeps its runtime for the whole test, and the example did
    /// not.
    ///
    /// Use [`SyncSession::on_current_runtime`] when the caller already has a
    /// runtime it means to keep, which is the normal case.
    pub fn start(channel: SessionChannel) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        // A second handle on the queue, for the **fault** the catch below
        // reports: the driver's own handle is moved into the driver, and a
        // panic means the driver never returns it.
        let fault_sender = to_caller.clone();

        let spawned = std::thread::Builder::new()
            .name("emuterra-ssh-driver".into())
            .spawn({
                let dropped = Arc::clone(&dropped);
                let driver_inbox = Arc::clone(&inbox);
                let link_for_driver = Arc::clone(&link);
                move || {
                    driver_thread(
                        move || {
                            let runtime = match tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                            {
                                Ok(rt) => rt,
                                // Without a runtime there is nothing to drive the channel
                                // with. Dropping `to_caller` ends the handle honestly:
                                // every `read` answers `Ok(0)`, an EOF rather than a hang.
                                Err(_) => return,
                            };
                            runtime.block_on(async move {
                                drive(
                                    Some(channel),
                                    None,
                                    Vec::new(),
                                    commands,
                                    to_caller,
                                    driver_inbox,
                                    dropped,
                                    Arc::clone(&link_for_driver),
                                )
                                .await
                            });
                        },
                        fault_sender,
                    )
                }
            });

        if spawned.is_err() {
            // No driver: `to_driver` is still alive in `self`, so `read` must be
            // told the truth rather than waiting for data that cannot arrive.
            // The channel is dropped with `channel` inside the closure that never
            // ran, so `inbox` disconnects and `read` answers EOF by itself.
        }

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// Drive `channel` as a task on the runtime that is **already running**.
    ///
    /// This is the constructor to use when the connection was opened on a runtime
    /// the caller intends to keep — which is the normal case, because that
    /// runtime is the one servicing `russh`. The driver then shares it, and there
    /// is exactly one runtime in the program instead of two with a hidden
    /// lifetime dependency between them.
    ///
    /// Must be called from inside a runtime; `tokio::spawn` panics outside one,
    /// which is the right failure — a session with no runtime has no future.
    pub fn on_current_runtime(channel: SessionChannel) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        // The second handle on the queue, for the **fault** the catch below
        // reports: the driver's own handle is moved into the driver, and a
        // panic means the driver never returns it.
        let fault_sender = to_caller.clone();
        // The driver takes its own handles; these two stay with the session.
        let driver_inbox = Arc::clone(&inbox);
        let driver_dropped = Arc::clone(&dropped);
        let driver_link = Arc::clone(&link);

        // Panics outside a runtime, by design: see the doc comment above.
        tokio::spawn(async move {
            // The catch is what turns a panic in the driver into something the
            // window can be told about. Without it the task's panic becomes a
            // `JoinError` nobody holds, and the session ends silently.
            if let Err(payload) = CatchUnwind::new(drive(
                Some(channel),
                None,
                Vec::new(),
                commands,
                to_caller,
                driver_inbox,
                driver_dropped,
                driver_link,
            ))
            .await
            {
                let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
            }
        });

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// A session that holds **both** the terminal's channel and the connection
    /// it came from.
    ///
    /// ## Why the connection has to be kept
    ///
    /// Because a channel is not a connection: a **second** channel — the one
    /// the SFTP browser rides — can only be opened on the connection itself.
    /// An earlier version of the terminal session dropped the connection as
    /// soon as the channel was open, and the browser had nothing to open its
    /// channel on.
    ///
    /// The connection is held by the driver, so it lives exactly as long as
    /// the session does.
    ///
    /// Must be called from inside a runtime, like [`SyncSession::on_current_runtime`].
    pub fn on_current_runtime_with_channel_and_connection(
        channel: SessionChannel,
        connection: Connection,
    ) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        let fault_sender = to_caller.clone();
        let driver_inbox = Arc::clone(&inbox);
        let driver_dropped = Arc::clone(&dropped);
        let driver_link = Arc::clone(&link);
        link.set_negotiated(connection.info().negotiated.clone());
        link.set_auth_method(connection.info().auth_method.clone());

        tokio::spawn(async move {
            if let Err(payload) = CatchUnwind::new(drive(
                Some(channel),
                Some(Arc::new(connection)),
                Vec::new(),
                commands,
                to_caller,
                driver_inbox,
                driver_dropped,
                driver_link,
            ))
            .await
            {
                let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
            }
        });

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// A session that can **run commands** — and only that.
    ///
    /// ## Why the connection and not a channel
    ///
    /// Because a server closes the channel of a command when the command
    /// ends: one command, one channel, one `exec` request. A session that
    /// could run a second command would have to open a **second** channel on
    /// the same connection — which is what a real client does when it runs
    /// several commands over one connection — and that needs the connection
    /// itself.
    ///
    /// The session has **no terminal channel**: [`SyncSession::read`] answers
    /// EOF and [`SyncSession::write`] refuses, because there is nothing on the
    /// other side of this session but commands.
    ///
    /// Must be called from inside a runtime, like [`SyncSession::on_current_runtime`].
    pub fn on_current_runtime_with_connection(connection: Connection) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        let fault_sender = to_caller.clone();
        let driver_inbox = Arc::clone(&inbox);
        let driver_dropped = Arc::clone(&dropped);
        let driver_link = Arc::clone(&link);
        link.set_negotiated(connection.info().negotiated.clone());
        link.set_auth_method(connection.info().auth_method.clone());

        tokio::spawn(async move {
            if let Err(payload) = CatchUnwind::new(drive(
                None,
                Some(Arc::new(connection)),
                Vec::new(),
                commands,
                to_caller,
                driver_inbox,
                driver_dropped,
                driver_link,
            ))
            .await
            {
                let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
            }
        });

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// A session that **keeps the chain's hops alive**.
    ///
    /// The hops are the connections of the **jump hosts**: the target's bytes
    /// travel through their channels, and a `russh` session that loses its
    /// handle stops serving its channels. The driver therefore holds them for
    /// the whole life of the session and **disconnects** them when it ends, so
    /// that the file-descriptor count comes back to its baseline.
    ///
    /// Must be called from inside a runtime, like [`SyncSession::on_current_runtime`].
    pub fn on_current_runtime_with_chain(channel: SessionChannel, hops: Vec<Connection>) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        let fault_sender = to_caller.clone();
        let driver_inbox = Arc::clone(&inbox);
        let driver_dropped = Arc::clone(&dropped);
        let driver_link = Arc::clone(&link);

        tokio::spawn(async move {
            if let Err(payload) = CatchUnwind::new(drive(
                Some(channel),
                None,
                hops,
                commands,
                to_caller,
                driver_inbox,
                driver_dropped,
                driver_link,
            ))
            .await
            {
                let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
            }
        });

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// A session that keeps the chain's hops alive **and** holds the target's
    /// connection — so that a **command** can be run on it.
    ///
    /// The difference from [`SyncSession::on_current_runtime_with_chain`] is
    /// the connection: a chain whose last hop opened a **channel** has no
    /// connection to open a second channel on, and a command needs one. The
    /// hops are held for the same reason as everywhere else — the target's
    /// bytes travel through their channels.
    ///
    /// Must be called from inside a runtime, like [`SyncSession::on_current_runtime`].
    pub fn on_current_runtime_with_connection_and_hops(
        connection: Connection,
        hops: Vec<Connection>,
    ) -> Self {
        Self::on_current_runtime_with_parts(None, Some(Arc::new(connection)), hops)
    }

    /// A session that holds a **channel**, the **connection** it came from and
    /// the chain's **hops** — the whole of a chain whose last hop opened a
    /// channel for a command.
    ///
    /// Must be called from inside a runtime, like [`SyncSession::on_current_runtime`].
    pub fn on_current_runtime_with_channel_connection_and_hops(
        channel: SessionChannel,
        connection: Connection,
        hops: Vec<Connection>,
    ) -> Self {
        Self::on_current_runtime_with_parts(Some(channel), Some(Arc::new(connection)), hops)
    }

    /// A session channel on a connection shared with another tab or service.
    ///
    /// The connection is reference counted so every session keeps the shared
    /// authenticated transport alive until its last channel closes.
    pub fn on_current_runtime_with_shared_channel(
        channel: SessionChannel,
        connection: Arc<Connection>,
    ) -> Self {
        Self::on_current_runtime_with_parts(Some(channel), Some(connection), Vec::new())
    }

    /// A shared terminal channel retaining its complete host-chain lease.
    pub fn on_current_runtime_with_shared_channel_and_lease(
        channel: SessionChannel,
        connection: Arc<Connection>,
        lease: Arc<dyn Send + Sync>,
    ) -> Self {
        let mut session = Self::on_current_runtime_with_shared_channel(channel, connection);
        session._lease = Some(lease);
        session
    }

    /// The one constructor the chain's sessions are built by.
    ///
    /// The three parts are optional because the chain's last hop is one of
    /// three things: a **shell** (a channel and no connection), a **command**
    /// (a channel and the connection it came from) or a **runner** (the
    /// connection alone — the channel of a command is opened per command).
    fn on_current_runtime_with_parts(
        channel: Option<SessionChannel>,
        connection: Option<Arc<Connection>>,
        hops: Vec<Connection>,
    ) -> Self {
        let (to_driver, commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let link = Arc::new(LinkStats::default());
        let inbox = Arc::new(Mutex::new(inbox));
        let fault_sender = to_caller.clone();
        let driver_inbox = Arc::clone(&inbox);
        let driver_dropped = Arc::clone(&dropped);
        let driver_link = Arc::clone(&link);
        if let Some(connection) = &connection {
            link.set_negotiated(connection.info().negotiated.clone());
            link.set_auth_method(connection.info().auth_method.clone());
        }

        tokio::spawn(async move {
            if let Err(payload) = CatchUnwind::new(drive(
                channel,
                connection,
                hops,
                commands,
                to_caller,
                driver_inbox,
                driver_dropped,
                driver_link,
            ))
            .await
            {
                let _ = fault_sender.try_send(Inbox::Fault(panic_reason(payload)));
            }
        });

        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link,
        }
    }

    /// Makes this session tell `closed` when it is **dropped**.
    ///
    /// ## Why this exists
    ///
    /// `emuterra_core::connect` opens the connection on a runtime of its **own**
    /// thread and hands the session to the caller. That runtime is what
    /// services `russh`, so it must outlive the session — and it must not
    /// outlive it by more than the drop. A runtime kept after its last session
    /// is worker threads and descriptors nobody will ever use again.
    ///
    /// That is not a hypothesis: the soak measured it. Eleven reconnects of
    /// **one** session left **363 threads** and **46 descriptors** in the
    /// process, and the count grew linearly with every reconnect — the runtime
    /// was parked for ever after `spawn_connect` handed the session over.
    ///
    /// ## Why the session's drop, and not the driver's end
    ///
    /// Because they are not the same moment. The driver ends when the
    /// **channel** ends, and a session whose shell has exited may still be
    /// read for its last output. The **last** user of the connection is the
    /// moment the runtime is no longer needed — and that user may be a
    /// channel, not this session (see [`ConnectionGuard`]).
    pub fn keep_alive(&mut self, guard: Arc<ConnectionGuard>) {
        self.guard = Some(guard);
    }

    /// The connection's guard, built over this session's driver queue.
    ///
    /// The session, every `ChannelStream` and every [`SessionChannels`] hold
    /// the returned `Arc`; the **last** of them stops the driver and ends the
    /// runtime (see [`ConnectionGuard`]).
    pub fn connection_guard(
        &self,
        closed: tokio::sync::oneshot::Sender<()>,
    ) -> Arc<ConnectionGuard> {
        Arc::new(ConnectionGuard::new(self.to_driver.clone(), closed))
    }

    /// Opens a channel on **this session's connection** and asks it for SFTP.
    ///
    /// The stream it answers is the transport the SFTP client runs over. `emuterra-sshfs`
    /// takes a byte stream and knows no SSH at all.
    ///
    /// ## The session must hold a connection
    ///
    /// A session that was opened for a **terminal** holds the connection as
    /// well (that is what [`SyncSession::on_current_runtime_with_channel_and_connection`]
    /// is for), and a session that was opened for **commands** holds it by
    /// itself. A session that holds neither cannot open a subsystem, and says
    /// so — it does not pretend to have a stream.
    ///
    /// ## The stream belongs to the driver's runtime
    ///
    /// The channel is opened by the driver, on the runtime that services the
    /// connection. The stream may be **read and written** from another runtime
    /// — the bytes travel through the connection's own task — but the caller
    /// needs a runtime of its own for the SFTP client's reader task.
    pub async fn open_sftp(&self, subsystem: bool) -> Result<ChannelStream, SshError> {
        SessionChannels::of(self).open_sftp(subsystem).await
    }

    /// What the driver learned about the link: the last round trip and the
    /// negotiated algorithms. The status strip reads it every frame.
    pub fn link(&self) -> Arc<LinkStats> {
        Arc::clone(&self.link)
    }

    /// Whether this terminal channel holds a lease on the shared host connection.
    pub fn has_shared_host_lease(&self) -> bool {
        self._lease.is_some()
    }

    /// Take whatever the server has sent, without blocking.
    ///
    /// `Ok(0)` is EOF; `WouldBlock` is "nothing yet".
    pub fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pending.is_empty() && !self.eof {
            let taken = {
                match self.inbox.lock() {
                    Ok(inbox) => inbox.try_recv(),
                    // A poisoned lock means another thread panicked while holding
                    // it. Reporting EOF is the honest answer: the queue's state is
                    // unknown, and inventing one would be worse.
                    Err(_) => Err(TryRecvError::Disconnected),
                }
            };
            match taken {
                Ok(Inbox::Data(chunk)) if chunk.is_empty() => self.eof = true,
                Ok(Inbox::Data(chunk)) => self.pending = chunk,
                // A **fault**: the driver panicked. The bytes will never come
                // again, so the stream is over — and the reason is kept, because
                // "the remote closed the channel" and "the code that served this
                // session fell over" are different facts.
                Ok(Inbox::Fault(reason)) => {
                    self.fault = Some(reason);
                    self.eof = true;
                }
                Err(TryRecvError::Empty) => {
                    return Err(io::Error::new(io::ErrorKind::WouldBlock, ""));
                }
                // The driver is gone: EOF, and it stays EOF.
                Err(TryRecvError::Disconnected) => self.eof = true,
            }
        }
        if self.eof {
            return Ok(0);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let n = self.pending.len().min(buf.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }

    /// Why the driver's thread **panicked**, when it did.
    ///
    /// `None` while the driver is alive and after an ordinary end. The window
    /// asks this to tell "the session ended" from "the session ended because
    /// the code that served it fell over" — and the second one is a defect of
    /// this program, which is why it has to be said out loud.
    pub fn fault(&self) -> Option<&str> {
        self.fault.as_deref()
    }

    /// Queue `bytes` for the server **without waiting**.
    ///
    /// The same as [`SyncSession::write`] but it never waits for a busy
    /// driver: a full queue is [`io::ErrorKind::WouldBlock`] at once. The
    /// caller that wants to wait waits **outside** the lock it holds, so a
    /// stalled remote never blocks the reader, a resize or a close.
    pub fn try_write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.eof {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the ssh channel is closed",
            ));
        }
        // Rebuilt each round rather than moved out: `try_send` takes it by
        // value, and the queue may still be full after the wait.
        let command = Command::Write(bytes.to_vec());
        match self.to_driver.try_send(command) {
            Ok(()) => Ok(bytes.len()),
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the ssh driver has gone",
            )),
            Err(tokio::sync::mpsc::error::TrySendError::Full(_)) => Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "the remote is not taking input",
            )),
        }
    }

    /// Queue `bytes` for the server. Returns how many were queued.
    ///
    /// The queue is full only when the driver has been away for longer than
    /// [`SEND_WAIT`]; a momentary busy — one `window-change` crossing the network
    /// — is waited out rather than reported, because a keystroke that is refused
    /// for that reason is a keystroke the user typed into nothing.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let deadline = Instant::now() + SEND_WAIT;
        loop {
            match self.try_write(bytes) {
                Ok(written) => return Ok(written),
                // Full. The queue is bounded by `OUTBOX` and this call has waited
                // out the busy window; a full queue now means the driver is gone
                // or the remote is not taking input at all.
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(e);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Tell the server the **input ended** (RFC 4254 §5.5 `eof`), and keep the
    /// session open.
    ///
    /// ## Why this is not [`SyncSession::close`]
    ///
    /// Because the two answer different questions. The end of the local input
    /// says "the remote's program will read no more"; a program that has output
    /// left, or a status to report, still has the channel to say it on. OpenSSH
    /// sends the end-of-file and waits for the **server's** end, and a client
    /// that closes instead loses whatever the remote had not finished sending —
    /// which is the defect: over an 80 ms link the greeting had not arrived yet
    /// when the input hit its end, so the headless session printed nothing and
    /// exited 0.
    pub fn send_eof(&mut self) -> io::Result<()> {
        self.to_driver
            .try_send(Command::Eof)
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))
    }

    /// The status the remote's program ended with, when it said one.
    ///
    /// `None` before the remote answers, which is the ordinary state of a
    /// session that is still running.
    pub fn exit_status(&self) -> Option<u32> {
        self.link.exit_status()
    }

    /// Tell the server the window changed.
    ///
    /// Best effort by design: a resize that cannot be queued right now is a
    /// resize that will be superseded by the next one anyway, and failing the
    /// window's resize handler over it would be worse.
    pub fn resize(&mut self, size: WindowSize) -> io::Result<()> {
        self.to_driver
            .try_send(Command::Resize(size))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))
    }

    /// Run `command` on the server and collect what it printed.
    ///
    /// The command runs on the **channel this session holds**, so the session
    /// must be one opened for commands — a session with a shell has no room
    /// for an `exec` request, and the server refuses it.
    ///
    /// `stdin` is written to the command's standard input and then closed, so
    /// a command that reads its input (`cat`) gets the end of it and a command
    /// that reads nothing is not left waiting for more.
    ///
    /// ## What it waits for
    ///
    /// The channel's **close**, not its EOF: a server sends the output, then
    /// the end of the output, then the exit status, and only then closes the
    /// channel. A caller that stopped at the end of the output would report
    /// the status of a command that had not finished yet — and the status is
    /// the answer to "did it work".
    ///
    /// ## The boundary
    ///
    /// There is **no** timeout: a server that never closes the channel leaves
    /// this call waiting, and the connect's deadline does not cover it. The
    /// commands this program runs are its own and they finish; a remote that
    /// does not is a remote this cannot answer for.
    ///
    /// ## The bytes
    ///
    /// This is the **text** reading: the two streams are `String`s, and a byte
    /// that is not UTF-8 is replaced. A caller that moves bytes around asks
    /// for [`SyncSession::run_bytes`] instead — the same command, the same
    /// wait and the same status, and the bytes themselves.
    pub fn run(&mut self, command: &str, stdin: &[u8]) -> io::Result<RunOutput> {
        Ok(self.run_bytes(command, stdin)?.as_text())
    }

    /// Run `command` on the server and collect what it printed — **the bytes**.
    ///
    /// The same command, the same wait and the same status as
    /// [`SyncSession::run`], and the two streams are **not** turned into text:
    /// a command that prints a binary file comes back byte for byte, which is
    /// what a program that pipes bytes around needs.
    pub fn run_bytes(&mut self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes> {
        // A **blocking** channel, and not a `oneshot`: the caller of `run` is
        // synchronous and this crate's other channel to the driver is a
        // `std::sync::mpsc` for the same reason. The answer arrives on the
        // driver's thread, and the driver is on the runtime, so waiting here
        // waits for the server and for nothing else.
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        self.to_driver
            .try_send(Command::Run {
                command: command.to_string(),
                stdin: stdin.to_vec(),
                reply,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))?;
        answer
            .recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))?
    }

    /// How many chunks were dropped because this side fell behind.
    ///
    /// Zero is what a healthy session reports.
    pub fn dropped_chunks(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Ask the driver to stop and drop the channel.
    pub fn close(&mut self) {
        send_stop(&self.to_driver);
        self.eof = true;
    }

    /// A session whose **driver thread panics** at once.
    ///
    /// The test-support twin of [`SyncSession::start`]: the same thread, the
    /// same queue and the **same** [`driver_thread`], with a body that panics
    /// instead of driving a channel. It exists so that a test can ask "what
    /// happens when the code that serves a session falls over?" without a
    /// server that panics on demand.
    ///
    /// It is behind the `test-support` feature, so it is in no product's
    /// closure — the same rule the fixture server follows, and the same reason.
    #[cfg(feature = "test-support")]
    pub fn panicking_driver(message: &'static str) -> Self {
        let (to_driver, _commands) = tokio::sync::mpsc::channel(OUTBOX);
        let (to_caller, inbox) = sync_channel::<Inbox>(INBOX);
        let dropped = Arc::new(AtomicU64::new(0));
        let inbox = Arc::new(Mutex::new(inbox));
        let fault_sender = to_caller.clone();
        // The thread's own name is the product's, so a thread dump names the
        // thing a person would look for.
        let _ = std::thread::Builder::new()
            .name("emuterra-ssh-driver".into())
            .spawn(move || driver_thread(move || panic!("{message}"), fault_sender));
        Self {
            to_driver,
            inbox,
            dropped,
            pending: Vec::new(),
            eof: false,
            fault: None,
            guard: None,
            _lease: None,
            link: Arc::new(LinkStats::default()),
        }
    }
}

impl Drop for SyncSession {
    fn drop(&mut self) {
        // Neither `Stop` nor the runtime end belongs here any more: both are
        // the **guard's**, and the guard lives until the last channel (and
        // this session) is gone — see [`ConnectionGuard`].
    }
}

/// A **handle** on a session that opens **channels** and reads nothing.
///
/// ## Why it is a type of its own
///
/// Because the session's own handle reads and writes the **shell's** bytes,
/// and a second reader of the same queue would take the bytes away from the
/// terminal. This handle opens a channel on the session's **own connection**
/// and does not read a byte of the shell's stream.
///
/// ## Why a second channel is allowed
///
/// Because a channel is not an authentication: the sync panel's worker needs a
/// channel of its own (the engine moves the bytes with it), and it opens one
/// on the connection the terminal already has.
///
/// ## Why it is **cloneable**
///
/// Because the channel is opened on a **worker thread** — opening a channel
/// waits for the driver, and the event loop must never wait for a driver —
/// and the handle has to travel there.
#[derive(Clone)]
pub struct SessionChannels {
    /// The driver's queue — the same one the session writes to.
    to_driver: tokio::sync::mpsc::Sender<Command>,
    /// Keeps the connection's runtime alive while a channel may still be
    /// opened — see [`ConnectionGuard`].
    guard: Option<Arc<ConnectionGuard>>,
    /// Keeps the pooled host alive while more channels may be opened.
    _lease: Option<Arc<dyn Send + Sync>>,
}

impl std::fmt::Debug for SessionChannels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionChannels").finish_non_exhaustive()
    }
}

impl SessionChannels {
    /// The channel handle of a session.
    pub fn of(session: &SyncSession) -> SessionChannels {
        SessionChannels {
            to_driver: session.to_driver.clone(),
            guard: session.guard.clone(),
            _lease: session._lease.clone(),
        }
    }

    /// Opens an SFTP channel on the session's **own connection**.
    ///
    /// The same channel the session opens for itself, and the same rules: the
    /// stream belongs to the driver's runtime and may be read and written
    /// from another one.
    pub async fn open_sftp(&self, subsystem: bool) -> Result<ChannelStream, SshError> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.to_driver
            .try_send(Command::Sftp { subsystem, reply })
            .map_err(|_| SshError::Channel {
                channel: 0,
                detail: "the ssh driver has gone".to_string(),
            })?;
        let mut stream = answer.await.map_err(|_| SshError::Channel {
            channel: 0,
            detail: "the ssh driver has gone".to_string(),
        })??;
        stream._guard = self.guard.clone();
        stream.hold_lease(self._lease.clone());
        Ok(stream)
    }

    /// Runs `command` on a channel of its own on the session's **own
    /// connection** and returns the channel as a **live stream**: write to its
    /// stdin and read its stdout while it runs (the SCP protocol is a
    /// conversation). Dropping the stream closes the channel; `shutdown` sends
    /// the end of its input.
    pub async fn open_exec(&self, command: &str) -> Result<ChannelStream, SshError> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let gone = || SshError::Channel {
            channel: 0,
            detail: "the ssh driver has gone".to_string(),
        };
        self.to_driver
            .try_send(Command::Exec {
                command: command.to_string(),
                reply,
            })
            .map_err(|_| gone())?;
        let mut stream = answer.await.map_err(|_| gone())??;
        stream._guard = self.guard.clone();
        stream.hold_lease(self._lease.clone());
        Ok(stream)
    }

    /// Runs `command` on a channel of its own on the session's **own
    /// connection** and collects what it printed — the same command as
    /// [`SyncSession::run_bytes`], from a handle that may travel to a worker
    /// thread. **Blocks** until the command ends.
    pub fn run_bytes(&self, command: &str, stdin: &[u8]) -> io::Result<ExecBytes> {
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        self.to_driver
            .try_send(Command::Run {
                command: command.to_string(),
                stdin: stdin.to_vec(),
                reply,
            })
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))?;
        answer
            .recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "the ssh driver has gone"))?
    }
}

/// The driver task: one channel, two sources of work, no blocking anywhere.
///
/// `channel` is the **terminal's** channel and `connection` is the way to open
/// more channels for commands. A session has one, the other, or neither.
// Eight handles the driver owns for its whole life; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
async fn drive(
    channel: Option<SessionChannel>,
    connection: Option<Arc<Connection>>,
    hops: Vec<Connection>,
    commands: tokio::sync::mpsc::Receiver<Command>,
    to_caller: SyncSender<Inbox>,
    inbox: Arc<Mutex<Receiver<Inbox>>>,
    dropped: Arc<AtomicU64>,
    link: Arc<LinkStats>,
) {
    drive_inner(
        channel, connection, commands, to_caller, inbox, dropped, link,
    )
    .await;
    // The chain's **hops** are closed with the session.
    //
    // They are held here — not dropped — because a `russh` session that loses
    // its handle stops serving its channels, and the bytes of the target
    // travel through the hops' channels. And they are **disconnected** and
    // not merely dropped, because a dropped handle leaves the socket open
    // until the server notices: the file-descriptor count would not come back
    // to its baseline, and a chain that is opened and closed a hundred times
    // would leak a hundred sessions.
    for hop in hops {
        let _ = hop
            .disconnect("the session ended", "the chain's hop is closed")
            .await;
    }
}

/// The driver itself — see [`drive`], which owns the hops' lifetime.
async fn drive_inner(
    mut channel: Option<SessionChannel>,
    connection: Option<Arc<Connection>>,
    mut commands: tokio::sync::mpsc::Receiver<Command>,
    to_caller: SyncSender<Inbox>,
    inbox: Arc<Mutex<Receiver<Inbox>>>,
    dropped: Arc<AtomicU64>,
    link: Arc<LinkStats>,
) {
    // What was negotiated is recorded by the constructor (before this task is
    // scheduled, so a reader never races it); the latency is
    // timed by a ping every `PING_EVERY`, off the select loop so that a slow
    // reply never holds a byte of the shell back. Without a connection (a chain's
    // channel) nothing is timed: no measurement, no number.
    let pinging = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // The **first** sample waits a whole period. `tokio::time::interval`'s first
    // tick is immediate, and a session that pings the instant it opens puts a
    // round trip on the link that nobody is waiting behind — on the WAN budget
    // row's own link, in front of the bytes of the prompt the person *is*
    // waiting for. The strip's number is worth a period later; the connect line
    // is not (`crates/emuterra-core/tests/connect_round_trips.rs`
    // counts the request this used to cost).
    let period = ping_period();
    let mut ticker = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Commands read while the driver was waiting for room in the inbox; they run in order
    // before anything newer.
    let mut stash: std::collections::VecDeque<Command> = std::collections::VecDeque::new();
    loop {
        tokio::select! {
            _ = ticker.tick(), if connection.is_some() => {
                if let Some(connection) = connection.clone() {
                    if !pinging.swap(true, Ordering::AcqRel) {
                        let link = Arc::clone(&link);
                        let pinging = Arc::clone(&pinging);
                        tokio::spawn(async move {
                            if let Ok(rtt) = connection.ping().await {
                                link.record_rtt(rtt);
                            }
                            pinging.store(false, Ordering::Release);
                        });
                    }
                }
            }
            event = async {
                match channel.as_mut() {
                    Some(channel) => channel.next_event().await,
                    // No terminal channel: the session waits for commands.
                    None => std::future::pending().await,
                }
            } => {
                match event {
                    Some(ChannelEvent::Data(data)) => {
                        match enqueue(&to_caller, &inbox, data, &dropped, &mut commands, &mut stash).await {
                            Enqueued::Done => {}
                            Enqueued::ReaderGone => return,
                            // A `Stop` that arrived while the driver was waiting for
                            // room in a full inbox. Close the channel (bounded: a flooded
                            // channel must not be waited for) and end.
                            Enqueued::Stop => {
                                if let Some(channel) = channel.as_mut() {
                                    let _ = tokio::time::timeout(
                                        std::time::Duration::from_secs(1),
                                        channel.close(),
                                    )
                                    .await;
                                }
                                return;
                            }
                        }
                    }
                    // The remote's **status**: the shell's or the program's own exit
                    // code, kept for a caller that has to answer "did it work?" when
                    // the session ends.
                    Some(ChannelEvent::ExitStatus(code)) => {
                        link.record_exit_status(code);
                    }
                    Some(ChannelEvent::ExitSignal { name, .. }) => {
                        link.record_exit_status(crate::session::exit_code_of_signal(&name));
                    }
                    Some(_) => {}
                    // EOF: an empty marker, which the handle turns into `Ok(0)`.
                    None => {
                        let _ = to_caller.try_send(Inbox::Data(Vec::new()));
                        return;
                    }
                }
            }
            command = next_command(&mut stash, &mut commands) => {
                match command {
                    Some(Command::Write(bytes)) => {
                        if let Some(channel) = channel.as_mut() {
                            if let Err(e) = channel.write(&bytes).await {
                                tracing::warn!(error = %e, "the ssh write failed");
                                let _ = to_caller.try_send(Inbox::Data(Vec::new()));
                                return;
                            }
                        }
                    }
                    Some(Command::Resize(size)) => {
                        if let Some(channel) = channel.as_mut() {
                            if let Err(e) = channel.window_change(size).await {
                                tracing::warn!(error = %e, "window-change failed");
                            }
                        }
                    }
                    Some(Command::Run { command, stdin, reply }) => {
                        // The command's own events are collected **here**, inside
                        // the driver: they must not go into the inbox, which is
                        // the terminal's own stream, and a caller of `run` waits
                        // for this one answer.
                        //
                        // The command runs on a **channel of its own**: a server
                        // closes the channel of a command when the command ends,
                        // so a second command needs a second channel — and the
                        // connection is what opens one.
                        let output = match connection.as_ref() {
                            Some(connection) => match connection.open_session().await {
                                Ok(mut channel) => {
                                    let output = collect_run(&mut channel, &command, &stdin).await;
                                    let _ = channel.close().await;
                                    output
                                }
                                Err(e) => Err(io::Error::other(e.to_string())),
                            },
                            None => Err(io::Error::new(
                                io::ErrorKind::Unsupported,
                                "this session cannot run commands: it was opened for a terminal",
                            )),
                        };
                        let _ = reply.send(output);
                    }
                    Some(Command::Exec { command, reply }) => {
                        let result = match connection.as_ref() {
                            Some(connection) => open_exec_stream(connection, &command).await,
                            None => Err(SshError::Channel {
                                channel: 0,
                                detail: "this session holds no connection: it cannot run a command"
                                    .to_string(),
                            }),
                        };
                        let _ = reply.send(result);
                    }
                    Some(Command::Eof) => {
                        // The **end of the input**, and nothing more: the channel
                        // stays open, the remote still has its output and its
                        // status to send, and the driver keeps serving events.
                        if let Some(channel) = channel.as_mut() {
                            if let Err(e) = channel.eof().await {
                                tracing::warn!(error = %e, "the ssh end-of-file failed");
                            }
                        }
                    }
                    Some(Command::Sftp { subsystem, reply }) => {
                        // The channel is opened **here**, by the driver: this is
                        // the one task that lives on the runtime which services
                        // the connection, so it is the only place a channel can
                        // be opened that will ever be served.
                        let result = match connection.as_ref() {
                            Some(connection) => open_sftp_stream(connection, subsystem).await,
                            None => Err(SshError::Channel {
                                channel: 0,
                                detail:
                                    "this session holds no connection: it cannot open a subsystem"
                                        .to_string(),
                            }),
                        };
                        let _ = reply.send(result);
                    }
                    // `None` is the sender going away, i.e. the handle was dropped.
                    Some(Command::Stop) | None => {
                        if let Some(channel) = channel.as_mut() {
                            let _ = channel.close().await;
                        }
                        return;
                    }
                }
            }
        }
    }
}

/// Put `chunk` on the queue, **waiting** while it is full.
///
/// `false` means the reader is gone and the driver should stop.
///
/// ## Why it waits and never drops
///
/// An earlier version dropped the **oldest** chunk when the queue was full, on
/// the theory that recent output is the useful output. For a terminal that is
/// wrong: the bytes are one stream of escape sequences, and a chunk taken out of
/// the middle of it cuts a sequence in half and leaves the screen holding what
/// the program believes it has already overwritten. A local pty never drops a
/// byte, which is why the default terminal looked fine.
///
/// So the bound on memory is **back-pressure**: while the queue is full the
/// driver does not read the channel, the channel's window fills, and SSH's own
/// flow control stops the server. The wait is an `await` and not a blocking
/// send, so the runtime's thread is never held. `dropped` is kept for the
/// transport's report and stays at zero.
async fn enqueue(
    to_caller: &SyncSender<Inbox>,
    _inbox: &Arc<Mutex<Receiver<Inbox>>>,
    chunk: Vec<u8>,
    _dropped: &AtomicU64,
    commands: &mut tokio::sync::mpsc::Receiver<Command>,
    stash: &mut std::collections::VecDeque<Command>,
) -> Enqueued {
    let mut item = Inbox::Data(chunk);
    loop {
        match to_caller.try_send(item) {
            Ok(()) => return Enqueued::Done,
            // The receiver is gone: nobody will ever read this again.
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return Enqueued::ReaderGone,
            Err(std::sync::mpsc::TrySendError::Full(back)) => {
                item = back;
                // **The wait must stay interruptible**. While it ran, the command queue was
                // not read at all, so the `Stop` a closed tab sends never arrived and the
                // connection of a flooded session lived until the process ended. Every
                // other command is kept, in order, for the main loop.
                loop {
                    match commands.try_recv() {
                        Ok(Command::Stop) => return Enqueued::Stop,
                        Ok(other) => stash.push_back(other),
                        // Every sender is gone: the handle was dropped, which is a stop.
                        Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                            return Enqueued::Stop;
                        }
                        Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }
    }
}

/// How [`enqueue`] ended.
enum Enqueued {
    /// The chunk is on the queue.
    Done,
    /// The reader's end is gone.
    ReaderGone,
    /// A `Stop` (or the loss of every sender) arrived while waiting for room.
    Stop,
}

/// The next command: what [`enqueue`] set aside first, then the queue.
async fn next_command(
    stash: &mut std::collections::VecDeque<Command>,
    commands: &mut tokio::sync::mpsc::Receiver<Command>,
) -> Option<Command> {
    if let Some(command) = stash.pop_front() {
        return Some(command);
    }
    commands.recv().await
}

/// Opens a channel on `connection` and asks it for SFTP.
///
/// Both ride the **same connection**, so neither of them authenticates
/// again.
async fn open_sftp_stream(
    connection: &Connection,
    subsystem: bool,
) -> Result<ChannelStream, SshError> {
    let mut channel = connection.open_session().await?;
    if subsystem {
        channel.subsystem(SFTP_SUBSYSTEM).await?;
        // The server answers the request before any data: `Success` and the
        // stream is the protocol's, `Failure` and the subsystem is refused —
        // a fact of its own (the SCP fallback acts on exactly this).
        loop {
            match channel.next_event().await {
                Some(ChannelEvent::RequestAccepted) => break,
                Some(ChannelEvent::RequestRefused) => {
                    return Err(SshError::SubsystemRefused {
                        channel: 0,
                        name: SFTP_SUBSYSTEM.to_string(),
                    });
                }
                Some(ChannelEvent::Close) | None => {
                    return Err(SshError::Channel {
                        channel: 0,
                        detail:
                            "the server closed the channel before it answered the subsystem request"
                                .to_string(),
                    });
                }
                Some(_) => {}
            }
        }
    } else {
        channel.exec(SFTP_EXEC_COMMAND).await?;
    }
    Ok(boxed_stream(channel.into_streams()))
}

/// Runs `command` on a new channel and returns the channel as a live stream:
/// what the command writes to stdout is read, what is written goes to its
/// stdin, and `shutdown` ends its stdin. stderr and the exit status are not
/// part of the stream.
async fn open_exec_stream(
    connection: &Connection,
    command: &str,
) -> Result<ChannelStream, SshError> {
    let channel = connection.open_session().await?;
    channel.exec(command).await?;
    Ok(boxed_stream(channel.into_streams()))
}

/// Runs `command` on the channel and collects what it printed.
///
/// The three answers are kept apart because they are three different
/// questions: the output, the error output and the exit status. The **status**
/// is the one a caller acts on — "the command said so" and "the command
/// failed" look the same in the output and are not the same thing.
///
/// The two streams are **bytes**: a command that prints a binary file comes
/// back byte for byte, and the text reading of them is
/// [`ExecBytes::as_text`]'s job — not this one's.
async fn collect_run(
    channel: &mut SessionChannel,
    command: &str,
    stdin: &[u8],
) -> io::Result<ExecBytes> {
    channel
        .exec(command)
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;
    if !stdin.is_empty() {
        channel
            .write(stdin)
            .await
            .map_err(|e| io::Error::other(e.to_string()))?;
    }
    // The end of the input: a command that reads its input (`cat`) has to see
    // it, or it waits for ever.
    channel
        .eof()
        .await
        .map_err(|e| io::Error::other(e.to_string()))?;

    let mut collector = RunCollector::new(MAX_COLLECTED_OUTPUT);
    loop {
        let event = channel.next_event().await;
        if collector.feed(event)? {
            break;
        }
    }
    collector.finish()
}

/// The most output (stdout and stderr together) [`collect_run`] keeps in
/// memory: a command that prints more is an error, not an out-of-memory.
const MAX_COLLECTED_OUTPUT: usize = 256 * 1024 * 1024;

/// What [`collect_run`] folds the channel's events into.
struct RunCollector {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    status: Option<u32>,
    limit: usize,
}

impl RunCollector {
    fn new(limit: usize) -> Self {
        Self {
            stdout: Vec::new(),
            stderr: Vec::new(),
            status: None,
            limit,
        }
    }

    /// Takes one event (`None` = the channel is gone); `true` = the end.
    fn feed(&mut self, event: Option<ChannelEvent>) -> io::Result<bool> {
        match event {
            Some(ChannelEvent::Data(data)) => self.stdout.extend_from_slice(&data),
            // Stream 1 is the standard error; any other extended stream is
            // appended to the output, because a server that puts something in
            // an unknown stream has not said where it belongs.
            Some(ChannelEvent::ExtendedData { stream: 1, data }) => {
                self.stderr.extend_from_slice(&data)
            }
            Some(ChannelEvent::ExtendedData { data, .. }) => self.stdout.extend_from_slice(&data),
            Some(ChannelEvent::ExitStatus(code)) => self.status = Some(code),
            // Killed by a signal: the status is 128 + the signal, as OpenSSH
            // reports it, and the sentence goes to the error output.
            Some(ChannelEvent::ExitSignal { name, message }) => {
                self.status = Some(crate::session::exit_code_of_signal(&name));
                if !self.stderr.is_empty() && !self.stderr.ends_with(b"\n") {
                    self.stderr.push(b'\n');
                }
                self.stderr.extend_from_slice(
                    format!(
                        "{}\n",
                        crate::session::describe_exit_signal(&name, &message)
                    )
                    .as_bytes(),
                );
            }
            // The end of the output is **not** the end of the command: the exit
            // status comes after it.
            Some(ChannelEvent::Eof) => {}
            Some(ChannelEvent::Close) | None => return Ok(true),
            Some(_) => {}
        }
        if self.stdout.len() + self.stderr.len() > self.limit {
            return Err(io::Error::other(format!(
                "the command printed more than {} bytes; the output is not kept",
                self.limit
            )));
        }
        Ok(false)
    }

    /// The answer — only when the server said how the command ended: a
    /// connection that died mid-command has no status, and "no status" is not
    /// "status 0".
    fn finish(self) -> io::Result<ExecBytes> {
        let Some(status) = self.status else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the connection ended before the command's exit status arrived; its output is incomplete",
            ));
        };
        Ok(ExecBytes {
            stdout: self.stdout,
            stderr: self.stderr,
            status,
        })
    }
}

#[cfg(test)]
mod the_collected_run {
    use super::*;

    fn feed_all(c: &mut RunCollector, events: Vec<Option<ChannelEvent>>) -> io::Result<()> {
        for e in events {
            if c.feed(e)? {
                break;
            }
        }
        Ok(())
    }

    #[test]
    fn a_connection_that_dies_without_a_status_is_an_error() {
        let mut c = RunCollector::new(1024);
        feed_all(
            &mut c,
            vec![Some(ChannelEvent::Data(b"partial".to_vec())), None],
        )
        .unwrap();
        let err = c.finish().expect_err("no exit status must not read as 0");
        assert!(err.to_string().contains("exit status"), "{err}");
    }

    #[test]
    fn a_close_without_a_status_is_an_error() {
        let mut c = RunCollector::new(1024);
        feed_all(
            &mut c,
            vec![Some(ChannelEvent::Eof), Some(ChannelEvent::Close)],
        )
        .unwrap();
        assert!(c.finish().is_err());
    }

    #[test]
    fn a_real_status_zero_is_a_success() {
        let mut c = RunCollector::new(1024);
        feed_all(
            &mut c,
            vec![
                Some(ChannelEvent::Data(b"ok".to_vec())),
                Some(ChannelEvent::ExitStatus(0)),
                Some(ChannelEvent::Close),
            ],
        )
        .unwrap();
        let out = c.finish().unwrap();
        assert_eq!((out.stdout.as_slice(), out.status), (&b"ok"[..], 0));
    }

    #[test]
    fn output_past_the_cap_is_an_error() {
        let mut c = RunCollector::new(8);
        let err = c
            .feed(Some(ChannelEvent::Data(vec![0u8; 9])))
            .expect_err("over the cap");
        assert!(err.to_string().contains("more than"), "{err}");
    }
}

#[cfg(test)]
mod the_ping_period_seam {
    use super::*;

    /// One test, because the value is one process-wide number: the default is
    /// the product's period, a test that sets a short one gets it back as the
    /// value it replaced, and the default is standing again when the test is
    /// done. A session that never touches the seam — every session of the
    /// window and of the command line — pings at `PING_EVERY`.
    #[test]
    fn the_seam_defaults_to_the_product_period_and_gives_it_back() {
        let product = std::time::Duration::from_millis(PING_EVERY);
        let short = std::time::Duration::from_millis(200);
        assert_eq!(
            ping_period(),
            product,
            "the driver's cadence is not the product's before anybody sets it"
        );
        let previous = set_ping_period(short);
        assert_eq!(
            ping_period(),
            short,
            "the seam did not take the period it was given"
        );
        set_ping_period(previous);
        assert_eq!(
            previous, product,
            "the seam handed back something other than the period it replaced"
        );
        assert_eq!(
            ping_period(),
            product,
            "the period was left changed after the seam put it back"
        );
    }
}

#[cfg(test)]
mod enqueue_never_drops {
    use super::*;

    /// More chunks than the queue holds, and a reader slower than the writer:
    /// every chunk arrives, in order. An earlier version dropped the oldest
    /// chunk when the queue was full, and htop's redraw over SSH came out half
    /// old and half new.
    #[test]
    fn a_full_queue_waits_and_every_chunk_arrives_in_order() {
        let (to_caller, inbox) = sync_channel::<Inbox>(2);
        let inbox = Arc::new(Mutex::new(inbox));
        let reader_inbox = Arc::clone(&inbox);
        let reader = std::thread::spawn(move || {
            let mut got = Vec::new();
            // A deadline, so a lost chunk is a red test and not a hang.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while got.len() < 50 && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(2));
                let next = reader_inbox.lock().unwrap().try_recv();
                if let Ok(Inbox::Data(chunk)) = next {
                    got.push(chunk[0]);
                }
            }
            got
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dropped = AtomicU64::new(0);
        runtime.block_on(async {
            for i in 0..50u8 {
                let (_keep, mut commands) = {
                    let (tx, rx) = tokio::sync::mpsc::channel::<Command>(1);
                    (tx, rx)
                };
                let mut stash = std::collections::VecDeque::new();
                assert!(matches!(
                    enqueue(
                        &to_caller,
                        &inbox,
                        vec![i],
                        &dropped,
                        &mut commands,
                        &mut stash
                    )
                    .await,
                    Enqueued::Done
                ));
            }
        });
        let got = reader.join().unwrap();
        assert_eq!(
            got,
            (0..50u8).collect::<Vec<_>>(),
            "a chunk was lost or reordered"
        );
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn a_channel_stream_keeps_its_host_lease_until_drop() {
    let lease = Arc::new(());
    let weak = Arc::downgrade(&lease);
    let mut stream = ChannelStream::new(tokio::io::duplex(1).0);
    stream.hold_lease(Some(lease.clone()));

    drop(lease);
    assert!(weak.upgrade().is_some(), "the channel stream owns a lease");
    drop(stream);
    assert!(
        weak.upgrade().is_none(),
        "dropping the channel releases the lease"
    );
}
