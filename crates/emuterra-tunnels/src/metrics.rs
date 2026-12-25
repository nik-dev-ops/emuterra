//! The **metrics** of a tunnel: what it carried, how long it has been up, and
//! the traffic ring the panel's sparkline is drawn from.
//!
//! ## What is in here
//!
//! * [`TunnelMetrics`] — the counters of **one** tunnel: how many times it was
//!   opened, whether it is up, the bytes in and out, when it came up and the
//!   last error it had.
//! * [`TrafficRing`] — the **per-second** buckets of the last
//!   `tunnels.metrics_window_s` seconds, which is the sparkline's data.
//!
//! ## Two rules, and both of them are decisions
//!
//! 1. **The silent seconds are zero.** A ring that left a **gap** for the
//!    seconds in which nothing moved would be a sparkline that lies about the
//!    traffic: the reader sees a break where there was a flat line, and a
//!    break means *something happened*. So the ring is **zero-filled** — a
//!    second with no traffic is a second with **no bytes**, and it is in the
//!    window like every other second.
//! 2. **The time is an argument.** Nothing here reads a clock: `push` and
//!    `buckets` take the moment, so a test can hand the ring a fake clock and
//!    get the same answer every run — and no test sleeps.
//!
//! ## The window's number
//!
//! The window is `tunnels.metrics_window_s` seconds, and it is **read by the
//! caller** and handed to [`TrafficRing::new`] — the ring holds no copy of a
//! default and no door into the schema of its own.

use std::time::{Duration, Instant};

/// The counters of **one** tunnel.
///
/// A view of what the tunnel has done, and not the tunnel: the metrics are
/// counted by whoever owns the connection, and the panel reads them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TunnelMetrics {
    /// How many times the tunnel has been **opened**.
    opened: u64,
    /// Whether the tunnel is up at this moment.
    active: bool,
    /// The bytes that came **in**.
    bytes_in: u64,
    /// The bytes that went **out**.
    bytes_out: u64,
    /// When it came up, if it is up.
    started_at: Option<Instant>,
    /// The last error it had, if it had one.
    last_error: Option<String>,
}

impl TunnelMetrics {
    /// The metrics of a tunnel that has not been opened yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The tunnel came up.
    ///
    /// The **connection** is counted here and not at the failure: a tunnel
    /// that was opened three times has been **connected** three times, and the
    /// number a person reads in the panel is the number of connections, not
    /// the number of attempts.
    pub fn record_open(&mut self, now: Instant) {
        self.opened = self.opened.saturating_add(1);
        self.active = true;
        self.started_at = Some(now);
    }

    /// The tunnel went down.
    ///
    /// The moment it came up is **kept**: the uptime is the time it was up
    /// and the panel shows the last run's length as well as the current one.
    pub fn record_close(&mut self) {
        self.active = false;
    }

    /// Bytes came **in**.
    pub fn record_in(&mut self, bytes: u64) {
        self.bytes_in = self.bytes_in.saturating_add(bytes);
    }

    /// Bytes went **out**.
    pub fn record_out(&mut self, bytes: u64) {
        self.bytes_out = self.bytes_out.saturating_add(bytes);
    }

    /// The tunnel failed, and the reason is kept.
    ///
    /// A panel that shows a counter and no reason sends the person to the
    /// wrong place — the reason is the fact they can act on.
    pub fn record_error(&mut self, reason: impl Into<String>) {
        self.last_error = Some(reason.into());
    }

    /// How long the tunnel has been up.
    ///
    /// The time is an argument, because the metrics never read a clock. A
    /// tunnel that is **not** up has no uptime: the answer is zero and not
    /// the time since it was opened.
    pub fn uptime(&self, now: Instant) -> Duration {
        match self.started_at {
            Some(started) => now.saturating_duration_since(started),
            None => Duration::ZERO,
        }
    }

    /// How many times the tunnel has been opened.
    pub fn opened(&self) -> u64 {
        self.opened
    }

    /// Whether the tunnel is up.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The bytes that came in.
    pub fn bytes_in(&self) -> u64 {
        self.bytes_in
    }

    /// The bytes that went out.
    pub fn bytes_out(&self) -> u64 {
        self.bytes_out
    }

    /// The bytes in and out, together.
    pub fn total_bytes(&self) -> u64 {
        self.bytes_in.saturating_add(self.bytes_out)
    }

    /// When it came up, if it is up.
    pub fn started_at(&self) -> Option<Instant> {
        self.started_at
    }

    /// The last error it had, if it had one.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

/// The **per-second** buckets of the last `window` seconds.
///
/// The ring is the sparkline's data and nothing else: it holds **one** number
/// per second — the bytes that moved in that second — and the window is the
/// number of seconds it keeps.
///
/// The **silent seconds are zero**, and that is the rule the whole ring
/// exists for: a ring that left a gap would draw a break where there was a
/// flat line, and a break says *something happened*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrafficRing {
    /// How many seconds the ring holds.
    window: usize,
    /// The moment the ring's seconds are counted from — the first push.
    base: Option<Instant>,
    /// The buckets, **oldest first**.
    seconds: Vec<u64>,
    /// The second the last push was counted into.
    last_second: Option<u64>,
}

impl TrafficRing {
    /// A ring that holds `window` seconds.
    ///
    /// A window of zero would hold no second at all, and a ring that holds no
    /// second is a ring that cannot answer; it holds **one** second instead,
    /// and the caller is the one that asks for a window.
    pub fn new(window: usize) -> Self {
        let window = window.max(1);
        Self {
            window,
            base: None,
            seconds: vec![0; window],
            last_second: None,
        }
    }

    /// How many seconds the ring holds.
    pub fn window(&self) -> usize {
        self.window
    }

    /// The bytes that moved in the second of `now`.
    ///
    /// Several pushes in the same second **add up**: the ring counts bytes,
    /// not pushes, and a tunnel that moves a thousand bytes in a hundred small
    /// writes has moved a thousand bytes.
    pub fn push(&mut self, now: Instant, bytes: u64) {
        let second = self.second_of(now);
        self.shift_to(second);
        let last = self.window - 1;
        self.seconds[last] = self.seconds[last].saturating_add(bytes);
    }

    /// The window's buckets, **oldest first**, as of `now`.
    ///
    /// The seconds in which nothing moved are **zero** — they are in the
    /// window like every other second, because a gap would be a lie.
    pub fn buckets(&self, now: Instant) -> Vec<u64> {
        let Some(base) = self.base else {
            // Nothing has been pushed: the window is empty, and it is empty
            // of **zeros** and not of gaps.
            return vec![0; self.window];
        };
        self.shifted(self.second_since(base, now))
    }

    /// The bytes of the whole window, as of `now`.
    pub fn total(&self, now: Instant) -> u64 {
        self.buckets(now)
            .iter()
            .copied()
            .fold(0u64, |a, b| a.saturating_add(b))
    }

    /// The second of `now`, counted from the ring's base.
    ///
    /// The base is the **first** moment the ring was given, so the ring's
    /// seconds are its own and not the machine's.
    fn second_of(&mut self, now: Instant) -> u64 {
        let base = *self.base.get_or_insert(now);
        self.second_since(base, now)
    }

    /// The seconds between the base and `now`.
    fn second_since(&self, base: Instant, now: Instant) -> u64 {
        now.saturating_duration_since(base).as_secs()
    }

    /// Moves the ring's window on to `second`, dropping what fell out of it.
    ///
    /// The buckets are **oldest first**, so the window moves to the **left**
    /// and the seconds that came after the last one are **empty** — they are
    /// at the **end**, and the end is where the newest second lives.
    fn shift_to(&mut self, second: u64) {
        let Some(last) = self.last_second else {
            self.last_second = Some(second);
            return;
        };
        if second <= last {
            return;
        }
        let delta = (second - last) as usize;
        if delta >= self.window {
            self.seconds.iter_mut().for_each(|s| *s = 0);
        } else {
            self.seconds.rotate_left(delta);
            for slot in self.seconds.iter_mut().skip(self.window - delta) {
                *slot = 0;
            }
        }
        self.last_second = Some(second);
    }

    /// The window as it would be at `second`, without changing anything.
    fn shifted(&self, second: u64) -> Vec<u64> {
        let Some(last) = self.last_second else {
            return vec![0; self.window];
        };
        if second <= last {
            return self.seconds.clone();
        }
        let delta = (second - last) as usize;
        if delta >= self.window {
            return vec![0; self.window];
        }
        let mut out = self.seconds.clone();
        out.rotate_left(delta);
        for slot in out.iter_mut().skip(self.window - delta) {
            *slot = 0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_metrics_count_the_bytes_and_the_connections() {
        let _watch = crate::stall::watch();
        let now = Instant::now();
        let mut m = TunnelMetrics::new();
        assert_eq!(m.opened(), 0);
        assert!(!m.is_active());

        m.record_open(now);
        m.record_in(100);
        m.record_in(50);
        m.record_out(7);

        assert_eq!(m.opened(), 1);
        assert!(m.is_active());
        assert_eq!(m.bytes_in(), 150);
        assert_eq!(m.bytes_out(), 7);
        assert_eq!(m.total_bytes(), 157);
        assert_eq!(m.started_at(), Some(now));
        assert_eq!(m.uptime(now), Duration::ZERO);
    }

    #[test]
    fn a_ring_without_a_push_is_all_zeroes() {
        let _watch = crate::stall::watch();
        let ring = TrafficRing::new(4);
        assert_eq!(ring.buckets(Instant::now()), vec![0, 0, 0, 0]);
    }
}
