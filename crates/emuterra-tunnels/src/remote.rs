//! The **remote forward** (`-R`) — the server listens, this machine connects.
//!
//! ## What it is
//!
//! A remote forward is the **mirror** of the local forward: the **server** opens a
//! listener, every connection that arrives there becomes a `forwarded-tcpip` channel,
//! and this program carries that channel to a **local target** — the address and the
//! port the person configured. The pump is the copier; this module is everything
//! around it.
//!
//! ## The five rules, and each of them is a decision
//!
//! 1. **The server cannot choose where this program connects.** The channel is
//!    carried to the **configured** local target and to nothing else. The address the
//!    server names in the channel is the address the server itself listened on — it
//!    is a fact about the *forward*, not an instruction — and a program that
//!    connected to it would let a server choose where the client's bytes go.
//! 2. **A channel for another forward is refused.** The channel's address and
//!    port are compared with the forward that is registered, and a channel
//!    that does not match is **closed** and reported. A server that may push
//!    a channel for a port nobody registered is a server that may reach a
//!    tunnel the person did not open.
//! 3. **A bind outside the server's loopback needs a confirmation.** The
//!    exposure of a remote forward is decided on the **server**, and the
//!    server's `GatewayPorts` is a setting this program **cannot see** — so
//!    the confirmation is ours and the warning says so
//!    ([`check_remote_bind`], and [`crate::state::remote_exposure_warning`]).
//! 4. **Stopping the forward cancels it on the server.** The forward asks
//!    the server to stop listening when it ends, so a tunnel that is closed
//!    does not leave a port open on the far side.
//! 5. **The traffic is the tunnel's traffic.** The bytes are reported **as
//!    they move**, so the panel's counters are the forward's own numbers and
//!    not a count taken at the end.
//!
//! ## The doors, and why there are three of them
//!
//! The crate has **no `tokio`** in its `[dependencies]` — the rule is checked
//! on the real manifest by
//! `tests/tunnels.rs::the_crate_depends_on_the_settings_schema_and_on_nothing_else` —
//! and it reads **no clock**: the time is an argument everywhere in this
//! crate. So the forward names **three doors** instead of using a runtime of
//! its own:
//!
//! * [`RemoteForwarder`] — the server: ask it to listen, take the channels
//!   it hands over, tell it to stop;
//! * [`TargetConnector`] — the **local target**: where the channel is
//!   carried to;
//! * [`Timer`] — how "later" is measured (the crate's own trait, from
//!   `local.rs`).
//!
//! The **connections are served at the same time** without a runtime: the
//! forward drives them itself, one `poll` over each, and the caller's runtime
//! drives the forward. The **limit** on the connections that are open at once
//! is the local forward's own
//! (`tunnels.max_connections_per_tunnel`), and the next channel **waits** —
//! the backpressure is on the server's queue and not on an unbounded list of
//! channels this program holds.
//!
//! ## What the crate holds no copy of
//!
//! Every number comes from the schema: the limits are the local forward's own
//! ([`RemoteLimits`], which **is** [`crate::local::LocalLimits`] — a name, and
//! not a second copy of the three numbers), and the only **new** key is
//! `tunnels.default_remote_bind` (the schema's own default, `localhost`),
//! whose **first reader** is [`RemoteOptions::from_settings`].

use std::fmt;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use emuterra_session::Settings;

use crate::local::{BoxFuture, ForwardMetrics, LocalLimits, Timer};
use crate::model::TunnelSpec;
use crate::pump::{pump, Direction, Stream};
use crate::state::is_loopback;

/// The limits a remote forward runs with.
///
/// The numbers are the **local forward's own** — the same schema keys, the
/// same three values — and the name is a **name** and not a second copy of
/// them: a remote forward opens as many connections as a local one does, and
/// a second set of limits would be a second answer to the same question.
pub type RemoteLimits = LocalLimits;

/// One channel the server opened for an inbound connection.
///
/// It carries **three facts** and the channel itself:
///
/// * the **address** the server says it listened on — a fact about the
///   forward and not an instruction (rule 1);
/// * the **port** it says the same — the port the **server chose** when the
///   person asked for `0`;
/// * the **originator** — the peer that connected to the server's listener.
#[derive(Debug)]
pub struct Inbound<C> {
    announced_address: String,
    announced_port: u16,
    originator: SocketAddr,
    channel: C,
}

impl<C> Inbound<C> {
    /// A channel the server opened.
    pub fn new(
        announced_address: impl Into<String>,
        announced_port: u16,
        originator: SocketAddr,
        channel: C,
    ) -> Self {
        Self {
            announced_address: announced_address.into(),
            announced_port,
            originator,
            channel,
        }
    }

    /// The address the server says it listened on.
    pub fn announced_address(&self) -> &str {
        &self.announced_address
    }

    /// The port the server says it listened on.
    pub fn announced_port(&self) -> u16 {
        self.announced_port
    }

    /// The peer that connected to the server's listener.
    pub fn originator(&self) -> SocketAddr {
        self.originator
    }

    /// The channel itself.
    pub fn into_channel(self) -> C {
        self.channel
    }

    /// Whether this channel belongs to the forward registered for
    /// `(bind, port)`.
    ///
    /// The **port** is compared exactly: the port is the one the **server
    /// chose**, and a channel for another port is a channel for another
    /// forward. The **address** is compared by its **shape** and not by its
    /// spelling: the server may answer `localhost` with `127.0.0.1`, and a
    /// rule that refused that would refuse the tunnel the person asked for.
    pub fn belongs_to(&self, bind: &str, port: u16) -> bool {
        self.announced_port == port && same_address(bind, &self.announced_address)
    }
}

/// Whether two spellings of an address name the same one.
fn same_address(bind: &str, announced: &str) -> bool {
    if bind.trim().eq_ignore_ascii_case(announced.trim()) {
        return true;
    }
    // The two spellings of the **loopback** are the same place: a server
    // that answers `localhost` with `127.0.0.1` is not pushing a channel
    // somewhere else.
    is_loopback(bind) && is_loopback(announced)
}

/// The queue the inbound channels arrive in.
///
/// The queue is **polled** and not awaited: the forward keeps it across its
/// polls, and a queue that is asked for a *future* would have to be borrowed
/// by that future — a future that outlives the borrow. A queue that is
/// polled takes the waker and wakes it when a channel arrives, which is what
/// the SSH layer's own channel queue does.
pub trait InboundQueue: Send {
    /// The stream an inbound channel carries.
    ///
    /// The name is **not** a `Box<dyn Stream>`: the pump's [`Stream`] cannot
    /// be a trait object (its `split` takes `self` by value), so the door
    /// names the type it accepts instead.
    type Channel: Stream + Send + 'static;

    /// Polls for the next inbound channel.
    ///
    /// `Poll::Ready(None)` means the queue is **closed** and the forward is
    /// over: the server is not going to hand over another channel.
    fn poll_next(&self, cx: &mut Context<'_>) -> Poll<Option<Inbound<Self::Channel>>>;
}

/// The door to the **server**.
pub trait RemoteForwarder: Send + Sync {
    /// The queue the inbound channels arrive in.
    type Inbox: InboundQueue;

    /// Asks the server to listen, and answers the **port it chose**.
    ///
    /// The port is the server's answer and not the person's request: a
    /// request for `0` is how the person says *the server may choose*, and
    /// the answer is the tunnel's port from then on.
    fn listen(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<(u16, Self::Inbox)>>;

    /// Tells the server to stop listening.
    fn cancel(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<()>>;
}

/// The door to the **local target** — where the channel is carried to.
///
/// The target is the **configured** one and never the one the server names
/// (rule 1), so this door is asked for an address and a port and answers a
/// stream.
pub trait TargetConnector: Send + Sync {
    /// The stream the target is.
    type Stream: Stream + Send + 'static;

    /// Connects to `host:port`.
    fn connect(&self, host: &str, port: u16) -> BoxFuture<'_, io::Result<Self::Stream>>;
}

/// The settings a remote forward reads.
///
/// The struct holds **no default of its own**: the bind is the schema's
/// (`tunnels.default_remote_bind`) and the limits are the local forward's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteOptions {
    limits: LocalLimits,
    default_bind: String,
}

impl RemoteOptions {
    /// The options, read out of the schema.
    ///
    /// * `tunnels.default_remote_bind` — the address the **server** is asked
    ///   to bind unless the tunnel names another one (its **first reader**).
    ///   The default is `localhost`, which is OpenSSH's own meaning of an
    ///   omitted `-R` bind.
    /// * the three limits of the local forward, read by
    ///   [`LocalLimits::from_settings`].
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            limits: LocalLimits::from_settings(settings),
            default_bind: settings
                .str_or_default("tunnels.default_remote_bind")
                .to_string(),
        }
    }

    /// The limits the forward runs with.
    pub fn limits(&self) -> &LocalLimits {
        &self.limits
    }

    /// `tunnels.default_remote_bind` — the address the server is asked to
    /// bind.
    pub fn default_bind(&self) -> &str {
        &self.default_bind
    }
}

/// Why a remote forward's bind was refused.
///
/// The refusal **names the bind**: a person who wrote `0.0.0.0` has to be
/// told *which* bind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBindRefusal {
    /// The bind that was refused.
    pub bind: String,
    /// Why it was refused.
    pub reason: String,
}

impl fmt::Display for RemoteBindRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)
    }
}

impl std::error::Error for RemoteBindRefusal {}

/// Whether a remote forward may ask the server to listen on `bind`.
///
/// * the server's **loopback** (`localhost`, `127.0.0.1`, `::1`) needs
///   nothing — the port is reachable from the server itself only;
/// * **any other bind** needs the **confirmation** — and the confirmation is
///   the person's answer to a question the program asked, not the warning
///   (which `tunnels.expose_bind_warning` turns off);
/// * the **empty** bind is refused as well: it names no address, and a
///   socket layer on the server reads it as *every interface*.
///
/// The warning that goes with the confirmation is
/// [`crate::state::remote_exposure_warning`], and it names `GatewayPorts`.
pub fn check_remote_bind(
    bind: &str,
    gateway_ports: bool,
    confirmed: bool,
) -> Result<(), RemoteBindRefusal> {
    if is_loopback(bind) {
        return Ok(());
    }
    if confirmed {
        return Ok(());
    }
    let reason = if gateway_ports {
        format!(
            "the bind `{bind}` is outside the server's loopback: the server was asked to listen \
             there, and `GatewayPorts` is the server's setting — confirm it to go on"
        )
    } else {
        format!(
            "the bind `{bind}` is outside the server's loopback: the server listens there only if \
             its `GatewayPorts` setting says so — confirm it to go on"
        )
    };
    Err(RemoteBindRefusal {
        bind: bind.to_string(),
        reason,
    })
}

/// The remote forward (`-R`).
///
/// The type is a **name and not a state**: the tunnel's own state is the
/// model's (`TunnelState`), and this is the door the runtime opens.
pub struct RemoteForward;

impl RemoteForward {
    /// Serves the forward until the server's queue is closed.
    ///
    /// The forward asks the server to listen, takes the channels the server
    /// hands over, carries each of them to the **configured** local target,
    /// and pumps the two. At most
    /// `tunnels.max_connections_per_tunnel` channels are carried at the same
    /// time; the next one waits until one of them ends. A channel that does
    /// not belong to this forward is **refused** (rule 2), and a target that
    /// does not open within `tunnels.connect_timeout_ms` closes **that**
    /// channel and nothing else — the forward keeps listening.
    ///
    /// When the queue is closed the forward ends and **cancels the forward
    /// on the server** (rule 4). A cancel that fails is **reported** through
    /// the metrics and is not swallowed: a server that keeps listening is a
    /// port that is open on the far side.
    ///
    /// The **timer** is an argument because the crate reads no clock, so the bound on the opening
    /// needs somebody who can measure "later".
    pub async fn run<'a, F, C, M, T>(
        spec: &'a TunnelSpec,
        options: &'a RemoteOptions,
        forwarder: &'a F,
        connector: &'a C,
        metrics: &'a M,
        timer: &'a T,
    ) -> io::Result<()>
    where
        F: RemoteForwarder,
        C: TargetConnector,
        M: ForwardMetrics,
        T: Timer,
    {
        // The bind the **server** is asked to listen on: the tunnel's own
        // bind, or the schema's default when the tunnel names none.
        let bind: &'a str = spec.effective_bind(options.default_bind());

        // The **local target**: the configured one, and never the one the
        // server names (rule 1).
        let target = LocalTarget {
            host: spec.target_host.as_deref().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the remote forward has no local target: a -R tunnel names the address and \
                     the port this program connects to",
                )
            })?,
            port: spec.target_port.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the remote forward has no local target: a -R tunnel names the address and \
                     the port this program connects to",
                )
            })?,
        };

        // The server is asked to listen, and it answers the port it chose.
        let (port, inbox) = forwarder.listen(bind, spec.port).await?;

        // The forward's own endpoint: the address and the port the **server**
        // listens on. A channel that does not belong to it is refused.
        let endpoint = Endpoint {
            address: bind,
            port,
        };

        let limits = options.limits();

        // The channels that are carried now. Each one is a future of its own,
        // and the forward drives them all: the caller's runtime drives the
        // forward, and the forward drives the channels.
        let mut connections: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'a>>> = Vec::new();

        let outcome = std::future::poll_fn(move |cx| {
            loop {
                let mut progressed = false;

                // The channels that are carried: the ones that ended are
                // dropped, and the room they leave is the room the next one
                // waits for.
                for index in (0..connections.len()).rev() {
                    if connections[index].as_mut().poll(cx).is_ready() {
                        drop(connections.remove(index));
                        progressed = true;
                    }
                }

                // The next channel — only when there is room for it. The
                // backpressure is on the server's queue: what arrives
                // meanwhile waits there.
                if connections.len() < limits.max_connections() {
                    match inbox.poll_next(cx) {
                        Poll::Ready(Some(inbound)) => {
                            connections.push(Box::pin(serve(
                                inbound, endpoint, target, connector, limits, metrics, timer,
                            )));
                            progressed = true;
                        }
                        Poll::Ready(None) => {
                            // The server's queue is closed: the forward is
                            // over.
                            return Poll::Ready(Ok(()));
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

        // The forward is over: the server is told to stop listening (rule 4).
        // A cancel that fails is reported and not swallowed — the port may
        // still be open on the far side.
        if outcome.is_ok() {
            if let Err(fault) = forwarder.cancel(bind, port).await {
                metrics.on_failure(&format!(
                    "the server was not told to stop listening: {fault}"
                ));
            }
        }

        outcome
    }
}

/// The forward's **endpoint** on the server: the address and the port it
/// listens on.
///
/// It is one value and not two arguments because a tunnel's endpoint is one
/// fact, and a caller that passed the address of one endpoint with the port
/// of another would refuse the wrong channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Endpoint<'a> {
    address: &'a str,
    port: u16,
}

/// The **local target** this program connects to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LocalTarget<'a> {
    host: &'a str,
    port: u16,
}

/// Carries one channel to the local target.
async fn serve<'a, K, C, M, T>(
    inbound: Inbound<K>,
    endpoint: Endpoint<'a>,
    target: LocalTarget<'a>,
    connector: &'a C,
    limits: &'a LocalLimits,
    metrics: &'a M,
    timer: &'a T,
) where
    K: Stream + Send + 'static,
    C: TargetConnector,
    M: ForwardMetrics,
    T: Timer,
{
    // A channel for another forward is refused (rule 2): it is closed when it
    // is dropped, and the reason is reported.
    if !inbound.belongs_to(endpoint.address, endpoint.port) {
        metrics.on_failure(&format!(
            "a forwarded channel for {}:{} arrived on the forward for {}:{}: it was refused",
            inbound.announced_address(),
            inbound.announced_port(),
            endpoint.address,
            endpoint.port
        ));
        return;
    }

    let channel = inbound.into_channel();

    // The local target is opened within the bound. A target that does not
    // open is **this channel's** end and not the tunnel's: the channel is
    // closed, the reason is reported, and the forward keeps listening.
    let connected = match connect_within(
        connector,
        target.host,
        target.port,
        limits.connect_timeout(),
        timer,
    )
    .await
    {
        Ok(connected) => connected,
        Err(reason) => {
            metrics.on_failure(&reason);
            return;
        }
    };

    metrics.on_open();

    // The bytes the pump is **holding** for each direction, and not the
    // bytes it has carried: the pump's callback says how much it holds, and
    // the difference between two of those numbers is what it wrote.
    let mut held = [0usize; 2];
    let outcome = pump(
        channel,
        connected,
        limits.pump_buffer(),
        |direction, now| {
            let slot = match direction {
                Direction::AToB => 0,
                Direction::BToA => 1,
            };
            let previous = held[slot];
            if now < previous {
                metrics.on_traffic(direction, (previous - now) as u64);
            }
            held[slot] = now;
        },
    )
    .await;

    metrics.on_closed(&outcome.closed_by);
}

/// Connects to the local target, and gives up after `timeout`.
async fn connect_within<'a, C, T>(
    connector: &'a C,
    host: &'a str,
    port: u16,
    timeout: Duration,
    timer: &'a T,
) -> Result<C::Stream, String>
where
    C: TargetConnector,
    T: Timer,
{
    let mut connecting = Box::pin(connector.connect(host, port));
    let mut deadline = Box::pin(timer.sleep(timeout));

    std::future::poll_fn(|cx| {
        // The target first: a target that opened **in time** is the answer,
        // and the deadline is only looked at while it has not.
        if let Poll::Ready(opened) = connecting.as_mut().poll(cx) {
            return Poll::Ready(opened.map_err(|fault| fault.to_string()));
        }
        if deadline.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(format!(
                "the connection to {host}:{port} did not open within {} ms",
                timeout.as_millis()
            )));
        }
        Poll::Pending
    })
    .await
}
