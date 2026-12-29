//! SSH reconnect timing shared by the window lifecycle and its tests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Exponential delay for an SSH reconnect attempt, in milliseconds.
///
/// The attempt counter is zero based: the first retry waits `base_ms`.
pub fn backoff_ms(base_ms: u64, max_ms: u64, attempt: u32) -> u64 {
    if max_ms == 0 {
        return 0;
    }
    let cap = max_ms.max(1);
    let base = base_ms.max(1).min(cap);
    let shift = attempt.min(63);
    base.saturating_mul(1_u64 << shift).min(cap)
}

/// The visible and automatic retry state for one disconnected SSH pane.
#[derive(Debug, Clone)]
pub struct ReconnectState {
    pub reason: String,
    pub attempt: u32,
    pub retry_at: std::time::Instant,
    pub in_flight: bool,
    pub dismissed: bool,
    /// Set by the attempt in flight when its question was cancelled or
    /// refused: no more automatic tries after it.
    pub refused: Arc<AtomicBool>,
}

impl ReconnectState {
    pub fn disconnected(
        reason: String,
        now: std::time::Instant,
        base_ms: u64,
        max_ms: u64,
    ) -> Self {
        Self {
            reason,
            attempt: 0,
            retry_at: now + std::time::Duration::from_millis(backoff_ms(base_ms, max_ms, 0)),
            in_flight: false,
            dismissed: false,
            refused: Arc::default(),
        }
    }

    pub fn failed(&mut self, reason: String, now: std::time::Instant, base_ms: u64, max_ms: u64) {
        self.reason = reason;
        self.in_flight = false;
        self.dismissed |= self.refused.load(Ordering::SeqCst);
        self.attempt = self.attempt.saturating_add(1);
        self.retry_at =
            now + std::time::Duration::from_millis(backoff_ms(base_ms, max_ms, self.attempt));
    }
}
