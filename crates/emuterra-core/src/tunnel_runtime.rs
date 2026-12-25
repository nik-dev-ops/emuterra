//! The **tunnel runtime** — reconnect, autostart, `exit_on_failure`.
//!
//! ## What this module is
//!
//! The tunnels crate (`emuterra-tunnels`) is **sans-IO**: it holds the model,
//! the state machine, the retry rule and the three forwards, and every forward
//! asks a **door** to open its channels. This module is the **runtime** —
//! the thing that owns the doors, the listeners, the running forwards and the
//! pure state machine, and that decides *when* a tunnel is started again.
//!
//! ## The five rules, and each of them is a decision
//!
//! 1. **The state is the model's.** The runtime owns a [`TunnelManager`] and
//!    changes nothing itself: every transition goes through the manager, so the
//!    panel and the runtime cannot disagree about which state a tunnel is in.
//! 2. **The time is an argument.** The runtime asks a [`Clock`] for the time
//!    and for the jitter's draw, so a test can hand it a fake clock and get
//!    the same answer every run — the same rule the tunnels crate keeps, and
//!    the same reason.
//! 3. **A failure is classified by the tunnels crate.** A **permanent** failure
//!    (a refused password, a changed host key, a taken port) stays `Failed` and
//!    is **not** retried: retrying a refused password every five minutes locks
//!    accounts. A **transient** one goes to `Backoff` and comes back after the
//!    delay of the retry rule.
//! 4. **The tunnels have their own connections**. The terminal's session keeps
//!    its own connection; the tunnels' registry ([`HostConnections`]) holds one
//!    connection per **resolved** host, and five tunnels to one host
//!    authenticate once.
//! 5. **`exit_on_failure` is an event, not an action.** The runtime does not
//!    know what a session is: it **reports** that a session's tunnel failed and
//!    the session is to be closed, and the caller — the window — closes it.
//!
//! ## Why the runtime drives the manager in **steps**
//!
//! The runtime does not sleep and hope: it is asked to [`TunnelRuntime::tick`],
//! and the tick (1) takes in what the running forwards reported, (2) starts
//! the tunnels whose backoff has run out, and (3) takes the sessions that are
//! to be closed. A window calls the tick from its frame loop; the CLI calls it
//! from its loop. A runtime that slept inside itself would be a runtime whose
//! timing no test could reach.
//!
//! ## What this module does **not** do
//!
//! It does not draw the panel (that is the UI crate's), it does not read the
//! stored tunnels (the store is `emuterra-session`'s) and it does not decide
//! what a **session** is — the `exit_on_failure` event names the session and
//! stops there.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_session::bookmarks::Bookmark;
use emuterra_session::Settings;
use emuterra_tunnels::{
    from_stored, BoxFuture, ClosedBy, Direction, FailureKind, ForwardMetrics, ForwardTarget,
    Listener, LocalForward, LocalLimits, RemoteForward, RemoteForwarder, RemoteOptions, SocksAuth,
    SocksLimits, SocksListener, SocksOpener, SocksProxy, SocksTimeouts, SocksVerifier,
    TargetConnector, Timer, TrafficRing, TunnelError, TunnelId, TunnelKind, TunnelManager,
    TunnelMetrics, TunnelSettings, TunnelSpec, TunnelState, TunnelView,
};

use crate::tunnels::{
    HostConnections, SshChannel, SshForwarder, SshInbox, SshOpener, TokioStream, TunnelFailure,
};

// ---------------------------------------------------------------------------
// The clock
// ---------------------------------------------------------------------------

/// The clock the runtime reads.
///
/// ## Why it is a trait
///
/// The tunnels crate reads **no clock** — the time is an argument there — and
/// the runtime keeps that rule: the time it hands to the manager is the time
/// this clock says, so a test can move it and get the same answer every run.
/// The **jitter's draw** is an argument for the same reason: a policy that
/// drew the number itself could only be checked statistically, and a
/// statistical check is not a check.
pub trait Clock: Send + Sync {
    /// The time now.
    fn now(&self) -> Instant;

    /// A draw in `0.0..=1.0` for the reconnect's jitter.
    fn random_unit(&self) -> f64;
}

/// The clock of the product: the system clock and the system's entropy.
///
/// The draw is taken from the OS entropy source (`getrandom`, already in
/// this crate's closure) and not from a thread-local generator, so two
/// processes do not draw the same series.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn random_unit(&self) -> f64 {
        let mut bytes = [0u8; 8];
        if getrandom::fill(&mut bytes).is_err() {
            // The middle of the range: a draw that cannot be taken is not a
            // reason to skip the jitter, and the middle is the least
            // remarkable of the draws.
            return 0.5;
        }
        let value = u64::from_le_bytes(bytes);
        // The top 53 bits are the fraction.
        ((value >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

// ---------------------------------------------------------------------------
// The door the runtime opens a tunnel through
// ---------------------------------------------------------------------------

/// Where a running tunnel reports its end.
///
/// The reporter is called **once** per tunnel: with `Ok(())` when the tunnel
/// ended without a failure and with the failure when it failed. It is
/// `Fn` and not `FnMut` because it is called from the tunnel's own task.
pub type Reporter = Arc<dyn Fn(TunnelId, Result<(), TunnelFailure>) + Send + Sync>;

/// The driver that opens a tunnel.
///
/// ## Why it is a trait
///
/// The runtime owns **when** a tunnel starts and **when** it is tried again;
/// the driver owns **how** it runs — the listener, the channels and the
/// forward. The seam is what lets the runtime's rules (the backoff, the
/// autostart, the `exit_on_failure` event) be tested without a host and
/// without a socket, while the SSH-backed driver of this crate is the
/// product's own.
pub trait TunnelDriver: Send + Sync {
    /// Starts the tunnel and answers when it is **open**.
    ///
    /// The answer is the outcome of the **opening** — the listener bound, the
    /// forward registered on the server — and not the end of the tunnel: a
    /// tunnel that runs for hours must not hold the caller for hours. What
    /// happens later is reported through `report`.
    ///
    /// A tunnel that could not be opened answers with the failure, and the
    /// failure is **classified**: a taken port and a refused password are
    /// permanent, a dropped connection is transient.
    fn start(
        self: Arc<Self>,
        id: TunnelId,
        spec: TunnelSpec,
        report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>>;

    /// Stops the tunnel: the listener closes and the channels end.
    ///
    /// Stopping is **not** a failure: a tunnel the person shut down on
    /// purpose must not close the session of a tunnel that failed.
    fn stop(self: Arc<Self>, id: TunnelId);

    /// The bytes each tunnel has moved so far, for the sparkline's sampler.
    ///
    /// A driver that counts no traffic answers nothing.
    fn traffic_totals(&self) -> Vec<(TunnelId, u64)> {
        Vec::new()
    }

    /// What was done with the passwords of the tunnels' connections —
    /// taken once, so that a sentence is not said twice.
    ///
    /// ## Why the driver answers this
    ///
    /// Because a tunnel's password is written down **on the tunnels' own
    /// worker**, where the hop connected, and a store that refused the write
    /// has to reach the person who ticked *Remember the password*. The
    /// window's *Tools* tab and the command line's `emt tunnel start`
    /// read it here and say it the way they say the terminal's session's
    /// report — one rule for both.
    ///
    /// A driver that opens no SSH connection answers nothing.
    fn password_reports(&self) -> Vec<crate::password::PasswordSaveReport> {
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// The events
// ---------------------------------------------------------------------------

/// The reports of the tunnels that ended, **keyed by tunnel**.
///
/// A map and not a queue: there is at most one pending report per tunnel (a
/// later end of the same tunnel replaces the earlier one, which the runtime
/// had not read yet), so the memory is bounded by the number of tunnels and a
/// fast producer cannot grow it, while a report is still never dropped.
type Reports =
    Arc<std::sync::Mutex<std::collections::BTreeMap<TunnelId, Result<(), TunnelFailure>>>>;

/// What the runtime reports to its caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeEvent {
    /// A tunnel failed.
    Failed {
        /// The tunnel that failed.
        id: TunnelId,
        /// How the failure was classified.
        kind: FailureKind,
        /// Why it failed.
        reason: String,
    },
    /// The **session** is to be closed.
    ///
    /// The runtime does not know what a session is — it names it and stops
    /// there. The caller (the window) closes it, and the event is reported
    /// **once**: a second poll does not close the session again.
    CloseSession {
        /// The session that is to be closed.
        session: String,
    },
}

/// Why a tunnel could not be opened or could not keep running.
#[derive(Debug)]
pub enum RuntimeError {
    /// The **manager** refused: the bind is outside the loopback and the
    /// person did not confirm it, the parallel limit is full, or there is no
    /// tunnel with that id.
    Refused(TunnelError),
    /// The tunnel failed to open.
    Failed(TunnelFailure),
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeError::Refused(error) => write!(f, "{error}"),
            RuntimeError::Failed(failure) => write!(f, "{failure}"),
        }
    }
}

impl std::error::Error for RuntimeError {}

// ---------------------------------------------------------------------------
// The autostart report
// ---------------------------------------------------------------------------

/// A tunnel that could not be raised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartRefusal {
    /// The tunnel's name.
    pub name: String,
    /// Why it was not raised.
    pub reason: String,
}

/// What the autostart did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutostartReport {
    /// The tunnels that were raised.
    pub started: Vec<TunnelId>,
    /// The tunnels that were not, and why.
    pub refused: Vec<AutostartRefusal>,
}

// ---------------------------------------------------------------------------
// The runtime
// ---------------------------------------------------------------------------

/// The **runtime of the tunnels**.
///
/// ## What it owns
///
/// * the pure [`TunnelManager`] — every state change goes through it;
/// * the running forwards, through the [`TunnelDriver`];
/// * the **specs** it was given, so that a tunnel is run with the bind the
///   person wrote and not with the default the view resolved;
/// * the **clock** it asks for the time and for the jitter's draw.
///
/// ## What it does not own
///
/// The panel (the UI crate's), the store (`emuterra-session`'s) and the
/// session: the `exit_on_failure` event **names** a session and stops there.
pub struct TunnelRuntime {
    manager: TunnelManager,
    driver: Arc<dyn TunnelDriver>,
    clock: Arc<dyn Clock>,
    /// `tunnels.auto_start_on_session` — the **first reader** of the key.
    auto_start_on_session: bool,
    /// The specs, as they were given.
    specs: HashMap<TunnelId, TunnelSpec>,
    /// The tunnels that are waiting for their next attempt, and when.
    waiting: HashMap<TunnelId, Instant>,
    /// The events the caller has not taken yet.
    events: Vec<RuntimeEvent>,
    /// Where the running forwards report their end.
    inbox: Reports,
}

impl TunnelRuntime {
    /// A runtime with the settings, the driver and the clock.
    ///
    /// The settings are read **once**, here: the manager's own settings
    /// (`tunnels.default_bind`, `tunnels.max_parallel`, the reconnect rule)
    /// and `tunnels.auto_start_on_session`, which this module is the **first
    /// reader** of.
    pub fn new(settings: &Settings, driver: Arc<dyn TunnelDriver>, clock: Arc<dyn Clock>) -> Self {
        let inbox = Reports::default();
        Self {
            manager: TunnelManager::new(TunnelSettings::from_settings(settings)),
            driver,
            clock,
            auto_start_on_session: settings.bool_or_default("tunnels.auto_start_on_session"),
            specs: HashMap::new(),
            waiting: HashMap::new(),
            events: Vec::new(),
            inbox,
        }
    }

    /// Adds a tunnel and gives it its id.
    ///
    /// The tunnel is added **pending**: nothing is opened here, because
    /// opening is the driver's job and the manager opens no socket.
    pub fn add(&mut self, mut spec: TunnelSpec) -> Result<TunnelId, TunnelError> {
        let id = self.manager.add(spec.clone())?;
        spec.id = id;
        self.specs.insert(id, spec);
        Ok(id)
    }

    /// The manager the runtime drives.
    pub fn manager(&self) -> &TunnelManager {
        &self.manager
    }

    /// Every tunnel, as the panel reads it.
    pub fn snapshot(&self) -> Vec<TunnelView> {
        self.manager.snapshot()
    }

    /// Where one tunnel has got to.
    pub fn state_of(&self, id: TunnelId) -> Option<TunnelState> {
        self.manager.state_of(id)
    }

    /// The spec of one tunnel, as it was given.
    pub fn spec_of(&self, id: TunnelId) -> Option<&TunnelSpec> {
        self.specs.get(&id)
    }

    /// Starts a tunnel.
    ///
    /// `confirmed` is the person's answer to "this bind is outside the
    /// loopback". The **manager** checks it first, and a refusal changes
    /// nothing: the tunnel stays pending, because a person who declined to
    /// expose a tunnel did not watch a tunnel fail.
    ///
    /// A tunnel that could not be opened is **failed**, not refused: the
    /// reason is kept, the failure is classified, and a permanent one is not
    /// retried.
    pub async fn start(&mut self, id: TunnelId, confirmed: bool) -> Result<(), RuntimeError> {
        self.manager
            .start(id, confirmed)
            .map_err(RuntimeError::Refused)?;
        let Some(spec) = self.specs.get(&id).cloned() else {
            return Err(RuntimeError::Refused(TunnelError::Unknown(id)));
        };
        match Arc::clone(&self.driver)
            .start(id, spec, self.reporter())
            .await
        {
            Ok(()) => {
                let now = self.clock.now();
                self.manager
                    .on_connected(id, now)
                    .map_err(RuntimeError::Refused)?;
                Ok(())
            }
            Err(failure) => {
                self.record_failure(id, &failure);
                self.collect_sessions_to_close();
                Err(RuntimeError::Failed(failure))
            }
        }
    }

    /// Stops a tunnel on purpose.
    ///
    /// Stopping closes the listener and ends the channels (the driver's own
    /// door), and it is **not** a failure: a tunnel the person shut down
    /// must not close a session.
    pub fn stop(&mut self, id: TunnelId) -> Result<(), TunnelError> {
        self.manager.stop(id)?;
        self.waiting.remove(&id);
        Arc::clone(&self.driver).stop(id);
        Ok(())
    }

    /// Removes a tunnel: it is **stopped first** (the listener closes), then
    /// forgotten by the runtime and the manager.
    ///
    /// The file is the caller's business (`emt tunnel rm` removes the entry
    /// and the window's *Delete* does the same); this is the running half.
    pub fn remove(&mut self, id: TunnelId) -> Result<(), TunnelError> {
        if self.manager.state_of(id).is_none() {
            return Err(TunnelError::Unknown(id));
        }
        Arc::clone(&self.driver).stop(id);
        self.waiting.remove(&id);
        self.specs.remove(&id);
        self.manager.remove(id)
    }

    /// The step: what the running forwards reported, the retries and the
    /// sessions that are to be closed.
    ///
    /// The runtime reads **no clock of its own** and sleeps **nowhere**: the
    /// caller asks for the step, and the step is the same answer every time
    /// for the same inputs.
    pub async fn tick(&mut self) {
        self.take_reports().await;
        self.start_the_retries().await;
        self.collect_sessions_to_close();
    }

    /// The events the caller has not taken yet.
    pub fn events(&self) -> &[RuntimeEvent] {
        &self.events
    }

    /// The events, and the list is **taken**.
    ///
    /// The list is emptied, so that a session is closed **once** and not
    /// again by the next poll — and not again by the new session the person
    /// opened after the failure.
    pub fn take_events(&mut self) -> Vec<RuntimeEvent> {
        std::mem::take(&mut self.events)
    }

    /// Raises the bookmark's tunnels.
    ///
    /// ## The two rules
    ///
    /// 1. **Without interaction.** The autostart asks the person **nothing**:
    ///    a tunnel whose bind is outside the loopback is **refused** (the
    ///    confirmation is the person's answer to a question, and there is
    ///    nobody to answer it here) and the refusal is reported.
    /// 2. **`tunnels.auto_start_on_session` decides.** With the key off
    ///    nothing is raised at all — not even the tunnels that carry
    ///    `autostart = true`, because the key is the program's answer to
    ///    *whether the tunnels start with the session*.
    ///
    /// Every tunnel of the bookmark is **added** (the panel lists them all),
    /// and only the ones that carry `autostart` are **raised**.
    pub async fn autostart_for(&mut self, bookmark: &Bookmark) -> AutostartReport {
        let mut report = AutostartReport::default();
        let host = bookmark
            .alias
            .clone()
            .unwrap_or_else(|| bookmark.name.clone());
        for stored in &bookmark.tunnels {
            let spec = match from_stored(stored, &host) {
                Ok(spec) => spec,
                Err(error) => {
                    report.refused.push(AutostartRefusal {
                        name: stored.name.clone(),
                        reason: error.to_string(),
                    });
                    continue;
                }
            };
            let id = match self.add(spec.clone()) {
                Ok(id) => id,
                Err(error) => {
                    report.refused.push(AutostartRefusal {
                        name: spec.name.clone(),
                        reason: error.to_string(),
                    });
                    continue;
                }
            };
            // The key is the program's answer to *whether the tunnels start
            // with the session*: with it off, the tunnel is **known** — the
            // panel lists it — and it is **not** raised.
            if !spec.autostart || !self.auto_start_on_session {
                continue;
            }
            match self.start(id, false).await {
                Ok(()) => report.started.push(id),
                Err(RuntimeError::Refused(error)) => report.refused.push(AutostartRefusal {
                    name: spec.name.clone(),
                    reason: error.to_string(),
                }),
                Err(RuntimeError::Failed(failure)) => report.refused.push(AutostartRefusal {
                    name: spec.name.clone(),
                    reason: failure.reason().to_string(),
                }),
            }
        }
        report
    }

    /// Records a failure: the manager's state, the event and — when the
    /// tunnel is **waiting** — the moment of the next attempt.
    ///
    /// The three are **one** function, because they are one fact: a tunnel
    /// that failed is reported, and a tunnel that is waiting to be tried
    /// again has not failed for good — the retry rule owns the delay.
    fn record_failure(&mut self, id: TunnelId, failure: &TunnelFailure) {
        let now = self.clock.now();
        let kind = failure.kind();
        let reason = failure.reason().to_string();
        if self
            .manager
            .on_failure(id, now, kind, reason.clone())
            .is_err()
        {
            // The tunnel was **stopped** in the meantime: a failure that
            // arrives after a stop is the old listener dying, and it changes
            // nothing.
            return;
        }
        self.events.push(RuntimeEvent::Failed {
            id,
            kind,
            reason: reason.clone(),
        });
        if self.manager.state_of(id) == Some(TunnelState::Backoff) {
            if let Some(delay) = self.manager.backoff_delay(id, self.clock.random_unit()) {
                self.waiting.insert(id, now + delay);
            }
        }
    }

    /// The reporter the driver is given.
    fn reporter(&self) -> Reporter {
        let inbox = Arc::clone(&self.inbox);
        Arc::new(move |id, outcome| {
            // Bounded by the number of tunnels (see [`Reports`]): a report is
            // never dropped, so a tunnel that ended is never a tunnel whose
            // state still says *running*.
            if let Ok(mut map) = inbox.lock() {
                map.insert(id, outcome);
            }
        })
    }

    /// Takes in what the running forwards reported.
    async fn take_reports(&mut self) {
        let taken = match self.inbox.lock() {
            Ok(mut map) => std::mem::take(&mut *map),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        for (id, outcome) in taken {
            let failure = match outcome {
                Ok(()) => TunnelFailure::transient("the tunnel ended without saying why"),
                Err(failure) => failure,
            };
            self.record_failure(id, &failure);
        }
    }

    /// Starts the tunnels whose backoff has run out.
    async fn start_the_retries(&mut self) {
        let now = self.clock.now();
        let due: Vec<TunnelId> = self
            .waiting
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            self.waiting.remove(&id);
            if self.manager.retry(id).is_err() {
                continue;
            }
            let Some(spec) = self.specs.get(&id).cloned() else {
                continue;
            };
            match Arc::clone(&self.driver)
                .start(id, spec, self.reporter())
                .await
            {
                Ok(()) => {
                    let _ = self.manager.on_connected(id, self.clock.now());
                }
                Err(failure) => {
                    self.record_failure(id, &failure);
                }
            }
        }
    }

    /// Takes the sessions that are to be closed and reports them.
    fn collect_sessions_to_close(&mut self) {
        for session in self.manager.take_sessions_to_close() {
            self.events.push(RuntimeEvent::CloseSession { session });
        }
    }
}

// ---------------------------------------------------------------------------
// The listener a local forward and a SOCKS5 proxy bind
// ---------------------------------------------------------------------------

/// The listener a `-L` or a `-D` tunnel binds on this machine.
///
/// ## Why it is here and not in the tunnels crate
///
/// The crate is **sans-IO** and binds nothing: the listener is the
/// **runtime's** — it is a socket, and a socket belongs to the layer that
/// owns the runtime.
///
/// The listener is **shared** between the two doors — the local forward's
/// [`Listener`] and the proxy's [`SocksListener`] — because they accept the
/// same thing: a connection on this machine.
#[derive(Clone)]
pub struct LocalListener {
    listener: Arc<tokio::net::TcpListener>,
}

impl LocalListener {
    /// Binds the listener on `bind` and `port`.
    ///
    /// The bind is the tunnel's own address and the port is the tunnel's own
    /// port; a port of zero is the operating system's choice and is refused
    /// by the **model** before it reaches here.
    pub async fn bind(bind: &str, port: u16) -> io::Result<Self> {
        let listener = tokio::net::TcpListener::bind((bind, port)).await?;
        Ok(Self {
            listener: Arc::new(listener),
        })
    }

    /// The address the listener is bound to.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// The port the listener is bound to.
    pub fn port(&self) -> io::Result<u16> {
        Ok(self.local_addr()?.port())
    }
}

impl fmt::Debug for LocalListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalListener")
            .field("addr", &self.listener.local_addr().ok())
            .finish()
    }
}

impl Listener for LocalListener {
    type Accepted = TokioStream<tokio::net::TcpStream>;

    fn accept(&self) -> BoxFuture<'_, io::Result<(Self::Accepted, SocketAddr)>> {
        let listener = Arc::clone(&self.listener);
        Box::pin(async move {
            let (stream, peer) = listener.accept().await?;
            Ok((TokioStream::new(stream), peer))
        })
    }
}

impl SocksListener for LocalListener {
    type Conn = TokioStream<tokio::net::TcpStream>;

    fn accept(&self) -> impl Future<Output = io::Result<(Self::Conn, SocketAddr)>> + Send {
        let listener = Arc::clone(&self.listener);
        async move {
            let (stream, peer) = listener.accept().await?;
            Ok((TokioStream::new(stream), peer))
        }
    }
}

// ---------------------------------------------------------------------------
// The timer and the metrics
// ---------------------------------------------------------------------------

/// How long a SOCKS client may take from its greeting to its request.
const SOCKS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// The base pause before a failed SOCKS login is answered.
const SOCKS_AUTH_FAILURE_DELAY: Duration = Duration::from_millis(500);

/// The io kind a channel-open failure's text names, so the SOCKS reply can be
/// the right RFC 1928 code and not `0x01` for everything.
fn open_error_kind(reason: &str) -> io::ErrorKind {
    let reason = reason.to_ascii_lowercase();
    if reason.contains("administratively prohibited") {
        io::ErrorKind::PermissionDenied
    } else if reason.contains("timed out") || reason.contains("timeout") {
        io::ErrorKind::TimedOut
    } else if reason.contains("network is unreachable") || reason.contains("network unreachable") {
        io::ErrorKind::NetworkUnreachable
    } else if reason.contains("host is unreachable") || reason.contains("no route") {
        io::ErrorKind::HostUnreachable
    } else if reason.contains("refused") || reason.contains("connect failed") {
        io::ErrorKind::ConnectionRefused
    } else {
        io::ErrorKind::Other
    }
}

/// The timer the forwards ask "later" through.
pub struct TokioTimer;

impl Timer for TokioTimer {
    fn sleep(&self, delay: Duration) -> impl Future<Output = ()> + Send + '_ {
        tokio::time::sleep(delay)
    }
}

/// The metrics a forward reports its traffic to.
///
/// The numbers are the tunnels crate's own [`TunnelMetrics`] — the panel's
/// sparkline reads them — and this type is only the **door**: the forward
/// reports facts and the ring counts them.
pub struct MetricsSink {
    metrics: Arc<Mutex<TunnelMetrics>>,
}

impl ForwardMetrics for MetricsSink {
    fn on_open(&self) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        metrics.record_open(Instant::now());
    }

    fn on_closed(&self, _closed_by: &ClosedBy) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        metrics.record_close();
    }

    fn on_traffic(&self, direction: Direction, bytes: u64) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        match direction {
            Direction::AToB => metrics.record_out(bytes),
            Direction::BToA => metrics.record_in(bytes),
        }
    }

    fn on_failure(&self, reason: &str) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        metrics.record_error(reason);
    }
}

/// The **counters of every tunnel**, one [`TunnelMetrics`] each.
///
/// The pump already counts the bytes (`record_in` / `record_out`); this is
/// only the map that keeps one counter per tunnel, so that the sampler can
/// read each tunnel's own total. No second counter is kept.
#[derive(Default)]
pub struct TunnelMeters {
    meters: Mutex<HashMap<TunnelId, Arc<Mutex<TunnelMetrics>>>>,
}

impl TunnelMeters {
    /// The counter of a tunnel, made on first use.
    pub fn of(&self, id: TunnelId) -> Arc<Mutex<TunnelMetrics>> {
        let mut meters = self.meters.lock().unwrap_or_else(|e| e.into_inner());
        Arc::clone(meters.entry(id).or_default())
    }

    /// The door a forward of this tunnel reports its traffic through.
    pub fn sink(&self, id: TunnelId) -> MetricsSink {
        MetricsSink {
            metrics: self.of(id),
        }
    }

    /// The bytes each tunnel has moved so far (in plus out).
    pub fn totals(&self) -> Vec<(TunnelId, u64)> {
        let meters = self.meters.lock().unwrap_or_else(|e| e.into_inner());
        meters
            .iter()
            .map(|(id, m)| {
                (
                    *id,
                    m.lock().unwrap_or_else(|e| e.into_inner()).total_bytes(),
                )
            })
            .collect()
    }
}

/// Turns the running totals into the per-second buckets the sparkline draws.
///
/// Called once a second with [`TunnelDriver::traffic_totals`]: the **delta**
/// since the last call is pushed into the tunnel's [`TrafficRing`].
pub struct TrafficSampler {
    window: usize,
    rings: HashMap<TunnelId, (TrafficRing, u64)>,
}

impl TrafficSampler {
    /// A sampler whose rings hold `window` seconds (`tunnels.metrics_window_s`).
    pub fn new(window: usize) -> Self {
        Self {
            window,
            rings: HashMap::new(),
        }
    }

    /// Samples the totals at `now`; answers every tunnel's buckets, oldest first.
    pub fn sample(
        &mut self,
        now: Instant,
        totals: &[(TunnelId, u64)],
    ) -> Vec<(TunnelId, Vec<u64>)> {
        let window = self.window;
        for (id, total) in totals {
            let (ring, last) = self
                .rings
                .entry(*id)
                .or_insert_with(|| (TrafficRing::new(window), 0));
            ring.push(now, total.saturating_sub(*last));
            *last = *total;
        }
        self.rings
            .iter()
            .map(|(id, (ring, _))| (*id, ring.buckets(now)))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// The SSH-backed driver
// ---------------------------------------------------------------------------

/// The driver that runs a tunnel over **SSH**.
///
/// ## What it owns
///
/// The **connections**, the **listeners** it binds and the **tasks** that
/// serve the forwards.
///
/// ## Why the tasks live on the **connections'** runtime
///
/// A `russh` connection is serviced by the tasks of the runtime that opened
/// it, and a `tokio` socket belongs to the reactor of the runtime that bound
/// it: a listener bound on one runtime and accepted on another is a
/// listener that panics on the first accept. So the listener is bound, the
/// forward is served and the channels are opened **on the one runtime the
/// connections live on**.
pub struct SshTunnelDriver {
    connections: Arc<HostConnections>,
    limits: LocalLimits,
    socks_auth: SocksAuth,
    socks_limits: SocksLimits,
    remote_options: RemoteOptions,
    verifier: Arc<dyn SocksVerifier>,
    meters: TunnelMeters,
    /// The tasks that serve the running forwards, so that a tunnel can be
    /// **stopped**.
    tasks: Mutex<HashMap<TunnelId, tokio::task::JoinHandle<()>>>,
    /// The listeners that were bound, so that a tunnel's port is known and
    /// the listener can be closed.
    listeners: Mutex<HashMap<TunnelId, LocalListener>>,
    /// `tunnels.default_bind` — the address a local listener binds when the
    /// tunnel names none. It is read from the **schema** and not copied
    /// here.
    default_bind: String,
}

impl SshTunnelDriver {
    /// The driver over the connections and the settings.
    ///
    /// The **verifier** is the SOCKS5 proxy's door to the credential store
    /// ([`CoreSocksVerifier`]): the proxy asks it whether the credentials are
    /// the ones this program accepts.
    pub fn new(
        connections: Arc<HostConnections>,
        settings: &Settings,
        verifier: Arc<dyn SocksVerifier>,
    ) -> Arc<Self> {
        let limits = LocalLimits::from_settings(settings);
        let socks_limits = SocksLimits::new(limits.max_connections(), limits.pump_buffer());
        Arc::new(Self {
            connections,
            limits,
            socks_auth: SocksAuth::from_settings(settings),
            socks_limits,
            remote_options: RemoteOptions::from_settings(settings),
            verifier,
            meters: TunnelMeters::default(),
            tasks: Mutex::new(HashMap::new()),
            listeners: Mutex::new(HashMap::new()),
            default_bind: settings.str_or_default("tunnels.default_bind").to_string(),
        })
    }

    /// The metrics of one tunnel's forwards.
    pub fn metrics_of(&self, id: TunnelId) -> Arc<Mutex<TunnelMetrics>> {
        self.meters.of(id)
    }

    /// The port a tunnel's listener is bound to.
    pub fn bound_port(&self, id: TunnelId) -> Option<u16> {
        self.listeners
            .lock()
            .ok()
            .and_then(|listeners| listeners.get(&id).and_then(|l| l.port().ok()))
    }

    /// The task of a running tunnel, for a caller that wants to await it.
    async fn serve_local(
        &self,
        id: TunnelId,
        listener: LocalListener,
        target: ForwardTarget,
        opener: SshOpener,
    ) -> Result<(), TunnelFailure> {
        let metrics = self.meters.sink(id);
        let timer = TokioTimer;
        LocalForward::run(&listener, &target, &opener, &self.limits, &metrics, &timer)
            .await
            .map_err(|error| TunnelFailure::transient(error.to_string()))
    }

    async fn serve_dynamic(
        &self,
        id: TunnelId,
        listener: LocalListener,
        opener: SshSocksOpener,
    ) -> Result<(), TunnelFailure> {
        let metrics = self.meters.of(id);
        let proxy = SocksProxy::new(self.socks_auth, opener, self.socks_limits, metrics)
            .with_verifier(Arc::clone(&self.verifier))
            .with_timeouts(
                SocksTimeouts::new(
                    SOCKS_HANDSHAKE_TIMEOUT,
                    self.limits.connect_timeout(),
                    SOCKS_AUTH_FAILURE_DELAY,
                ),
                Arc::new(|delay| Box::pin(tokio::time::sleep(delay))),
            );
        proxy
            .run(listener)
            .await
            .map_err(|error| TunnelFailure::transient(error.to_string()))
    }

    async fn serve_remote(
        &self,
        id: TunnelId,
        spec: TunnelSpec,
        forwarder: PreparedForwarder,
    ) -> Result<(), TunnelFailure> {
        let metrics = self.meters.sink(id);
        let timer = TokioTimer;
        let connector = LocalTargetConnector;
        RemoteForward::run(
            &spec,
            &self.remote_options,
            &forwarder,
            &connector,
            &metrics,
            &timer,
        )
        .await
        .map_err(|error| TunnelFailure::transient(error.to_string()))
    }
}

impl TunnelDriver for SshTunnelDriver {
    fn traffic_totals(&self) -> Vec<(TunnelId, u64)> {
        self.meters.totals()
    }

    fn password_reports(&self) -> Vec<crate::password::PasswordSaveReport> {
        self.connections.password_reports()
    }

    fn start(
        self: Arc<Self>,
        id: TunnelId,
        spec: TunnelSpec,
        report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        let this = Arc::clone(&self);
        let connections = Arc::clone(&this.connections);
        let (opened, answer) = tokio::sync::oneshot::channel();
        let task = connections.spawn(async move {
            let outcome = this.open_and_serve(id, spec, report, opened).await;
            if let Err(failure) = outcome {
                tracing::warn!(tunnel = id.0, reason = %failure, "the tunnel failed");
            }
        });
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(id, task);
        }
        Box::pin(async move {
            match answer.await {
                Ok(result) => result,
                Err(_) => Err(TunnelFailure::transient(
                    "the tunnel's runtime is gone: the tunnel cannot be opened",
                )),
            }
        })
    }

    fn stop(self: Arc<Self>, id: TunnelId) {
        let task = self
            .tasks
            .lock()
            .ok()
            .and_then(|mut tasks| tasks.remove(&id));
        if let Some(task) = task {
            task.abort();
        }
        // The listener is dropped with the task that owns it; the entry is
        // dropped here so that the port is not reported as bound any more.
        if let Ok(mut listeners) = self.listeners.lock() {
            listeners.remove(&id);
        }
    }
}

impl SshTunnelDriver {
    /// Opens the tunnel and serves it until it ends.
    async fn open_and_serve(
        &self,
        id: TunnelId,
        spec: TunnelSpec,
        report: Reporter,
        opened: tokio::sync::oneshot::Sender<Result<(), TunnelFailure>>,
    ) -> Result<(), TunnelFailure> {
        let target = crate::target::ConnectTarget::named(spec.session.clone());
        let outcome: Result<(), TunnelFailure> = match spec.kind {
            TunnelKind::Local => {
                let (Some(host), Some(port)) = (spec.target_host.clone(), spec.target_port) else {
                    let failure = TunnelFailure::permanent(
                        "the local forward has no target: a -L tunnel names the address and the \
                         port the server connects to",
                    );
                    let _ = opened.send(Err(TunnelFailure::permanent(failure.reason())));
                    return Err(failure);
                };
                let bind = spec.effective_bind(self.limits_bind()).to_string();
                let listener = match LocalListener::bind(&bind, spec.port).await {
                    Ok(listener) => listener,
                    Err(error) => {
                        // A port that is taken and an address that cannot be
                        // bound are **permanent**: the same attempt will fail
                        // the same way.
                        let failure = TunnelFailure::permanent(format!(
                            "the listener on {bind}:{} could not be bound: {error}",
                            spec.port
                        ));
                        let _ = opened.send(Err(TunnelFailure::permanent(failure.reason())));
                        return Err(failure);
                    }
                };
                if let Ok(mut listeners) = self.listeners.lock() {
                    listeners.insert(id, listener.clone());
                }
                let opener = self.connections.opener(target);
                let _ = opened.send(Ok(()));
                self.serve_local(id, listener, ForwardTarget::new(host, port), opener)
                    .await
            }
            TunnelKind::Dynamic => {
                let bind = spec.effective_bind(self.limits_bind()).to_string();
                let listener = match LocalListener::bind(&bind, spec.port).await {
                    Ok(listener) => listener,
                    Err(error) => {
                        let failure = TunnelFailure::permanent(format!(
                            "the proxy on {bind}:{} could not be bound: {error}",
                            spec.port
                        ));
                        let _ = opened.send(Err(TunnelFailure::permanent(failure.reason())));
                        return Err(failure);
                    }
                };
                if let Ok(mut listeners) = self.listeners.lock() {
                    listeners.insert(id, listener.clone());
                }
                let opener = SshSocksOpener {
                    opener: self.connections.opener(target),
                };
                let _ = opened.send(Ok(()));
                self.serve_dynamic(id, listener, opener).await
            }
            TunnelKind::Remote => {
                let forwarder = self.connections.forwarder(target);
                let bind = spec
                    .effective_bind(self.remote_options.default_bind())
                    .to_string();
                let (port, inbox) = match forwarder.listen(&bind, spec.port).await {
                    Ok(answer) => answer,
                    Err(error) => {
                        let failure = TunnelFailure::transient(error.to_string());
                        let _ = opened.send(Err(TunnelFailure::transient(failure.reason())));
                        return Err(failure);
                    }
                };
                let prepared = PreparedForwarder {
                    port,
                    inbox: Mutex::new(Some(inbox)),
                    forwarder,
                };
                let _ = opened.send(Ok(()));
                self.serve_remote(id, spec, prepared).await
            }
        };
        report(id, outcome.clone());
        outcome
    }

    /// The bind a local listener uses when the tunnel names none.
    fn limits_bind(&self) -> &str {
        &self.default_bind
    }
}

// ---------------------------------------------------------------------------
// The SOCKS5 doors over SSH
// ---------------------------------------------------------------------------

/// The SOCKS5 proxy's door to the channels — over SSH.
pub struct SshSocksOpener {
    opener: SshOpener,
}

impl SocksOpener for SshSocksOpener {
    type Channel = SshChannel;

    fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> impl Future<Output = io::Result<Self::Channel>> + Send + 'a {
        let opener = self.opener.clone();
        let host = host.to_string();
        async move {
            opener
                .open_channel(&host, port, originator)
                .await
                .map_err(|failure| {
                    io::Error::new(
                        open_error_kind(failure.reason()),
                        failure.reason().to_string(),
                    )
                })
        }
    }
}

/// The `-R` tunnel's door to its **local** target.
///
/// The target is a plain TCP address on this machine: the server's channel
/// is carried to it and to nothing else.
pub struct LocalTargetConnector;

impl TargetConnector for LocalTargetConnector {
    type Stream = TokioStream<tokio::net::TcpStream>;

    fn connect(&self, host: &str, port: u16) -> BoxFuture<'_, io::Result<Self::Stream>> {
        let host = host.to_string();
        Box::pin(async move {
            let stream = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
            Ok(TokioStream::new(stream))
        })
    }
}

/// The remote forwarder **after** the server has been asked to listen.
///
/// The forward asks the server to listen itself, and the **port the server
/// chose** is the answer the forward needs — so the driver asks first, keeps
/// the port, and hands the forward a door that answers with it. The port is
/// what the **cancel** needs, and a cancel with the wrong port would leave a
/// listener open on the server.
pub struct PreparedForwarder {
    port: u16,
    inbox: Mutex<Option<SshInbox>>,
    forwarder: SshForwarder,
}

impl RemoteForwarder for PreparedForwarder {
    type Inbox = SshInbox;

    fn listen(&self, _bind: &str, _port: u16) -> BoxFuture<'_, io::Result<(u16, Self::Inbox)>> {
        let inbox = self.inbox.lock().ok().and_then(|mut inbox| inbox.take());
        let port = self.port;
        Box::pin(async move {
            match inbox {
                Some(inbox) => Ok((port, inbox)),
                None => Err(io::Error::other("the forward's queue was taken already")),
            }
        })
    }

    fn cancel(&self, bind: &str, port: u16) -> BoxFuture<'_, io::Result<()>> {
        self.forwarder.cancel(bind, port)
    }
}

// ---------------------------------------------------------------------------
// The SOCKS5 verifier over the credential store
// ---------------------------------------------------------------------------

/// The SOCKS5 proxy's verifier — over the **credential store**.
///
/// ## Why the store and not a setting
///
/// A proxy's password is a **secret**, and a secret in a settings file is a
/// secret in plain text. The proxy therefore asks the store, and the store's
/// key is built by `emuterra-secrets` — one format for every store key.
///
/// ## Why it is **fail-closed**
///
/// A store that cannot be read, a key that is not there and a password that
/// is not the one are **all** the same answer: *no*. A proxy that served
/// everybody when the store was unreachable would be an open proxy, and the
/// rule that refuses an open proxy outright is a rule this verifier must not
/// undo from the other side.
pub struct CoreSocksVerifier {
    store: Arc<dyn emuterra_secrets::SecretStore>,
    key: emuterra_secrets::SecretKey,
    user: Vec<u8>,
}

impl CoreSocksVerifier {
    /// The verifier for the proxy of the tunnel `name`, with the user name
    /// the proxy asks for.
    pub fn new(store: Arc<dyn emuterra_secrets::SecretStore>, name: &str, user: &str) -> Self {
        Self {
            store,
            key: emuterra_secrets::SecretKey::socks(name),
            user: user.as_bytes().to_vec(),
        }
    }

    /// The key the password is stored under.
    pub fn key(&self) -> &emuterra_secrets::SecretKey {
        &self.key
    }
}

impl fmt::Debug for CoreSocksVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CoreSocksVerifier")
            .field("key", &self.key.user)
            .field("user", &String::from_utf8_lossy(&self.user))
            .field("password", &"«redacted»")
            .finish()
    }
}

impl SocksVerifier for CoreSocksVerifier {
    fn verify(&self, user: &[u8], password: &[u8]) -> bool {
        let Ok(Some(secret)) = self.store.get(&self.key) else {
            return false;
        };
        let stored = secret.expose().as_bytes();
        // Both comparisons run and their results are combined: a verifier
        // that returned early on the user name would answer differently for
        // a wrong user and for a wrong password.
        let user_ok = emuterra_tunnels::constant_time_eq(user, &self.user);
        let password_ok = emuterra_tunnels::constant_time_eq(password, stored);
        user_ok & password_ok
    }
}

#[cfg(test)]
mod poison_tests {
    use super::*;

    /// A panic while the metrics lock is held must not panic the sink.
    #[test]
    fn the_metrics_sink_survives_a_poisoned_lock() {
        let meters = TunnelMeters::default();
        let id = TunnelId::UNASSIGNED;
        let metrics = meters.of(id);
        let held = Arc::clone(&metrics);
        let _ = std::thread::spawn(move || {
            let _guard = held.lock().expect("fresh lock");
            panic!("poison the lock");
        })
        .join();
        assert!(metrics.is_poisoned());
        let sink = meters.sink(id);
        sink.on_open();
        sink.on_traffic(Direction::AToB, 5);
        sink.on_failure("x");
        sink.on_closed(&ClosedBy::A);
        assert_eq!(meters.totals().len(), 1);
    }

    #[test]
    fn open_failures_name_their_io_kind() {
        assert_eq!(
            open_error_kind("open failed: Connection refused"),
            io::ErrorKind::ConnectionRefused
        );
        assert_eq!(
            open_error_kind("administratively prohibited"),
            io::ErrorKind::PermissionDenied
        );
        assert_eq!(open_error_kind("boom"), io::ErrorKind::Other);
    }
}
