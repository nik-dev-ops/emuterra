//! The **local forward** (`-L`), as tests.
//!
//! The tests run over **`tokio::io::duplex`** — **no SSH server, no host, no
//! socket and no network** — and over a **fake door** that opens its channel
//! against a local echo server. The tunnel's far end is the echo server and
//! the tunnel's near end is the door's queue; the two are the program's own
//! doors, and everything between them is the forward.
//!
//! **Why no real socket.** The crate's `tokio` is a **dev-dependency** with
//! the features `macros`, `rt`, `io-util` and `time`, without `net`. The
//! forward's own rules — the limit, the bound on the opening, the originator,
//! the traffic — do not depend on the socket layer: that layer is the runtime's.
//!
//! The five claims are:
//!
//! 1. `a_local_forward_carries_the_bytes_both_ways`
//! 2. `a_hundred_connections_are_served_and_cleaned_up`
//! 3. `the_connection_limit_holds_the_next_accept`
//! 4. `a_channel_that_does_not_open_in_time_closes_that_socket_only`
//! 5. `the_peer_address_is_the_originator`
//!
//! Every wait is **bounded**: a test that hangs is a test that says nothing.

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_session::Settings;
use emuterra_tunnels::local::{
    BoxFuture, ForwardMetrics, ForwardTarget, Listener, LocalForward, LocalLimits, Timer,
};
use emuterra_tunnels::opener::ChannelOpener;
use emuterra_tunnels::pump::{AsyncRead, AsyncWrite, ClosedBy, Direction, Stream};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// Every wait in this file is bounded.
const BOUND: Duration = Duration::from_secs(10);

/// The size of a duplex, in bytes.
const BUFFER: usize = 64 * 1024;

/// How long the door waits before it looks at its queue again.
const POLL: Duration = Duration::from_millis(5);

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

/// One connection that is waiting to be accepted.
struct Waiting {
    /// The end the forward pumps.
    forward: DuplexStream,
    /// Who the peer says it is.
    peer: SocketAddr,
}

/// The **door** the connections come from.
///
/// The program binds a real socket in the product; the door here is the same
/// shape without the socket: it hands over one connection at a time, it says
/// **who the peer is**, and it counts how often it was asked — which is how
/// the limit is observed.
struct Door {
    /// The connections that are waiting.
    waiting: Mutex<Vec<Waiting>>,
    /// How many times the door handed a connection over.
    asked: AtomicUsize,
}

impl Door {
    fn new() -> Self {
        Self {
            waiting: Mutex::new(Vec::new()),
            asked: AtomicUsize::new(0),
        }
    }

    /// Offers a connection and answers with the end the **client** writes to.
    fn offer(&self, peer: SocketAddr) -> DuplexStream {
        let (forward, client) = tokio::io::duplex(BUFFER);
        self.waiting
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Waiting { forward, peer });
        client
    }

    /// How many times the door handed a connection over.
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl Listener for Door {
    type Accepted = Half;

    fn accept(&self) -> BoxFuture<'_, io::Result<(Half, SocketAddr)>> {
        Box::pin(async move {
            loop {
                let next = self
                    .waiting
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .pop();
                if let Some(Waiting { forward, peer }) = next {
                    self.asked.fetch_add(1, Ordering::SeqCst);
                    return Ok((Half(forward), peer));
                }
                // Nothing is waiting: the door waits and looks again. The
                // wait is a **timer**, so the forward is woken when the time
                // is up — a queue that nobody wakes would be a tunnel that
                // never sees the connection that arrived.
                tokio::time::sleep(POLL).await;
            }
        })
    }
}

/// The **door** the channels go through: the fake opener.
///
/// It opens its channel against the echo server, and it **counts**: how many
/// channels it opened, how many are open now, and which peer asked for each
/// one.
struct Opener {
    /// How many channels have been opened.
    opened: AtomicUsize,
    /// How many channels are open **now**.
    live: Arc<AtomicUsize>,
    /// The originators, in the order they came.
    originators: Mutex<Vec<SocketAddr>>,
    /// The targets the channels were asked for, in the order they came.
    targets: Mutex<Vec<(String, u16)>>,
    /// When it is set, a channel **never opens**.
    never: AtomicBool,
}

impl Opener {
    fn new() -> Self {
        Self {
            opened: AtomicUsize::new(0),
            live: Arc::new(AtomicUsize::new(0)),
            originators: Mutex::new(Vec::new()),
            targets: Mutex::new(Vec::new()),
            never: AtomicBool::new(false),
        }
    }

    /// How many channels are open now.
    fn live(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    /// The originators, in the order they came.
    fn originators(&self) -> Vec<SocketAddr> {
        self.originators
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// The targets the channels were asked for.
    fn targets(&self) -> Vec<(String, u16)> {
        self.targets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl ChannelOpener for Opener {
    type Channel = Counted;

    fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> impl Future<Output = io::Result<Counted>> + Send + 'a {
        // The future is **named** and not written inline, because the
        // trait's own bound is `impl Future + Send`: an `async fn` in the
        // trait would leave the `Send` to the caller, and the forward's
        // connections must be `Send` — they travel between the runtime's
        // tasks.
        open_channel(self, host, port, originator)
    }
}

/// Opens the channel the fake opener answers with.
async fn open_channel(
    opener: &Opener,
    host: &str,
    port: u16,
    originator: SocketAddr,
) -> io::Result<Counted> {
    opener
        .originators
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(originator);
    opener
        .targets
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push((host.to_string(), port));
    if opener.never.load(Ordering::SeqCst) {
        // The channel never opens: the forward's own bound must end this
        // connection, and nothing else may.
        return std::future::pending::<io::Result<Counted>>().await;
    }
    // The far end of the tunnel: an echo server. The host and the port are
    // the ones the forward asked for, and the echo server is **the far end**
    // whatever they are.
    let (echo, channel) = tokio::io::duplex(BUFFER);
    tokio::spawn(echo_loop(echo));
    opener.opened.fetch_add(1, Ordering::SeqCst);
    opener.live.fetch_add(1, Ordering::SeqCst);
    Ok(Counted {
        inner: Half(channel),
        // The halves of **this** channel: the channel is closed when the
        // second of them is dropped.
        halves: Arc::new(AtomicUsize::new(2)),
        live: Arc::clone(&opener.live),
    })
}

/// The guard that counts a channel as open until its **last half** is gone.
///
/// The pump splits a stream into two halves, and the channel is closed when
/// both of them are dropped — so the counter falls when the second one goes.
struct Live {
    halves: Arc<AtomicUsize>,
    live: Arc<AtomicUsize>,
}

impl Drop for Live {
    fn drop(&mut self) {
        if self.halves.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The read half of a counted channel.
struct CountedReader {
    inner: HalfReader,
    _live: Live,
}

impl AsyncRead for CountedReader {
    fn read<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        self.inner.read(buf)
    }
}

/// The write half of a counted channel.
struct CountedWriter {
    inner: HalfWriter,
    _live: Live,
}

impl AsyncWrite for CountedWriter {
    fn write<'a>(
        &'a mut self,
        buf: &'a [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        self.inner.write(buf)
    }

    fn shutdown_write(&mut self) -> impl Future<Output = io::Result<()>> + Send + '_ {
        self.inner.shutdown_write()
    }
}

/// A channel, counted while it is open.
struct Counted {
    inner: Half,
    halves: Arc<AtomicUsize>,
    live: Arc<AtomicUsize>,
}

impl Stream for Counted {
    type Reader = CountedReader;
    type Writer = CountedWriter;

    fn split(self) -> (CountedReader, CountedWriter) {
        let (reader, writer) = self.inner.split();
        let halves = Arc::clone(&self.halves);
        let live = Arc::clone(&self.live);
        (
            CountedReader {
                inner: reader,
                _live: Live {
                    halves: Arc::clone(&halves),
                    live: Arc::clone(&live),
                },
            },
            CountedWriter {
                inner: writer,
                _live: Live { halves, live },
            },
        )
    }
}

/// The **door** to "later": the runtime's own timer.
struct TokioTimer;

impl Timer for TokioTimer {
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send + '_ {
        tokio::time::sleep(delay)
    }
}

/// What the forward reports, counted.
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
    /// The door the connections come from.
    door: Arc<Door>,
    /// The fake door the channels go through.
    opener: Arc<Opener>,
    /// What the forward reported.
    counters: Arc<Counters>,
    /// The forward's own task: it is stopped when the test ends.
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
    /// Offers a connection and answers with the end the client writes to.
    fn offer(&self, peer: SocketAddr) -> DuplexStream {
        self.door.offer(peer)
    }
}

/// Starts a forward with the schema's own limits.
async fn start() -> Running {
    start_with(LocalLimits::from_settings(&Settings::default())).await
}

/// Starts a forward with the given limits.
async fn start_with(limits: LocalLimits) -> Running {
    let door = Arc::new(Door::new());
    let opener = Arc::new(Opener::new());
    let counters = Arc::new(Counters::default());
    let target = ForwardTarget::new("db-1", 5432);
    let timer = TokioTimer;

    let handle = {
        let door = Arc::clone(&door);
        let opener = Arc::clone(&opener);
        let counters = Arc::clone(&counters);
        tokio::spawn(async move {
            LocalForward::run(&*door, &target, &*opener, &limits, &*counters, &timer).await
        })
    };

    Running {
        door,
        opener,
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

/// A peer address on the loopback, for the connection `index`.
fn peer(index: usize) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 20_000 + index as u16)
}

/// The limits with the given number of connections at once.
fn limits_with(max_connections: usize) -> LocalLimits {
    let mut settings = Settings::default();
    settings
        .set(
            "tunnels.max_connections_per_tunnel",
            &max_connections.to_string(),
        )
        .expect("the key is in the schema");
    LocalLimits::from_settings(&settings)
}

/// The limits with the given bound on the opening.
fn limits_with_timeout(timeout_ms: i64) -> LocalLimits {
    let mut settings = Settings::default();
    settings
        .set("tunnels.connect_timeout_ms", &timeout_ms.to_string())
        .expect("the key is in the schema");
    LocalLimits::from_settings(&settings)
}

// ── the claims ──────────────────────────────────────────────────────────────

/// The bytes cross **both ways**.
///
/// The forward is a listener and a channel, and a copy that carried one way
/// only would still pass a test that wrote once and never read.
#[tokio::test]
async fn a_local_forward_carries_the_bytes_both_ways() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;
    let mut client = running.offer(peer(1));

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
        "the bytes reached the far end and came back"
    );

    // And the forward says so: the bytes are the tunnel's traffic.
    wait_for(|| running.counters.bytes.load(Ordering::SeqCst) >= 36).await;
    assert_eq!(
        running.counters.bytes.load(Ordering::SeqCst),
        36,
        "the bytes were counted once in each direction"
    );

    // And the channel went where the tunnel points.
    wait_for(|| !running.opener.targets().is_empty()).await;
    assert_eq!(
        running.opener.targets()[0],
        ("db-1".to_string(), 5432),
        "the channel was opened for the target the forward was given"
    );
}

/// **A hundred connections** are served and cleaned up.
///
/// A tunnel that leaks a channel per connection is a tunnel that runs the
/// server out of channels after a while.
#[tokio::test]
async fn a_hundred_connections_are_served_and_cleaned_up() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;

    // A hundred connections: each one writes, reads its own bytes back, and
    // closes. The forward's limit (64 at once) holds the rest in the
    // listener's backlog until there is room.
    let mut clients = Vec::new();
    for index in 0..100 {
        let client = running.offer(peer(index));
        clients.push(tokio::spawn(async move {
            let mut client = client;
            let payload = format!("connection {index}");
            client
                .write_all(payload.as_bytes())
                .await
                .expect("the write succeeds");
            let mut buf = vec![0u8; payload.len()];
            client
                .read_exact(&mut buf)
                .await
                .expect("the read succeeds");
            assert_eq!(buf, payload.as_bytes(), "the bytes crossed");
            // The connection is closed here: the client drops its end and
            // the forward's pump sees the end of the stream.
        }));
    }
    for client in clients {
        tokio::time::timeout(BOUND, client)
            .await
            .expect("the client does not hang")
            .expect("the client does not panic");
    }

    // Every channel is closed: the door's count of the open ones is zero.
    wait_for(|| running.opener.live() == 0).await;
    assert_eq!(
        running.opener.live(),
        0,
        "every channel was cleaned up, and none was left open"
    );
    assert_eq!(
        running.opener.opened.load(Ordering::SeqCst),
        100,
        "every connection opened its own channel"
    );
    assert_eq!(
        running.door.asked(),
        100,
        "and every connection was accepted exactly once"
    );
}

/// The **connection limit** holds the next accept.
///
/// The limit is on the connections that are **open at once**, and the next
/// accept **waits**: the backpressure is on the listener's backlog and not
/// on an unbounded list of sockets. With the limit dropped
/// this test fails, because the door would be asked for a second
/// connection while the first is still open.
#[tokio::test]
async fn the_connection_limit_holds_the_next_accept() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start_with(limits_with(1)).await;

    let first = running.offer(peer(1));
    wait_for(|| running.door.asked() == 1).await;

    // The second connection arrives while the first is open. It is **not**
    // accepted: the limit is one.
    let mut second = running.offer(peer(2));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        running.door.asked(),
        1,
        "the second connection was not accepted while the first was open"
    );
    assert_eq!(
        running.opener.opened.load(Ordering::SeqCst),
        1,
        "and no second channel was opened"
    );

    // The first ends: now there is room, and the second is accepted.
    drop(first);
    wait_for(|| running.door.asked() == 2).await;

    // And the second carries its bytes: the forward did not get stuck.
    tokio::time::timeout(BOUND, second.write_all(b"after the first"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");
    let mut buf = [0u8; 15];
    tokio::time::timeout(BOUND, second.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(&buf, b"after the first", "the bytes crossed");
}

/// A channel that does not open in time closes **that socket only**.
///
/// The bound is `tunnels.connect_timeout_ms`, and the failure is **this
/// connection's** end: the socket is closed, the reason is reported, and the
/// forward **keeps listening** — the next connection is served normally.
#[tokio::test]
async fn a_channel_that_does_not_open_in_time_closes_that_socket_only() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start_with(limits_with_timeout(100)).await;
    running.opener.never.store(true, Ordering::SeqCst);

    let mut first = running.offer(peer(1));
    // The channel never opens, so the bound ends the connection: the socket
    // is closed and the client sees the end of the stream.
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(BOUND, first.read(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(read, 0, "the socket was closed and not one byte more came");

    // The forward said why, and it is still listening.
    wait_for(|| running.counters.failures.load(Ordering::SeqCst) == 1).await;
    assert_eq!(
        running.counters.failures.load(Ordering::SeqCst),
        1,
        "the forward reported the one failure"
    );

    // And the next connection is served: **that socket only** was closed.
    running.opener.never.store(false, Ordering::SeqCst);
    let mut second = running.offer(peer(2));
    tokio::time::timeout(BOUND, second.write_all(b"still here"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");
    let mut buf = [0u8; 10];
    tokio::time::timeout(BOUND, second.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(&buf, b"still here", "the forward is still listening");
}

/// The **peer address** is the originator.
///
/// The channel is opened with the address of the peer that connected to the
/// listener, and not with a made-up one — the program's two `direct-tcpip`
/// doors hard-code `127.0.0.1:0`, and the server's log can only name the
/// client if the client says who it is.
#[tokio::test]
async fn the_peer_address_is_the_originator() {
    let _watch = emuterra_tunnels::stall::watch();
    let running = start().await;
    let _client = running.offer(peer(7));

    wait_for(|| !running.opener.originators().is_empty()).await;

    let originators = running.opener.originators();
    assert_eq!(
        originators[0],
        peer(7),
        "the channel was opened for the peer that connected"
    );
    assert!(
        originators[0].ip().is_loopback(),
        "and the peer is on the loopback, where the tunnel's listener is"
    );
}

/// A door whose accepts fail with a given error, in order, then wait forever.
struct FailingDoor {
    errors: Mutex<Vec<io::ErrorKind>>,
    asked: AtomicUsize,
}

impl Listener for FailingDoor {
    type Accepted = Half;

    fn accept(&self) -> BoxFuture<'_, io::Result<(Half, SocketAddr)>> {
        Box::pin(async move {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let next = self.errors.lock().expect("lock").pop();
            match next {
                Some(kind) => Err(io::Error::new(kind, "accept failed")),
                None => std::future::pending().await,
            }
        })
    }
}

/// A transient `accept()` error is waited out, a fatal one ends the forward.
#[tokio::test]
async fn a_transient_accept_error_does_not_end_the_forward() {
    let _watch = emuterra_tunnels::stall::watch();
    let door = FailingDoor {
        errors: Mutex::new(vec![
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::ConnectionAborted,
        ]),
        asked: AtomicUsize::new(0),
    };
    let opener = Opener::new();
    let counters = Counters::default();
    let target = ForwardTarget::new("db-1", 5432);
    let limits = LocalLimits::from_settings(&Settings::default());
    let run = LocalForward::run(&door, &target, &opener, &limits, &counters, &TokioTimer);
    // Still running (not ended by the errors) after both were retried.
    let ended = tokio::time::timeout(Duration::from_millis(500), run).await;
    assert!(ended.is_err(), "the forward keeps listening");
    assert!(
        door.asked.load(Ordering::SeqCst) >= 3,
        "the accept was retried"
    );
}

#[tokio::test]
async fn a_fatal_accept_error_ends_the_forward() {
    let _watch = emuterra_tunnels::stall::watch();
    let door = FailingDoor {
        errors: Mutex::new(vec![io::ErrorKind::InvalidInput]),
        asked: AtomicUsize::new(0),
    };
    let opener = Opener::new();
    let counters = Counters::default();
    let target = ForwardTarget::new("db-1", 5432);
    let limits = LocalLimits::from_settings(&Settings::default());
    let ended = tokio::time::timeout(
        Duration::from_secs(5),
        LocalForward::run(&door, &target, &opener, &limits, &counters, &TokioTimer),
    )
    .await;
    assert!(matches!(ended, Ok(Err(_))));
}
