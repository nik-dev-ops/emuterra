//! The reconnect rule and the metrics.
//!
//! Every test here is a **claim a person can make** about a tunnel that
//! failed:
//!
//! * a **permanent** failure is not retried — a refused password must not be
//!   tried again every five minutes;
//! * a **transient** failure is retried when the reconnect is on, and is
//!   **final** when it is off;
//! * the delay **doubles** and is **capped**, and the cap is on the delay
//!   that is really waited — the jitter is **after** the cap's input and
//!   **before** the cap;
//! * the backoff is **reset** after a tunnel has been up for a full capped
//!   interval;
//! * the metrics ring holds the last window and **fills the silence with
//!   zero** — a gap would be a sparkline that lies;
//! * and the metrics count the bytes and the connections.
//!
//! Nothing here opens a socket, spawns a thread, sleeps or reads a clock:
//! the crate is **sans-IO**, so **the time is an argument** and **the random
//! draw is an argument** — the jitter's two ends are asked for and got, and
//! a statistical check is not a check.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_tunnels::{
    FailureKind, RetrySchedule, TrafficRing, TunnelKind, TunnelManager, TunnelMetrics,
    TunnelSettings, TunnelSpec, TunnelState, JITTER_FRACTION,
};

/// A manager with the schema's own defaults.
fn manager() -> TunnelManager {
    TunnelManager::new(TunnelSettings::from_settings(&Settings::default()))
}

/// A manager whose settings the test has changed.
fn manager_with(settings: &Settings) -> TunnelManager {
    TunnelManager::new(TunnelSettings::from_settings(settings))
}

/// A local tunnel on `web-1`, named `logs`.
fn logs_tunnel() -> TunnelSpec {
    TunnelSpec::new("logs", TunnelKind::Local, "web-1").with_port(8080)
}

/// The delay of the backoff doubles and is capped.
///
/// The **nominal** series is `base * 2^attempt`, and the ceiling is the
/// longest delay the rule may wait. The jitter is **zero** in this test, so
/// the series is the nominal one and the numbers can be written out.
#[test]
fn the_backoff_doubles_and_is_capped() {
    let _watch = emuterra_tunnels::stall::watch();
    let schedule = RetrySchedule::new(
        Duration::from_millis(1000),
        Duration::from_millis(300_000),
        0.0,
    );

    assert_eq!(schedule.delay(0, 0.5), Duration::from_millis(1000));
    assert_eq!(schedule.delay(1, 0.5), Duration::from_millis(2000));
    assert_eq!(schedule.delay(2, 0.5), Duration::from_millis(4000));
    assert_eq!(schedule.delay(3, 0.5), Duration::from_millis(8000));

    // The cap: the series is still doubling at attempt 9, and the delay is
    // the ceiling.
    assert_eq!(
        schedule.delay(9, 0.5),
        Duration::from_millis(300_000),
        "the delay is capped at the maximum"
    );
    assert_eq!(
        schedule.delay(60, 0.5),
        Duration::from_millis(300_000),
        "and a very large attempt count does not overflow past it"
    );
}

/// The jitter **never** exceeds the cap.
///
/// The cap is on the delay that is **really waited**, so it is applied
/// **after** the jitter: without the `min(max)` after the jitter this test fails.
#[test]
fn the_jitter_never_exceeds_the_cap() {
    let _watch = emuterra_tunnels::stall::watch();
    let schedule = RetrySchedule::new(
        Duration::from_millis(1000),
        Duration::from_millis(3500),
        JITTER_FRACTION,
    );

    // The nominal delay of attempt 2 is 4 s, and the jitter's upper end
    // makes it 4.8 s — which is over the ceiling.
    assert_eq!(
        schedule.delay(2, 1.0),
        Duration::from_millis(3500),
        "the jitter is applied before the cap, so the cap is on the waited delay"
    );
    assert_eq!(
        schedule.delay(2, 0.0),
        Duration::from_millis(3200),
        "and the lower end of the jitter is not capped away"
    );
    assert_eq!(
        schedule.delay(0, 1.0),
        Duration::from_millis(1200),
        "the first delay carries the jitter too"
    );
}

/// An **authentication** failure is not retried.
///
/// The tunnel is also **not** waiting for anything, so there is no delay
/// before a next attempt — there is no next attempt.
#[test]
fn an_authentication_failure_is_not_retried() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Permanent,
        "the password was refused",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Failed),
        "a permanent failure ends in `Failed`"
    );
    assert_eq!(
        m.backoff_delay(id, 0.5),
        None,
        "and there is no delay before a next attempt, because there is none"
    );
    assert_eq!(
        m.attempts(id),
        Some(0),
        "a tunnel that is not being retried has no attempts"
    );
}

/// A **transient** failure is retried when the reconnect is on.
///
/// The tunnel waits in `Backoff`, the delay is the schedule's **base** (the
/// jitter's middle is the nominal delay), and the retry puts it back into
/// `Starting`.
#[test]
fn a_transient_failure_is_retried_when_reconnect_is_on() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Transient,
        "the connection dropped",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Backoff),
        "a transient failure waits for the reconnect rule"
    );
    assert_eq!(
        m.backoff_delay(id, 0.5),
        Some(Duration::from_millis(5000)),
        "the first delay is the base, and the draw of 0.5 is the middle of the jitter"
    );
    assert_eq!(
        m.backoff_delay(id, 0.0),
        Some(Duration::from_millis(4000)),
        "the lower end of the jitter is the base minus a fifth"
    );
    assert_eq!(
        m.backoff_delay(id, 1.0),
        Some(Duration::from_millis(6000)),
        "and the upper end is the base plus a fifth"
    );
    assert_eq!(m.attempts(id), Some(1), "the tunnel has had one failure");

    m.retry(id).expect("a tunnel in backoff may be retried");
    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Starting),
        "the retry starts the tunnel again"
    );
}

/// With the reconnect **off**, every failure is final.
///
/// Not only the permanent ones: a person who turned the reconnect off asked
/// for a tunnel that does not come back by itself, and a tunnel that came
/// back anyway would be a tunnel that ignored the setting.
#[test]
fn reconnect_off_makes_every_failure_final() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut settings = Settings::default();
    settings
        .set("tunnels.reconnect", "false")
        .expect("the key is in the schema");
    let mut m = manager_with(&settings);

    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Transient,
        "the connection dropped",
    )
    .expect("the tunnel is starting");

    assert_eq!(
        m.state_of(id),
        Some(TunnelState::Failed),
        "with the reconnect off, a transient failure is final too"
    );
    assert_eq!(
        m.backoff_delay(id, 0.5),
        None,
        "and there is no delay before a next attempt"
    );
}

/// The backoff is **reset** after a stable run.
///
/// A tunnel that has been up for a full capped interval is a tunnel that
/// starts again from the beginning: the delay is the **base** and not the
/// next number of the doubling series. A tunnel that failed again after a
/// second is a different thing — it inherits the delay of the failure before
/// it.
#[test]
fn the_backoff_resets_after_a_stable_run() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m.add(logs_tunnel()).expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");

    let up = Instant::now();
    m.on_connected(id, up).expect("the tunnel is starting");

    // A failure a second later: the tunnel has **not** been up for a capped
    // interval, so the counter grows.
    m.on_failure(
        id,
        up + Duration::from_millis(1000),
        FailureKind::Transient,
        "the connection dropped",
    )
    .expect("the tunnel is running");
    assert_eq!(m.attempts(id), Some(1));
    assert_eq!(
        m.backoff_delay(id, 0.5),
        Some(Duration::from_millis(5000)),
        "the first delay is the base"
    );

    // The retry, and the tunnel comes up and stays up for the whole capped
    // interval (five minutes by the schema's default).
    m.retry(id).expect("the tunnel is in backoff");
    let up_again = up + Duration::from_millis(2000);
    m.on_connected(id, up_again)
        .expect("the tunnel is starting");
    m.on_failure(
        id,
        up_again + Duration::from_millis(300_000),
        FailureKind::Transient,
        "the connection dropped again",
    )
    .expect("the tunnel is running");

    assert_eq!(
        m.attempts(id),
        Some(1),
        "a tunnel that has been up for a full capped interval starts the \
         series again"
    );
    assert_eq!(
        m.backoff_delay(id, 0.5),
        Some(Duration::from_millis(5000)),
        "and the delay is the base and not the next number of the series"
    );
}

/// A tunnel that is waiting does not close its session.
///
/// `exit_on_failure` is the person's own statement, and it is about a
/// failure that is **final**: a tunnel that is about to come back has not
/// failed for good, and the session is not a hostage of it.
#[test]
fn a_tunnel_that_is_waiting_does_not_close_its_session() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut m = manager();
    let id = m
        .add(logs_tunnel().with_exit_on_failure(true))
        .expect("the tunnel is added");
    m.start(id, false)
        .expect("the default bind is the loopback");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Transient,
        "the connection dropped",
    )
    .expect("the tunnel is starting");

    assert!(
        m.sessions_to_close().is_empty(),
        "a tunnel that is waiting for its retry closes nothing"
    );

    m.retry(id).expect("the tunnel is in backoff");
    m.on_failure(
        id,
        Instant::now(),
        FailureKind::Permanent,
        "the password was refused",
    )
    .expect("the tunnel is starting");
    assert_eq!(
        m.sessions_to_close(),
        vec!["web-1".to_string()],
        "and a final failure closes the session, as the flag says"
    );
}

/// The ring holds the last window and fills the silence with **zero**.
///
/// A gap would be a sparkline that lies: the reader sees a break where there
/// was a flat line, and a break says *something happened*.
#[test]
fn the_ring_holds_the_last_window_and_fills_silence_with_zero() {
    let _watch = emuterra_tunnels::stall::watch();
    let start = Instant::now();
    let mut ring = TrafficRing::new(4);

    ring.push(start, 10);
    ring.push(start + Duration::from_secs(2), 5);

    // The window is the last four seconds, **oldest first**, and it ends
    // with the current second: the first bucket is the second before the
    // first push, and it is **zero**.
    assert_eq!(
        ring.buckets(start + Duration::from_secs(2)),
        vec![0, 10, 0, 5],
        "the window is the last four seconds, and the silent seconds are zero"
    );
    assert_eq!(
        ring.total(start + Duration::from_secs(2)),
        15,
        "and the total is the bytes of the window"
    );

    // Two pushes in the same second add up: the ring counts **bytes**.
    ring.push(start + Duration::from_secs(2), 7);
    assert_eq!(
        ring.buckets(start + Duration::from_secs(2)),
        vec![0, 10, 0, 12],
        "the bytes of one second are added up"
    );

    // The window moves on, and what falls out of it is gone.
    assert_eq!(
        ring.buckets(start + Duration::from_secs(5)),
        vec![12, 0, 0, 0],
        "the seconds that fell out of the window are gone"
    );
    assert_eq!(
        ring.buckets(start + Duration::from_secs(9)),
        vec![0, 0, 0, 0],
        "and a window with nothing in it is all zeroes and not a gap"
    );
}

/// The metrics count the bytes and the connections.
///
/// The **connections** are counted and not the attempts: a tunnel that was
/// opened three times has been connected three times, and that is the number
/// a person reads in the panel.
#[test]
fn the_metrics_count_the_bytes_and_the_connections() {
    let _watch = emuterra_tunnels::stall::watch();
    let now = Instant::now();
    let mut m = TunnelMetrics::new();

    m.record_open(now);
    m.record_in(100);
    m.record_out(20);
    m.record_close();
    m.record_open(now + Duration::from_secs(5));
    m.record_in(7);

    assert_eq!(m.opened(), 2, "the tunnel was opened twice");
    assert!(m.is_active(), "and it is up");
    assert_eq!(m.bytes_in(), 107, "the bytes in are counted");
    assert_eq!(m.bytes_out(), 20, "and the bytes out");
    assert_eq!(
        m.uptime(now + Duration::from_secs(5)),
        Duration::ZERO,
        "the uptime is measured from the last time it came up"
    );

    m.record_error("the connection dropped");
    assert_eq!(
        m.last_error(),
        Some("the connection dropped"),
        "the last error is kept, because it is the fact a person can act on"
    );
}

/// The reconnect's settings are read out of the schema.
///
/// They are the **first** product readers of `tunnels.reconnect`,
/// `tunnels.reconnect_backoff_ms`, `tunnels.reconnect_max_backoff_ms` and
/// `tunnels.metrics_window_s` — and they are read through the schema's own
/// readers, so the crate holds no second copy of a default.
#[test]
fn the_reconnect_settings_are_read_from_the_schema() {
    let _watch = emuterra_tunnels::stall::watch();
    let mut settings = Settings::default();
    settings
        .set("tunnels.reconnect_backoff_ms", "1000")
        .expect("the key is in the schema");
    settings
        .set("tunnels.reconnect_max_backoff_ms", "60000")
        .expect("the key is in the schema");
    settings
        .set("tunnels.metrics_window_s", "120")
        .expect("the key is in the schema");

    let read = TunnelSettings::from_settings(&settings);
    assert!(read.reconnect(), "the reconnect is on by default");
    assert_eq!(read.reconnect_backoff_ms(), 1000);
    assert_eq!(read.reconnect_max_backoff_ms(), 60000);
    assert_eq!(read.metrics_window_s(), 120);

    let schedule = read.retry_schedule();
    assert_eq!(
        schedule.delay(0, 0.5),
        Duration::from_millis(1000),
        "the schedule is built from the settings, not from a copy of them"
    );
    assert_eq!(
        schedule.delay(20, 0.5),
        Duration::from_millis(60000),
        "and its ceiling is the setting's own ceiling"
    );
}
