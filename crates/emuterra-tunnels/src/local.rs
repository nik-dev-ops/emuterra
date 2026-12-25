//! The **local forward** (`-L`) — a listener here, a channel there.
//!
//! ## What it is
//!
//! A local forward is a **listener** on this machine and **one channel** per accepted
//! connection: the bytes that arrive on the socket are carried to the far end over a
//! `direct-tcpip` channel, and the bytes that come back are carried to the socket.
//! The pump is the copier; this module is everything around it.
//!
//! ## The five rules, and each of them is a decision
//!
//! 1. **The originator is the accepted peer.** The channel is opened with the address
//!    of the peer that connected, and not with a made-up one — the program's two
//!    `direct-tcpip` doors hard-code `127.0.0.1:0`, and the server's log can only
//!    name the client if the client says who it is.
//! 2. **At most `tunnels.max_connections_per_tunnel` connections are open at
//!    once, and the next accept *waits*.** The backpressure is on the
//!    **listener** — the operating system's backlog holds the pending
//!    connections — and not on an unbounded list of sockets this program
//!    holds. A forward that accepts without a bound is a program that runs
//!    out of memory on a busy port.
//! 3. **The channel opens within `tunnels.connect_timeout_ms`.** A channel
//!    that does not open in time is **that connection's** end and not the
//!    tunnel's: the socket is closed, the reason is reported, and the
//!    forward **keeps listening**.
//! 4. **A failed open closes that one socket.** The forward does not stop,
//!    does not fail the tunnel and does not close the other connections.
//! 5. **The pump's traffic is the tunnel's traffic.** The bytes are reported
//!    as they move, so the panel's counters and its sparkline are the
//!    forward's own numbers and not a count taken at the end.
//!
//! ## Why there is no runtime in this crate
//!
//! The crate has **no `tokio`** in its `[dependencies]` — the rule is
//! checked on the real manifest by
//! `tests/tunnels.rs::the_crate_depends_on_the_settings_schema_and_on_nothing_else` —
//! and it reads **no clock**: the time is an argument (the crate's own rule,
//! and the same reason the model is sans-IO). So the forward names **three
//! doors** instead of using a runtime of its own:
//!
//! * [`Listener`] — where the connections come from,
//! * [`ChannelOpener`] — where the channels go, and
//! * [`Timer`] — how "later" is measured.
//!
//! The **connections are served at the same time** without a runtime: the
//! forward drives them itself, one `poll` over each, and the caller's
//! runtime drives the forward. A forward that served one connection at a
//! time would be a forward that a browser and an `ssh` could not use at the
//! same time — and the limit of 64 at a time says that
//! concurrency is the rule and not an accident.
//!
//! ## What the crate holds no copy of
//!
//! Every number comes from the schema: [`LocalLimits::from_settings`] reads
//! `tunnels.max_connections_per_tunnel` and `tunnels.connect_timeout_ms`
//! (their **first product readers**) and `ssh.io_chunk_bytes` — the SSH
//! layer's own I/O block, which is the size of the blocks this forward
//! moves, because the channel it pumps **is** an SSH channel. The crate
//! holds no default of its own: a value outside the schema's range never
//! reaches here, because the schema clamps it.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use emuterra_session::Settings;

use crate::opener::ChannelOpener;
use crate::pump::{pump, ClosedBy, Direction, Stream};

/// Where a local forward points: the host and the port on the far side.
///
/// The two are **one** value and not two arguments, because a tunnel's
/// target is one fact — the thing the far end connects to — and a caller
/// that passed a host and a port separately could pass the port of one
/// target with the host of another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardTarget {
    host: String,
    port: u16,
}

impl ForwardTarget {
    /// The target `host:port`.
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }

    /// The host on the far side.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port on the far side.
    pub fn port(&self) -> u16 {
        self.port
    }
}

/// A future that is **boxed**.
///
/// The name is the point: the forward **keeps** the accept across its polls,
/// and a kept future needs a type that can be written down. The alias keeps
/// the complex type in one place instead of in every signature that names it.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The door the connections come from.
///
/// The listener is the program's **own** listener — the one the tunnel
/// bound — and it is asked for the next connection over and over. The
/// trait is `Send + Sync` because the forward holds one listener and uses
/// it from its own task.
pub trait Listener: Send + Sync {
    /// The stream an accepted connection is.
    ///
    /// The name is **not** a `Box<dyn Stream>`: the pump's [`Stream`] cannot
    /// be a trait object (its `split` takes `self` by value), so the door
    /// names the type it accepts instead.
    type Accepted: Stream + Send + 'static;

    /// Accepts the next connection.
    ///
    /// The **address of the peer** is part of the answer and not something
    /// the forward guesses: it is the channel's originator.
    ///
    /// The future is **boxed**, because the forward keeps it across its
    /// polls — a kept future needs a name, and [`BoxFuture`] is that name.
    fn accept(&self) -> BoxFuture<'_, io::Result<(Self::Accepted, SocketAddr)>>;
}

/// The numbers a local forward runs with.
///
/// The struct holds **no default of its own**: every number is read out of
/// the schema, and the schema clamps a value outside its range, so a limit
/// of zero — a tunnel that serves nobody — cannot be built here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalLimits {
    max_connections: usize,
    connect_timeout: Duration,
    pump_buffer: usize,
}

impl LocalLimits {
    /// The limits, read out of the schema.
    ///
    /// * `tunnels.max_connections_per_tunnel` — how many connections are
    ///   open at once (its **first reader**).
    /// * `tunnels.connect_timeout_ms` — how long a channel may take to open
    ///   (its **first reader**).
    /// * `ssh.io_chunk_bytes` — the size of the blocks the pump moves. The
    ///   tunnel's channel **is** an SSH channel, so the block is the SSH
    ///   layer's own; the local forward has no key
    ///   of its own for it, and a number written down here would be a
    ///   second copy of one the schema already holds.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            max_connections: count(settings, "tunnels.max_connections_per_tunnel"),
            connect_timeout: Duration::from_millis(millis(settings, "tunnels.connect_timeout_ms")),
            pump_buffer: count(settings, "ssh.io_chunk_bytes"),
        }
    }

    /// How many connections are open at once.
    pub fn max_connections(&self) -> usize {
        self.max_connections
    }

    /// How long a channel may take to open.
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// The size of the pump's buffer, in bytes.
    pub fn pump_buffer(&self) -> usize {
        self.pump_buffer
    }
}

/// Reads an integer setting and answers it as a count.
///
/// The schema's ranges start at one, and the schema clamps a value outside
/// them — so the number that arrives here is already inside the range. The
/// floor is kept anyway: a count of zero would be a tunnel that serves
/// nobody, and a program that cannot do its job is worse than a wrong
/// number in a log.
fn count(settings: &Settings, key: &str) -> usize {
    usize::try_from(settings.int_or_default(key))
        .unwrap_or(1)
        .max(1)
}

/// Reads an integer setting and answers it as a number of milliseconds.
fn millis(settings: &Settings, key: &str) -> u64 {
    u64::try_from(settings.int_or_default(key)).unwrap_or(0)
}

/// What the forward tells the caller while it runs.
///
/// The forward reads **no clock**: the caller owns the time and the
/// counters, and the forward reports **facts** — a connection opened, bytes
/// moved, a connection ended, a connection that could not be served.
///
/// The four calls are four different facts, and the difference is the point:
/// a connection that **ended** is not a connection that **failed** (the
/// pump's own rule), and a connection that could not be **served** is not
/// the tunnel failing either — the forward keeps listening.
pub trait ForwardMetrics: Send + Sync {
    /// A channel was opened for a connection.
    fn on_open(&self);

    /// A connection ended, and this is why.
    fn on_closed(&self, closed_by: &ClosedBy);

    /// Bytes moved in one direction.
    ///
    /// `Direction::AToB` is the bytes that came **from the local peer** and
    /// went to the far end; `Direction::BToA` is the bytes that came back.
    fn on_traffic(&self, direction: Direction, bytes: u64);

    /// A connection could not be served, and the reason is kept.
    fn on_failure(&self, reason: &str);
}

/// The door to "later".
///
/// The crate has **no clock of its own** — the time is an argument
/// everywhere — and a rule that can only be reached through real timing is
/// a rule nobody can test. So the forward asks a **timer** how long it may
/// wait, and the caller answers with the runtime it already has.
pub trait Timer: Send + Sync {
    /// A future that completes after `delay`.
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send + '_;
}

/// The first pause after a transient accept error.
pub(crate) const ACCEPT_BACKOFF_FIRST: Duration = Duration::from_millis(10);
/// The longest pause between two accepts that fail.
pub(crate) const ACCEPT_BACKOFF_MAX: Duration = Duration::from_secs(1);

/// Whether an `accept()` error is **this connection's or the moment's** and
/// not the listener's: a connection that was reset before it was accepted,
/// or a process that is out of file descriptors or buffers. The forward
/// waits and accepts again instead of ending.
pub(crate) fn is_transient_accept_error(error: &io::Error) -> bool {
    use io::ErrorKind as K;
    if matches!(
        error.kind(),
        K::ConnectionAborted | K::ConnectionReset | K::Interrupted | K::WouldBlock | K::TimedOut
    ) {
        return true;
    }
    // EMFILE/ENFILE/ENOBUFS/ENOMEM on Linux; WSAEMFILE/WSAENOBUFS on Windows.
    matches!(
        error.raw_os_error(),
        Some(23 | 24 | 12 | 105 | 10024 | 10055)
    )
}

/// The accept that is **in flight**: the listener's own future, kept across
/// the forward's polls.
///
/// The struct is the name for a type that would otherwise be written out
/// twice: a kept future needs a name, and a name that holds a type keeps
/// the signature short.
struct Accept<'a, L>
where
    L: Listener,
{
    /// The listener's future.
    future: BoxFuture<'a, io::Result<(L::Accepted, SocketAddr)>>,
}

/// The local forward (`-L`).
///
/// The type is a **name and not a state**: the tunnel's own state is the
/// model's (`TunnelState`), and this is the door the runtime opens.
pub struct LocalForward;

impl LocalForward {
    /// Serves the forward until the listener fails.
    ///
    /// The forward accepts, opens a channel per accepted connection, pumps
    /// the two, and serves **up to
    /// `tunnels.max_connections_per_tunnel` connections at the same time**;
    /// the next accept waits until one of them ends. A channel that does
    /// not open within `tunnels.connect_timeout_ms` closes **that** socket
    /// and nothing else, and the forward keeps listening.
    ///
    /// The **timer** is an argument because the crate reads no clock, so the bound on the opening
    /// needs somebody who can measure "later" — and a bound that could only
    /// be tested with real timing would be a bound nobody tests.
    ///
    /// The answer is the listener's own failure: a listener that cannot
    /// accept any more is not a tunnel that failed, and the caller is the
    /// one that classifies the failure.
    pub async fn run<'a, L, O, M, T>(
        listener: &'a L,
        target: &'a ForwardTarget,
        opener: &'a O,
        limits: &'a LocalLimits,
        metrics: &'a M,
        timer: &'a T,
    ) -> io::Result<()>
    where
        L: Listener,
        O: ChannelOpener,
        M: ForwardMetrics,
        T: Timer,
    {
        // The connections that are open now. Each one is a future of its
        // own, and the forward drives them all: the caller's runtime drives
        // the forward, and the forward drives the connections.
        let mut connections: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'a>>> = Vec::new();
        // The accept that is in flight. It is kept across the polls, so it
        // is a boxed future and not a local of the closure.
        let mut accept: Option<Accept<'a, L>> = None;
        // After a transient accept error: the pause, and the next pause.
        let mut backoff: Option<BoxFuture<'a, ()>> = None;
        let mut delay = ACCEPT_BACKOFF_FIRST;

        let outcome = std::future::poll_fn(move |cx| {
            loop {
                let mut progressed = false;

                // The connections that are open: the ones that ended are
                // dropped, and the room they leave is the room the next
                // accept waits for.
                for index in (0..connections.len()).rev() {
                    if connections[index].as_mut().poll(cx).is_ready() {
                        // The connection is over: its streams are dropped with
                        // it, and the room it leaves is room for the next.
                        drop(connections.remove(index));
                        progressed = true;
                    }
                }

                // The next accept — only when there is room for it. The
                // backpressure is on the listener: the operating system's
                // backlog holds what arrives meanwhile.
                if let Some(pause) = backoff.as_mut() {
                    if pause.as_mut().poll(cx).is_pending() {
                        return Poll::Pending;
                    }
                    backoff = None;
                    progressed = true;
                }
                if backoff.is_none() && connections.len() < limits.max_connections() {
                    if accept.is_none() {
                        accept = Some(Accept {
                            future: listener.accept(),
                        });
                    }
                    let pending = accept
                        .as_mut()
                        .expect("the accept future is there")
                        .future
                        .as_mut();
                    match pending.poll(cx) {
                        Poll::Ready(Ok((accepted, peer))) => {
                            accept = None;
                            delay = ACCEPT_BACKOFF_FIRST;
                            connections.push(Box::pin(serve::<L, O, M, T>(
                                accepted, peer, target, opener, limits, metrics, timer,
                            )));
                            progressed = true;
                        }
                        Poll::Ready(Err(fault)) => {
                            accept = None;
                            // A transient error is waited out; only a fatal
                            // one ends the forward.
                            if !is_transient_accept_error(&fault) {
                                return Poll::Ready(Err(fault));
                            }
                            backoff = Some(Box::pin(timer.sleep(delay)));
                            delay = (delay * 2).min(ACCEPT_BACKOFF_MAX);
                            progressed = true;
                        }
                        Poll::Pending => {}
                    }
                }

                if !progressed {
                    return Poll::Pending;
                }
            }
        })
        .await;

        outcome
    }
}

/// Serves one connection: open the channel, then pump the two.
async fn serve<'a, L, O, M, T>(
    accepted: L::Accepted,
    peer: SocketAddr,
    target: &'a ForwardTarget,
    opener: &'a O,
    limits: &'a LocalLimits,
    metrics: &'a M,
    timer: &'a T,
) where
    L: Listener,
    O: ChannelOpener,
    M: ForwardMetrics,
    T: Timer,
{
    let channel = match open_within(opener, target, peer, limits.connect_timeout(), timer).await {
        Ok(channel) => channel,
        Err(reason) => {
            // The failure is **this connection's** and not the tunnel's: the
            // socket is closed when it is dropped, and the forward keeps
            // listening.
            metrics.on_failure(&reason);
            return;
        }
    };

    metrics.on_open();

    // The bytes the pump is **holding** for each direction, and not the
    // bytes it has carried: the pump's callback says how much it holds, and
    // the difference between two of those numbers is what it wrote. The
    // difference is exact — the pump reads only into an empty buffer, so
    // the bytes it holds are the bytes it has not written yet, and at the
    // end of the stream it holds none.
    let mut held = [0usize; 2];
    let outcome = pump(accepted, channel, limits.pump_buffer(), |direction, now| {
        let slot = match direction {
            Direction::AToB => 0,
            Direction::BToA => 1,
        };
        let previous = held[slot];
        if now < previous {
            metrics.on_traffic(direction, (previous - now) as u64);
        }
        held[slot] = now;
    })
    .await;

    metrics.on_closed(&outcome.closed_by);
}

/// Opens the channel, and gives up after `timeout`.
async fn open_within<'a, O, T>(
    opener: &'a O,
    target: &'a ForwardTarget,
    peer: SocketAddr,
    timeout: Duration,
    timer: &'a T,
) -> Result<O::Channel, String>
where
    O: ChannelOpener,
    T: Timer,
{
    let mut opening = Box::pin(opener.open(target.host(), target.port(), peer));
    let mut deadline = Box::pin(timer.sleep(timeout));

    std::future::poll_fn(|cx| {
        // The channel first: a channel that opened **in time** is the
        // answer, and the deadline is only looked at while it has not.
        if let Poll::Ready(opened) = opening.as_mut().poll(cx) {
            return Poll::Ready(opened.map_err(|fault| fault.to_string()));
        }
        if deadline.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(format!(
                "the channel to {}:{} did not open within {} ms",
                target.host(),
                target.port(),
                timeout.as_millis()
            )));
        }
        Poll::Pending
    })
    .await
}
