//! A connect timeout that does **not** run while a person is answering a dialog.
//!
//! ## Why this exists
//!
//! The connect timeout is a bound on the **network**: the TCP connect, the
//! handshake up to the host-key question, the exchanges of the authentication. A
//! host-key dialog, a password, a passphrase or a keyboard-interactive prompt is
//! a **person** thinking, and a slow answer used to fail the connect: the clock
//! ran while the dialog waited.
//!
//! ## How
//!
//! A [`PauseMeter`] counts the time spent in [`PauseMeter::pause`] guards. The
//! engine holds one guard around every call that waits for a person, and every
//! deadline in the connect ([`timeout`] here, [`recv_timeout`] for the thread
//! that waits for the session) is measured as *elapsed minus paused*.
//!
//! The meter reaches the engine through a task-local ([`scope`]/[`current`]), so
//! the caller that owns the outer deadline (`emuterra-core`'s connect thread)
//! and the engine's inner timeout count against **one** clock without a new
//! field on every request literal.

use std::future::Future;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often a deadline looks at the clock again.
const TICK: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Inner {
    /// The time already spent paused, in closed guards.
    total: Duration,
    /// When the outermost open guard began.
    since: Option<Instant>,
    /// How many guards are open.
    depth: u32,
}

/// The time a connect has spent waiting for a person.
#[derive(Default)]
pub struct PauseMeter {
    inner: Mutex<Inner>,
}

/// While it lives, the meter is **paused**.
pub struct PauseGuard {
    meter: Arc<PauseMeter>,
}

impl PauseMeter {
    /// A meter with nothing paused.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Pauses the meter until the guard is dropped. Guards nest.
    pub fn pause(self: &Arc<Self>) -> PauseGuard {
        let mut inner = self.inner.lock().expect("the pause meter lock");
        if inner.depth == 0 {
            inner.since = Some(Instant::now());
        }
        inner.depth += 1;
        PauseGuard {
            meter: Arc::clone(self),
        }
    }

    /// The time spent paused since the meter was made, an open pause included.
    pub fn paused(&self) -> Duration {
        let inner = self.inner.lock().expect("the pause meter lock");
        inner.total + inner.since.map_or(Duration::ZERO, |s| s.elapsed())
    }

    /// Whether a guard is open now.
    pub fn is_paused(&self) -> bool {
        self.inner.lock().expect("the pause meter lock").depth > 0
    }
}

impl Drop for PauseGuard {
    fn drop(&mut self) {
        let mut inner = self.meter.inner.lock().expect("the pause meter lock");
        inner.depth = inner.depth.saturating_sub(1);
        if inner.depth == 0 {
            if let Some(since) = inner.since.take() {
                inner.total += since.elapsed();
            }
        }
    }
}

/// The deadline passed (not counting the paused time).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Elapsed;

/// A stopwatch that does not count the meter's paused time.
struct Active<'a> {
    meter: &'a PauseMeter,
    start: Instant,
    paused_at_start: Duration,
}

impl<'a> Active<'a> {
    fn start(meter: &'a PauseMeter) -> Self {
        Self {
            meter,
            start: Instant::now(),
            paused_at_start: meter.paused(),
        }
    }

    fn elapsed(&self) -> Duration {
        let paused = self.meter.paused().saturating_sub(self.paused_at_start);
        self.start.elapsed().saturating_sub(paused)
    }
}

tokio::task_local! {
    static CURRENT: Arc<PauseMeter>;
}

/// The meter of the connect this async task belongs to, if its caller made one.
pub fn current() -> Option<Arc<PauseMeter>> {
    CURRENT.try_with(Arc::clone).ok()
}

/// Runs `future` with `meter` as the connect's meter ([`current`]).
pub async fn scope<F: Future>(meter: Arc<PauseMeter>, future: F) -> F::Output {
    CURRENT.scope(meter, future).await
}

/// Like `tokio::time::timeout`, but the clock stops while `meter` is paused.
pub async fn timeout<F: Future>(
    budget: Duration,
    meter: &PauseMeter,
    future: F,
) -> Result<F::Output, Elapsed> {
    let clock = Active::start(meter);
    tokio::pin!(future);
    loop {
        let elapsed = clock.elapsed();
        if elapsed >= budget {
            return Err(Elapsed);
        }
        let wait = (budget - elapsed).min(TICK);
        tokio::select! {
            out = &mut future => return Ok(out),
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// Like `Receiver::recv_timeout`, but the clock stops while `meter` is paused.
pub fn recv_timeout<T>(
    rx: &Receiver<T>,
    budget: Duration,
    meter: &PauseMeter,
) -> Result<T, RecvTimeoutError> {
    let clock = Active::start(meter);
    loop {
        let elapsed = clock.elapsed();
        if elapsed >= budget {
            return Err(RecvTimeoutError::Timeout);
        }
        match rx.recv_timeout((budget - elapsed).min(TICK)) {
            Err(RecvTimeoutError::Timeout) => {}
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_clock_does_not_run_while_paused() {
        let meter = PauseMeter::new();
        let m = meter.clone();
        let result = timeout(Duration::from_millis(150), &meter, async move {
            let guard = m.pause();
            tokio::time::sleep(Duration::from_millis(500)).await;
            drop(guard);
            7
        })
        .await;
        assert_eq!(result, Ok(7));
    }

    #[tokio::test]
    async fn the_clock_runs_when_nothing_is_paused() {
        let meter = PauseMeter::new();
        let result = timeout(Duration::from_millis(150), &meter, async {
            tokio::time::sleep(Duration::from_millis(600)).await;
        })
        .await;
        assert_eq!(result, Err(Elapsed));
    }

    #[test]
    fn recv_timeout_waits_through_a_pause() {
        let meter = PauseMeter::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let m = meter.clone();
        std::thread::spawn(move || {
            let guard = m.pause();
            std::thread::sleep(Duration::from_millis(400));
            drop(guard);
            let _ = tx.send(1);
        });
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(recv_timeout(&rx, Duration::from_millis(150), &meter), Ok(1));
    }
}
