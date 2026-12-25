//! The **tunnel runtime** — the reconnect, the autostart and the
//! `exit_on_failure` event.
//!
//! ## What these tests are about
//!
//! The runtime's rules are **decisions** — *when is a tunnel tried again*,
//! *what does the autostart raise*, *what closes a session* — and a decision
//! that lives inside a `tokio` task could only be tested with real timing.
//! So the runtime is asked to **tick**: it takes in what the running forwards
//! reported, starts the tunnels whose backoff has run out, and reports the
//! sessions that are to be closed.
//!
//! The **clock is a fake** and the **driver is a fake**, so every answer is
//! the same on every run: the backoff is measured against a clock the test
//! moves, and no tunnel is opened over a network.
//!
//! The **last** test is the exception and it is deliberate: it uses the
//! **real** listener and the **real** local forward over a loopback socket,
//! because "stopping a tunnel closes its listener and its channels" is a
//! claim about a socket and only a socket can answer it.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_core::tunnel_runtime::{
    Clock, LocalListener, Reporter, RuntimeError, RuntimeEvent, TokioTimer, TunnelDriver,
    TunnelRuntime,
};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::bookmarks::{Bookmark, TunnelSpec as StoredTunnel};
use emuterra_session::Settings;
use emuterra_tunnels::{
    BoxFuture, ChannelOpener, ClosedBy, Direction, ForwardMetrics, ForwardTarget, LocalForward,
    LocalLimits, TunnelId, TunnelKind, TunnelSpec, TunnelState,
};

// ---------------------------------------------------------------------------
// The fake clock
// ---------------------------------------------------------------------------

/// A clock the test moves.
struct FakeClock {
    base: Instant,
    now: Mutex<Duration>,
    random: f64,
}

impl FakeClock {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            base: Instant::now(),
            now: Mutex::new(Duration::ZERO),
            random: 0.5,
        })
    }

    /// Moves the clock forward.
    fn advance(&self, by: Duration) {
        let mut now = self.now.lock().expect("the clock's lock");
        *now += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.base + *self.now.lock().expect("the clock's lock")
    }

    fn random_unit(&self) -> f64 {
        self.random
    }
}

// ---------------------------------------------------------------------------
// The fake driver
// ---------------------------------------------------------------------------

/// A handle of a fake tunnel: the test says when it ends and how.
struct FakeHandle {
    id: TunnelId,
    report: Reporter,
}

impl FakeHandle {
    /// The tunnel fails.
    fn fail(&self, failure: TunnelFailure) {
        (self.report)(self.id, Err(failure));
    }
}

/// A driver that opens nothing and remembers everything.
#[derive(Default)]
struct FakeDriver {
    /// The tunnels that are running.
    handles: Mutex<HashMap<TunnelId, Arc<FakeHandle>>>,
    /// The tunnels the driver was asked to open, in order.
    starts: Mutex<Vec<TunnelId>>,
    /// What the next opens answer with — a failure means "it could not open".
    openings: Mutex<VecDeque<Result<(), TunnelFailure>>>,
}

impl FakeDriver {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// The next open answers with a failure.
    fn fail_to_open(&self, failure: TunnelFailure) {
        self.openings
            .lock()
            .expect("the driver's lock")
            .push_back(Err(failure));
    }

    /// How many times the driver was asked to open a tunnel.
    fn starts(&self) -> usize {
        self.starts.lock().expect("the driver's lock").len()
    }

    /// The handle of a running tunnel.
    fn handle(&self, id: TunnelId) -> Option<Arc<FakeHandle>> {
        self.handles
            .lock()
            .ok()
            .and_then(|handles| handles.get(&id).cloned())
    }
}

impl TunnelDriver for FakeDriver {
    fn start(
        self: Arc<Self>,
        id: TunnelId,
        _spec: TunnelSpec,
        report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        self.starts.lock().expect("the driver's lock").push(id);
        let opening = self
            .openings
            .lock()
            .expect("the driver's lock")
            .pop_front()
            .unwrap_or(Ok(()));
        let handle = Arc::new(FakeHandle { id, report });
        if let Ok(mut handles) = self.handles.lock() {
            handles.insert(id, Arc::clone(&handle));
        }
        Box::pin(async move { opening })
    }

    fn stop(self: Arc<Self>, id: TunnelId) {
        let handle = self
            .handles
            .lock()
            .ok()
            .and_then(|mut handles| handles.remove(&id));
        drop(handle);
    }
}

// ---------------------------------------------------------------------------
// The helpers
// ---------------------------------------------------------------------------

/// The settings the tests use: the reconnect is on and its first wait is
/// short enough for a test that does not sleep.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("tunnels.reconnect_backoff_ms", "100")
        .expect("the key is in the schema");
    settings
        .set("tunnels.reconnect_max_backoff_ms", "1000")
        .expect("the key is in the schema");
    settings
}

/// A local tunnel's spec.
fn local_spec(name: &str, session: &str) -> TunnelSpec {
    TunnelSpec::new(name, TunnelKind::Local, session)
        .with_bind("127.0.0.1")
        .with_port(0)
        .with_target("127.0.0.1", 5432)
}

/// A runtime over the fake driver and the fake clock.
fn runtime(driver: Arc<FakeDriver>, clock: Arc<FakeClock>, settings: &Settings) -> TunnelRuntime {
    TunnelRuntime::new(settings, driver, clock)
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// A tunnel that **drops** comes back after the backoff.
///
/// The drop is **transient**: the connection went away, and the same attempt
/// may work next time. So the tunnel goes to `Backoff` and the retry rule
/// owns the delay — and the tunnel is **running** again once that delay has
/// run out.
#[tokio::test]
async fn a_dropped_tunnel_comes_back_after_the_backoff() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    runtime.start(id, false).await.expect("the tunnel opens");
    assert_eq!(runtime.state_of(id), Some(TunnelState::Running));

    // The connection drops.
    let handle = driver.handle(id).expect("the tunnel is running");
    handle.fail(TunnelFailure::transient("the connection dropped"));
    runtime.tick().await;
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Backoff),
        "a transient failure waits for the retry rule"
    );

    // The backoff has not run out yet: the tunnel is still waiting.
    clock.advance(Duration::from_millis(50));
    runtime.tick().await;
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Backoff),
        "the tunnel must not come back before the delay"
    );

    // The delay has run out: the tunnel is tried again and it is up.
    clock.advance(Duration::from_millis(100));
    runtime.tick().await;
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Running),
        "the tunnel comes back after the backoff"
    );
    assert_eq!(
        driver.starts(),
        2,
        "the tunnel is opened once and retried once"
    );
}

/// A **permanent** failure stays failed, with its reason.
///
/// A refused password and a changed host key will be refused again: a
/// program that retries them locks accounts. So the tunnel stays `Failed`,
/// the reason is kept — a panel that says *failed* without saying why sends
/// the person to the wrong place — and the tunnel is **not** tried again.
#[tokio::test]
async fn a_permanent_failure_stays_failed_with_the_reason() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    driver.fail_to_open(TunnelFailure::permanent("the port 8080 is taken"));

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    let outcome = runtime.start(id, false).await;
    assert!(
        matches!(outcome, Err(RuntimeError::Failed(_))),
        "a tunnel that cannot open fails: {outcome:?}"
    );
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Failed),
        "a permanent failure is final"
    );
    let view = runtime
        .snapshot()
        .into_iter()
        .find(|view| view.id == id)
        .expect("the tunnel is in the snapshot");
    assert_eq!(
        view.reason.as_deref(),
        Some("the port 8080 is taken"),
        "the reason is kept"
    );

    // Time passes and the runtime is asked again: the tunnel is not retried.
    clock.advance(Duration::from_secs(600));
    runtime.tick().await;
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Failed),
        "a permanent failure does not come back"
    );
    assert_eq!(driver.starts(), 1, "a permanent failure is not tried again");
}

/// A tunnel that could not **open** transiently is tried again.
///
/// The opening is a part of the tunnel's life and not a part of its
/// punishment: a connection that was refused once may be refused once more,
/// and the retry rule owns the delay exactly as it owns the delay of a
/// tunnel that opened and then dropped.
#[tokio::test]
async fn a_tunnel_that_could_not_open_transiently_is_tried_again() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    driver.fail_to_open(TunnelFailure::transient("the connection was refused"));

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    let outcome = runtime.start(id, false).await;
    assert!(
        matches!(outcome, Err(RuntimeError::Failed(_))),
        "the tunnel could not open: {outcome:?}"
    );
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Backoff),
        "a transient failure waits for the retry rule"
    );

    clock.advance(Duration::from_millis(200));
    runtime.tick().await;
    assert_eq!(
        runtime.state_of(id),
        Some(TunnelState::Running),
        "the tunnel is opened again after the backoff"
    );
    assert_eq!(driver.starts(), 2, "the tunnel is opened twice");
}

/// The bookmark's tunnels are raised **without interaction**.
///
/// The autostart asks the person **nothing**: the tunnel that carries
/// `autostart = true` is raised, the one that does not is **not**, and every
/// tunnel of the bookmark is known to the panel.
#[tokio::test]
async fn autostart_raises_the_bookmarks_tunnels_without_interaction() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    let bookmark = Bookmark {
        name: "web-1".to_string(),
        alias: Some("web-1".to_string()),
        tunnels: vec![
            StoredTunnel {
                name: "logs".to_string(),
                kind: "local".to_string(),
                bind: "127.0.0.1".to_string(),
                local_port: 8080,
                remote_host: "127.0.0.1".to_string(),
                remote_port: 5432,
                autostart: true,
                label: String::new(),
                exit_on_failure: false,
                gateway_ports: false,
                socks_user: String::new(),
                passthrough: Default::default(),
            },
            StoredTunnel {
                name: "manual".to_string(),
                kind: "local".to_string(),
                bind: "127.0.0.1".to_string(),
                local_port: 8081,
                remote_host: "127.0.0.1".to_string(),
                remote_port: 5432,
                autostart: false,
                label: String::new(),
                exit_on_failure: false,
                gateway_ports: false,
                socks_user: String::new(),
                passthrough: Default::default(),
            },
        ],
        ..Bookmark::default()
    };

    let report = runtime.autostart_for(&bookmark).await;

    assert_eq!(report.started.len(), 1, "one tunnel carries autostart");
    assert!(
        report.refused.is_empty(),
        "nothing is refused on the loopback: {:?}",
        report.refused
    );
    assert_eq!(
        driver.starts(),
        1,
        "exactly one tunnel is opened, and nobody was asked"
    );

    let views = runtime.snapshot();
    assert_eq!(views.len(), 2, "the panel knows both tunnels");
    let raised = views
        .iter()
        .find(|view| view.name == "logs")
        .expect("the autostart tunnel is there");
    assert_eq!(raised.state, TunnelState::Running);
    let manual = views
        .iter()
        .find(|view| view.name == "manual")
        .expect("the other tunnel is there");
    assert_eq!(
        manual.state,
        TunnelState::Pending,
        "a tunnel that does not carry autostart is not raised"
    );
}

/// With `tunnels.auto_start_on_session` off, **nothing** is raised.
///
/// The key is the program's answer to *whether the tunnels start with the
/// session*, and the tunnel's own `autostart = true` does not overrule it:
/// the person who turned the key off turned it off for every tunnel.
#[tokio::test]
async fn autostart_off_raises_nothing() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let mut settings = settings();
    settings
        .set("tunnels.auto_start_on_session", "false")
        .expect("the key is in the schema");
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    let bookmark = Bookmark {
        name: "web-1".to_string(),
        alias: Some("web-1".to_string()),
        tunnels: vec![StoredTunnel {
            name: "logs".to_string(),
            kind: "local".to_string(),
            bind: "127.0.0.1".to_string(),
            local_port: 8080,
            remote_host: "127.0.0.1".to_string(),
            remote_port: 5432,
            autostart: true,
            label: String::new(),
            exit_on_failure: false,
            gateway_ports: false,
            socks_user: String::new(),
            passthrough: Default::default(),
        }],
        ..Bookmark::default()
    };

    let report = runtime.autostart_for(&bookmark).await;

    assert!(
        report.started.is_empty(),
        "nothing is raised: {:?}",
        report.started
    );
    assert_eq!(
        driver.starts(),
        0,
        "no tunnel is opened, and nobody was asked"
    );
    let views = runtime.snapshot();
    assert_eq!(views.len(), 1, "the tunnel is still known to the panel");
    assert_eq!(views[0].state, TunnelState::Pending);
}

/// A failure of a tunnel that says so is reported **once**.
///
/// The runtime does not know what a session is: it **reports** that the
/// session is to be closed, and the caller closes it. The report is taken
/// **once** — a second poll must not close the session again, and must not
/// close the new session the person opened after the failure.
#[tokio::test]
async fn exit_on_failure_is_reported_once() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    driver.fail_to_open(TunnelFailure::permanent("the host key changed"));

    let id = runtime
        .add(local_spec("logs", "web-1").with_exit_on_failure(true))
        .expect("the tunnel is added");
    let _ = runtime.start(id, false).await;

    let events = runtime.take_events();
    let closings: Vec<&RuntimeEvent> = events
        .iter()
        .filter(|event| matches!(event, RuntimeEvent::CloseSession { .. }))
        .collect();
    assert_eq!(
        closings.len(),
        1,
        "the session is reported once: {events:?}"
    );
    assert_eq!(
        closings[0],
        &RuntimeEvent::CloseSession {
            session: "web-1".to_string()
        },
        "the event names the session"
    );

    // The next poll does not report it again.
    runtime.tick().await;
    assert!(
        runtime.take_events().is_empty(),
        "the session is not reported twice"
    );
}

/// A tunnel that does **not** say so leaves the session alone.
#[tokio::test]
async fn a_failure_without_the_flag_leaves_the_session_alone() {
    let clock = FakeClock::new();
    let driver = FakeDriver::new();
    let settings = settings();
    let mut runtime = runtime(Arc::clone(&driver), Arc::clone(&clock), &settings);

    driver.fail_to_open(TunnelFailure::permanent("the host key changed"));

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    let _ = runtime.start(id, false).await;

    let events = runtime.take_events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, RuntimeEvent::CloseSession { .. })),
        "the session is not a hostage of its tunnels: {events:?}"
    );
}

/// Stopping a tunnel closes its **listener** and its **channels**.
///
/// This is the one test that uses the **real** listener and the **real**
/// local forward, because the claim is about a socket: a tunnel that was
/// stopped must not answer a connection any more, and the channel it opened
/// must be gone.
/// Removing a **running** tunnel (the window's *Delete*) stops it first — the
/// listener closes — and then the runtime and the manager forget it.
#[tokio::test]
async fn removing_a_running_tunnel_closes_its_listener_and_forgets_it() {
    let clock = FakeClock::new();
    let driver = Arc::new(ForwardDriver::default());
    let settings = settings();
    let door: Arc<dyn TunnelDriver> = driver.clone();
    let mut runtime = TunnelRuntime::new(&settings, door, clock);

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    runtime.start(id, false).await.expect("the tunnel opens");
    let port = driver.bound_port(id).expect("the listener is bound");

    runtime.remove(id).expect("the tunnel is removed");

    let refused = wait_for(|| async {
        tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
    })
    .await;
    assert!(refused, "the listener is closed and the port refuses");
    assert!(
        runtime.snapshot().is_empty(),
        "the manager no longer lists it"
    );
    assert!(runtime.spec_of(id).is_none(), "and the spec is forgotten");
    assert!(
        runtime.remove(id).is_err(),
        "a second removal says the tunnel is not there"
    );
}

#[tokio::test]
async fn stopping_a_tunnel_closes_its_listener_and_its_channels() {
    let clock = FakeClock::new();
    let driver = Arc::new(ForwardDriver::default());
    let settings = settings();
    let door: Arc<dyn TunnelDriver> = driver.clone();
    let mut runtime = TunnelRuntime::new(&settings, door, clock);

    let id = runtime
        .add(local_spec("logs", "web-1"))
        .expect("the tunnel is added");
    runtime.start(id, false).await.expect("the tunnel opens");

    // The listener is bound and the tunnel is serving.
    let port = driver.bound_port(id).expect("the listener is bound");

    // A client connects: the forward accepts it and opens a channel.
    let mut client = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the client connects");
    let opened = wait_for(|| async { driver.opened_channel() }).await;
    assert!(opened, "the forward opened a channel");

    // The tunnel is stopped.
    runtime.stop(id).expect("the tunnel is stopped");

    // The listener is closed: the port refuses the connection.
    let refused = wait_for(|| async {
        tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
    })
    .await;
    assert!(refused, "the listener is closed and the port refuses");

    // The channel is closed: the far end sees the end of the stream. The
    // wait is **bounded**: the client is read for at most two seconds.
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut ended = false;
    while Instant::now() < deadline {
        let mut bytes = [0u8; 1];
        match tokio::io::AsyncReadExt::read(&mut client, &mut bytes).await {
            Ok(0) | Err(_) => {
                ended = true;
                break;
            }
            Ok(_) => {}
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(ended, "the channel is closed and the client sees the end");

    // And the **port came back**: a refusal only says nobody listens, while the
    // person's next start needs the number itself. The same fixed address is
    // bound again with the runtime's own listener, which is what a `-L` or a
    // `-D` row does when the window is opened a second time.
    let again = LocalListener::bind("127.0.0.1", port)
        .await
        .unwrap_or_else(|error| {
            panic!("127.0.0.1:{port} was not given back by the tunnel that held it: {error}")
        });
    assert_eq!(
        again.port().expect("the rebound address"),
        port,
        "the listener came back under the number the tunnel had"
    );
    drop(again);

    // A second stop-and-start on the same number, because one clean turn of a
    // socket can be luck and the row's claim is about every restart after it.
    let second_start = LocalListener::bind("127.0.0.1", port)
        .await
        .unwrap_or_else(|error| {
            panic!("the second start could not take 127.0.0.1:{port}: {error}")
        });
    assert_eq!(second_start.port().expect("the address"), port);
}

// ---------------------------------------------------------------------------
// The driver of the last test
// ---------------------------------------------------------------------------

/// The door the forward opens its channels through — a duplex, and not a
/// network.
#[derive(Default)]
struct FakeOpener {
    /// The far end of the channel that was opened.
    far: Mutex<Option<tokio::io::DuplexStream>>,
    /// How many channels were opened.
    count: AtomicUsize,
}

impl FakeOpener {
    fn opened_channel(&self) -> bool {
        self.count.load(Ordering::Relaxed) > 0
    }
}

impl ChannelOpener for FakeOpener {
    type Channel = emuterra_core::tunnels::TokioStream<tokio::io::DuplexStream>;

    fn open<'a>(
        &'a self,
        _host: &'a str,
        _port: u16,
        _originator: SocketAddr,
    ) -> impl std::future::Future<Output = io::Result<Self::Channel>> + Send + 'a {
        let (near, far) = tokio::io::duplex(4096);
        self.count.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = self.far.lock() {
            *slot = Some(far);
        }
        async move { Ok(emuterra_core::tunnels::TokioStream::new(near)) }
    }
}

/// The metrics the forward reports to — the test does not count them.
struct NoMetrics;

impl ForwardMetrics for NoMetrics {
    fn on_open(&self) {}
    fn on_closed(&self, _closed_by: &ClosedBy) {}
    fn on_traffic(&self, _direction: Direction, _bytes: u64) {}
    fn on_failure(&self, _reason: &str) {}
}

/// A driver that runs the **real** local forward over a **real** loopback
/// listener.
#[derive(Default)]
struct ForwardDriver {
    opener: Arc<FakeOpener>,
    ports: Mutex<HashMap<TunnelId, u16>>,
    tasks: Mutex<HashMap<TunnelId, tokio::task::JoinHandle<()>>>,
}

impl ForwardDriver {
    fn bound_port(&self, id: TunnelId) -> Option<u16> {
        self.ports
            .lock()
            .ok()
            .and_then(|ports| ports.get(&id).copied())
    }

    fn opened_channel(&self) -> bool {
        self.opener.opened_channel()
    }
}

impl TunnelDriver for ForwardDriver {
    fn start(
        self: Arc<Self>,
        id: TunnelId,
        spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        let opener = Arc::clone(&self.opener);
        let limits = LocalLimits::from_settings(&Settings::default());
        let bind = spec.bind.clone();
        let port = spec.port;
        let target = ForwardTarget::new(
            spec.target_host
                .clone()
                .unwrap_or_else(|| "127.0.0.1".to_string()),
            spec.target_port.unwrap_or(5432),
        );
        let (opened, answer) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            let listener = match LocalListener::bind(&bind, port).await {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = opened.send(Err(TunnelFailure::permanent(error.to_string())));
                    return;
                }
            };
            let bound = listener.port().unwrap_or(0);
            let _ = opened.send(Ok(bound));
            let _ = LocalForward::run(
                &listener,
                &target,
                opener.as_ref(),
                &limits,
                &NoMetrics,
                &TokioTimer,
            )
            .await;
        });
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.insert(id, task);
        }
        let this = Arc::clone(&self);
        Box::pin(async move {
            match answer.await {
                Ok(Ok(port)) => {
                    if let Ok(mut ports) = this.ports.lock() {
                        ports.insert(id, port);
                    }
                    Ok(())
                }
                Ok(Err(failure)) => Err(failure),
                Err(_) => Err(TunnelFailure::transient("the tunnel's runtime is gone")),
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
        if let Ok(mut ports) = self.ports.lock() {
            ports.remove(&id);
        }
    }
}

// ---------------------------------------------------------------------------
// The helpers of the last test
// ---------------------------------------------------------------------------

/// Waits for a condition, with a **bound**.
///
/// Every wait in a test is bounded: the condition is
/// asked again and again for at most two seconds, and the answer says
/// whether it came true.
async fn wait_for<F, Fut>(mut condition: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if condition().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    condition().await
}

/// The sampler turns the pump's counter into per-second buckets: N bytes
/// moved through a metrics sink show up in the sampled series, and a quiet
/// second after it adds a zero (never a gap).
#[test]
fn the_sampler_shows_the_bytes_the_pump_counted() {
    use emuterra_core::tunnel_runtime::{TrafficSampler, TunnelMeters};
    let meters = TunnelMeters::default();
    let id = TunnelId(7);
    let sink = meters.sink(id);
    sink.on_traffic(Direction::AToB, 300);
    sink.on_traffic(Direction::BToA, 200);
    let mut sampler = TrafficSampler::new(5);
    let t0 = Instant::now();
    let first = sampler.sample(t0, &meters.totals());
    let (_, buckets) = first.iter().find(|(i, _)| *i == id).expect("the tunnel");
    assert_eq!(buckets.len(), 5);
    assert_eq!(buckets.iter().sum::<u64>(), 500);
    let later = sampler.sample(t0 + Duration::from_secs(1), &meters.totals());
    let (_, buckets) = later.iter().find(|(i, _)| *i == id).expect("the tunnel");
    assert_eq!(buckets.iter().sum::<u64>(), 500, "no double count");
    assert_eq!(
        *buckets.last().expect("a bucket"),
        0,
        "a quiet second is zero"
    );
}
