//! The **remote forward** (`-R`), as tests.
//!
//! The tests run over **`tokio::io::duplex`** — **no SSH server, no host, no
//! socket and no network** — and over **fake doors**: a fake forwarder (the
//! server) whose queue hands over inbound channels, and a fake connector (the
//! local target) that answers with an echo server. Everything between the two
//! is the forward.
//!
//! The claims are:
//!
//! 1. `an_inbound_connection_reaches_the_local_target`
//! 2. `the_local_target_is_the_configured_one_whatever_the_server_says`
//! 3. `a_forwarded_channel_for_another_port_is_refused`
//! 4. `a_remote_bind_outside_the_servers_loopback_needs_the_confirmation`
//! 5. `stopping_the_forward_cancels_it_on_the_server`
//!
//! and the schema's own default bind:
//!
//! 6. `the_default_remote_bind_is_the_schemas_own`
//!
//! Every wait is **bounded**: a test that hangs is a test that says nothing.

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_tunnels::local::{BoxFuture, ForwardMetrics, Timer};
use emuterra_tunnels::model::{TunnelKind, TunnelSpec};
use emuterra_tunnels::pump::{AsyncRead, AsyncWrite, ClosedBy, Direction, Stream};
use emuterra_tunnels::remote::{
    check_remote_bind, Inbound, InboundQueue, RemoteForward, RemoteForwarder, RemoteOptions,
    TargetConnector,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// Every wait in this file is bounded.
const BOUND: Duration = Duration::from_secs(10);

/// The size of a duplex, in bytes.
const BUFFER: usize = 64 * 1024;

/// How long the queue waits before it looks at itself again.
const POLL: Duration = Duration::from_millis(5);

/// The port the **server** chooses for the forward.
const CHOSEN_PORT: u16 = 8080;

/// The address and the port the **local target** is.
const TARGET_HOST: &str = "127.0.0.1";
const TARGET_PORT: u16 = 9000;

// ── the streams ─────────────────────────────────────────────────────────────

/// The read half of a duplex, as the crate's [`AsyncRead`].
struct HalfReader(tokio::io::ReadHalf<DuplexStream>);

impl AsyncRead for HalfReader {
    fn read<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        // The call is **fully qualified**: `tokio`'s `AsyncRead` trait has
        // only `poll_read`, and the `read` of the extension trait would be
        // ambiguous with the crate's own trait of the same name.
        <tokio::io::ReadHalf<DuplexStream> as AsyncReadExt>::read(&mut self.0, buf)
    }
}

/// The write half of a duplex, as the crate's [`AsyncWrite`].
struct HalfWriter(tokio::io::WriteHalf<DuplexStream>);

impl AsyncWrite for HalfWriter {
    fn write<'a>(
        &'a mut self,
        buf: &'a [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        <tokio::io::WriteHalf<DuplexStream> as AsyncWriteExt>::write(&mut self.0, buf)
    }

    fn shutdown_write<'a>(&'a mut self) -> impl Future<Output = io::Result<()>> + Send + 'a {
        <tokio::io::WriteHalf<DuplexStream> as AsyncWriteExt>::shutdown(&mut self.0)
    }
}

/// A duplex, as the crate's [`Stream`].
struct Half(DuplexStream);

impl Stream for Half {
    type Reader = HalfReader;
    type Writer = HalfWriter;

    fn split(self) -> (HalfReader, HalfWriter) {
        let (reader, writer) = tokio::io::split(self.0);
        (HalfReader(reader), HalfWriter(writer))
    }
}

// ── the doors ───────────────────────────────────────────────────────────────

/// One inbound channel that is waiting in the queue.
struct Waiting {
    announced_address: String,
    announced_port: u16,
    originator: SocketAddr,
    channel: Half,
}

/// The **queue** the inbound channels arrive in.
///
/// It is **polled** and not awaited, and it keeps the waker of the forward's
/// poll — so a channel that arrives while the forward waits wakes it.
#[derive(Default)]
struct Queue {
    waiting: Mutex<Vec<Waiting>>,
    waker: Mutex<Option<Waker>>,
    closed: AtomicBool,
}

impl Queue {
    /// Offers a channel and answers with the end the **peer** writes to.
    fn offer(
        &self,
        announced_address: &str,
        announced_port: u16,
        originator: SocketAddr,
    ) -> DuplexStream {
        let (channel, peer) = tokio::io::duplex(BUFFER);
        self.waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Waiting {
                announced_address: announced_address.to_string(),
                announced_port,
                originator,
                channel: Half(channel),
            });
        self.wake();
        peer
    }

    /// Closes the queue: the server hands over no more channels.
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.wake();
    }

    /// Wakes the forward, if it is waiting.
    fn wake(&self) {
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl InboundQueue for Queue {
    type Channel = Half;

    fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<Inbound<Half>>> {
        let next = self
            .waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop();
        match next {
            Some(Waiting {
                announced_address,
                announced_port,
                originator,
                channel,
            }) => Poll::Ready(Some(Inbound::new(
                announced_address,
                announced_port,
                originator,
                channel,
            ))),
            None => {
                if self.closed.load(Ordering::SeqCst) {
                    return Poll::Ready(None);
                }
                // Nothing is waiting: the forward is told to wake when
                // something arrives.
                *self
                    .waker
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// The queue as the forwarder hands it over.
///
/// The door owns a **shared** queue — the test offers channels into it and
/// the forward takes them out of it — and the shared handle is a **name** of
/// its own, because `Arc` is not a local type and the orphan rule would
/// refuse the implementation.
#[derive(Clone, Default)]
struct SharedQueue(Arc<Queue>);

impl InboundQueue for SharedQueue {
    type Channel = Half;

    fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<Inbound<Half>>> {
        self.0.poll_next(cx)
    }
}

/// The **door** to the server: the fake forwarder.
///
/// It records what it was asked to listen on and what it was told to stop,
/// and it answers with the queue the channels arrive in.
struct Server {
    queue: Arc<Queue>,
    listens: Mutex<Vec<(String, u16)>>,
    cancels: Mutex<Vec<(String, u16)>>,
}

impl Server {
    fn new() -> Self {
        Self {
            queue: Arc::new(Queue::default()),
            listens: Mutex::new(Vec::new()),
            cancels: Mutex::new(Vec::new()),
        }
    }

    /// What the server was asked to listen on.
    fn listens(&self) -> Vec<(String, u16)> {
        self.listens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// What the server was told to stop listening on.
    fn cancels(&self) -> Vec<(String, u16)> {
        self.cancels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl RemoteForwarder for Server {
    type Inbox = SharedQueue;

    fn listen(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<(u16, SharedQueue)>> {
        // The bind is **copied** before the future is made: the future may
        // not borrow the caller's string, and a copy is the door's own.
        let bind = bind.to_string();
        Box::pin(async move {
            self.listens
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((bind, port));
            // The server chooses the port — the person asked for `0`.
            Ok((CHOSEN_PORT, SharedQueue(Arc::clone(&self.queue))))
        })
    }

    fn cancel(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<()>> {
        let bind = bind.to_string();
        Box::pin(async move {
            self.cancels
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((bind, port));
            Ok(())
        })
    }
}

/// The **door** to the local target: the fake connector.
///
/// It records the addresses it was asked for and answers with an echo
/// server — the far end of the tunnel, whatever the address is.
struct Target {
    asked: Mutex<Vec<(String, u16)>>,
}

impl Target {
    fn new() -> Self {
        Self {
            asked: Mutex::new(Vec::new()),
        }
    }

    /// The targets the connector was asked for, in the order they came.
    fn asked(&self) -> Vec<(String, u16)> {
        self.asked
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl TargetConnector for Target {
    type Stream = Half;

    fn connect(&self, host: &str, port: u16) -> BoxFuture<'_, io::Result<Half>> {
        // The host is **copied** before the future is made: the future may
        // not borrow the caller's string.
        let host = host.to_string();
        Box::pin(async move {
            self.asked
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push((host, port));
            let (echo, channel) = tokio::io::duplex(BUFFER);
            tokio::spawn(echo_loop(echo));
            Ok(Half(channel))
        })
    }
}

/// The **door** to "later": the runtime's own timer.
struct TokioTimer;

impl Timer for TokioTimer {
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send + '_ {
        tokio::time::sleep(delay)
    }
}

/// What the forward reported, counted.
#[derive(Default)]
struct Counters {
    opened: AtomicUsize,
    closed: AtomicUsize,
    failures: AtomicUsize,
    bytes: AtomicU64,
}

impl ForwardMetrics for Counters {
    fn on_open(&self) {
        self.opened.fetch_add(1, Ordering::SeqCst);
    }

    fn on_closed(&self, _closed_by: &ClosedBy) {
        self.closed.fetch_add(1, Ordering::SeqCst);
    }

    fn on_traffic(&self, _direction: Direction, bytes: u64) {
        self.bytes.fetch_add(bytes, Ordering::SeqCst);
    }

    fn on_failure(&self, _reason: &str) {
        self.failures.fetch_add(1, Ordering::SeqCst);
    }
}

// ── the harness ─────────────────────────────────────────────────────────────

/// A running forward, and the doors to look at it.
struct Running {
    server: Arc<Server>,
    target: Arc<Target>,
    counters: Arc<Counters>,
    handle: tokio::task::JoinHandle<io::Result<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // The forward is stopped with the test: the task is aborted and the
        // streams it held are dropped with it.
        self.handle.abort();
    }
}

impl Running {
    /// Offers an inbound channel and answers with the end the **peer** writes
    /// to.
    fn offer(
        &self,
        announced_address: &str,
        announced_port: u16,
        originator: SocketAddr,
    ) -> DuplexStream {
        self.server
            .queue
            .offer(announced_address, announced_port, originator)
    }
}

/// The tunnel the forward runs: a `-R` tunnel with a configured local target.
fn spec() -> TunnelSpec {
    TunnelSpec::new("logs", TunnelKind::Remote, "web-1")
        .with_port(0)
        .with_target(TARGET_HOST, TARGET_PORT)
}

/// Starts a forward with the schema's own options.
async fn start() -> Running {
    let server = Arc::new(Server::new());
    let target = Arc::new(Target::new());
    let counters = Arc::new(Counters::default());
    let options = RemoteOptions::from_settings(&Settings::default());
    let timer = TokioTimer;

    let handle = {
        let server = Arc::clone(&server);
        let target = Arc::clone(&target);
        let counters = Arc::clone(&counters);
        tokio::spawn(async move {
            let spec = spec();
            RemoteForward::run(&spec, &options, &*server, &*target, &*counters, &timer).await
        })
    };

    Running {
        server,
        target,
        counters,
        handle,
    }
}

/// The echo server: it sends back what it reads.
async fn echo_loop(mut stream: DuplexStream) {
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if stream.write_all(&buf[..n]).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// Waits for a condition, with a bound.
async fn wait_for(mut condition: impl FnMut() -> bool) {
    let mut waited = Duration::from_millis(0);
    while !condition() {
        assert!(
            waited < BOUND,
            "the condition was never met, and the bound was reached"
        );
        tokio::time::sleep(POLL).await;
        waited += POLL;
    }
}

/// A peer address on the **example** network (RFC 5737), for the peer that
/// connected to the server's listener.
fn remote_peer(index: usize) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, index as u8)), 5_000)
}

// ── the claims ──────────────────────────────────────────────────────────────

/// An inbound connection reaches the **local target**.
///
/// The bytes that arrive on the server's channel are carried to the target
/// this program was configured with, and they come back — a copy that
/// carried one way only would still pass a test that wrote once and never
/// read.
#[tokio::test]
async fn an_inbound_connection_reaches_the_local_target() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;
    let mut client = running.offer("localhost", CHOSEN_PORT, remote_peer(1));

    tokio::time::timeout(BOUND, client.write_all(b"through the tunnel"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");

    let mut buf = [0u8; 18];
    tokio::time::timeout(BOUND, client.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(
        &buf, b"through the tunnel",
        "the bytes reached the local target and came back"
    );

    // And the target was the **configured** one.
    wait_for(|| !running.target.asked().is_empty()).await;
    assert_eq!(
        running.target.asked()[0],
        (TARGET_HOST.to_string(), TARGET_PORT),
        "the channel was carried to the target the tunnel names"
    );

    // And the forward says so: the bytes are the tunnel's traffic.
    wait_for(|| running.counters.bytes.load(Ordering::SeqCst) >= 36).await;
    assert_eq!(
        running.counters.bytes.load(Ordering::SeqCst),
        36,
        "the bytes were counted once in each direction"
    );
}

/// The local target is the **configured** one, whatever the server says.
///
/// The channel names the address the server listened on and the peer that
/// connected there. Neither of them is a place for this program to connect
/// to: the server cannot choose where the client's bytes go, so connecting to
/// the channel's announced address instead of the configured target makes this
/// test fail.
#[tokio::test]
async fn the_local_target_is_the_configured_one_whatever_the_server_says() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;
    // The server says it listened on `localhost:8080`, and the peer that
    // connected there is on the example network. The configured target is
    // neither of them.
    let mut client = running.offer("localhost", CHOSEN_PORT, remote_peer(7));

    tokio::time::timeout(BOUND, client.write_all(b"to the configured target"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");

    let mut buf = [0u8; 24];
    tokio::time::timeout(BOUND, client.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(&buf, b"to the configured target", "the bytes crossed");

    wait_for(|| !running.target.asked().is_empty()).await;
    assert_eq!(
        running.target.asked()[0],
        (TARGET_HOST.to_string(), TARGET_PORT),
        "the target was the configured one and not the one the server named"
    );
}

/// A forwarded channel for **another port** is refused.
///
/// The channel names a port the forward was not registered for: a server
/// that may push a channel for a port nobody opened is a server that may
/// reach a tunnel the person did not ask for. The channel is closed, the
/// reason is reported, and the target is never asked for.
#[tokio::test]
async fn a_forwarded_channel_for_another_port_is_refused() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;
    // The forward is for the port the **server chose** (8080); this channel
    // says 9099.
    let mut client = running.offer("localhost", 9099, remote_peer(1));

    // The channel is closed: the peer sees the end of the stream.
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(BOUND, client.read(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(read, 0, "the channel was closed and not one byte more came");

    // The forward said why.
    wait_for(|| running.counters.failures.load(Ordering::SeqCst) == 1).await;
    assert_eq!(
        running.counters.failures.load(Ordering::SeqCst),
        1,
        "the forward reported the one refusal"
    );

    // And the local target was never asked for: the channel carried nothing.
    assert!(
        running.target.asked().is_empty(),
        "the refused channel was not carried to the target"
    );
    assert_eq!(
        running.counters.opened.load(Ordering::SeqCst),
        0,
        "and no connection was opened for it"
    );
}

/// A remote bind outside the **server's loopback** needs the confirmation.
///
/// The exposure of a remote forward is decided on the server, and the
/// server's `GatewayPorts` is a setting this program cannot see — so the
/// bind outside the loopback is the person's answer to a question, and the
/// question's sentence names `GatewayPorts`.
#[test]
fn a_remote_bind_outside_the_servers_loopback_needs_the_confirmation() {
    let _watch = emuterra_tunnels::stall::watch();
    // The server's loopback needs nothing.
    for bind in ["localhost", "127.0.0.1", "::1"] {
        assert!(
            check_remote_bind(bind, false, false).is_ok(),
            "the server's loopback `{bind}` needs no confirmation"
        );
    }

    // Any other bind needs it — and the reason names `GatewayPorts`.
    let refusal = check_remote_bind("0.0.0.0", false, false)
        .expect_err("a bind outside the server's loopback is refused");
    assert_eq!(refusal.bind, "0.0.0.0", "the refusal names the bind");
    assert!(
        refusal.reason.contains("GatewayPorts"),
        "the reason names the server's setting: {}",
        refusal.reason
    );

    // The person's own statement that the forward is meant to be public is
    // still not an answer: the question stands.
    let refusal = check_remote_bind("0.0.0.0", true, false)
        .expect_err("a bind outside the server's loopback is refused");
    assert!(
        refusal.reason.contains("GatewayPorts"),
        "the reason names the server's setting: {}",
        refusal.reason
    );

    // The confirmation is the answer.
    assert!(
        check_remote_bind("0.0.0.0", false, true).is_ok(),
        "a confirmed bind goes on"
    );

    // The empty bind is refused as well: it names no address at all.
    assert!(
        check_remote_bind("", false, false).is_err(),
        "the empty bind is not the server's loopback"
    );
}

/// Stopping the forward **cancels it on the server**.
///
/// A tunnel that is closed must not leave a port open on the far side: the
/// forward asks the server to stop listening, with the port the **server
/// chose**.
#[tokio::test]
async fn stopping_the_forward_cancels_it_on_the_server() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut running = start().await;

    // The forward is up: the server was asked to listen on the schema's own
    // default bind and on the port the person asked for (`0`).
    wait_for(|| !running.server.listens().is_empty()).await;
    assert_eq!(
        running.server.listens()[0],
        ("localhost".to_string(), 0),
        "the server was asked to listen on the default bind and to choose the port"
    );
    assert!(
        running.server.cancels().is_empty(),
        "and nothing was cancelled while the forward was up"
    );

    // The forward is stopped: the server's queue is closed.
    running.server.queue.close();

    let outcome = tokio::time::timeout(BOUND, &mut running.handle)
        .await
        .expect("the forward does not hang")
        .expect("the forward does not panic");
    assert!(
        outcome.is_ok(),
        "the forward ended without a fault: {outcome:?}"
    );

    // And the server was told to stop listening — with the port the
    // **server chose**.
    assert_eq!(
        running.server.cancels(),
        vec![("localhost".to_string(), CHOSEN_PORT)],
        "the forward was cancelled on the server, with the port the server chose"
    );
}

/// The default remote bind is the **schema's** own.
///
/// The key is `tunnels.default_remote_bind`, and this is its **first
/// reader**: the address the server is asked to bind when the tunnel names
/// none. The default is `localhost` — OpenSSH's own meaning of an omitted
/// `-R` bind — and the crate holds no copy of it.
#[test]
fn the_default_remote_bind_is_the_schemas_own() {
    let _watch = emuterra_tunnels::stall::watch();
    let options = RemoteOptions::from_settings(&Settings::default());
    assert_eq!(
        options.default_bind(),
        "localhost",
        "the default bind is the schema's own value"
    );

    // And it is the bind the forward asks the server for.
    let settings = Settings::default();
    assert_eq!(
        settings.str_or_default("tunnels.default_remote_bind"),
        "localhost",
        "the schema's own default is the one the forward reads"
    );
}
