//! The retry policy: how long a failed chunk or a failed file waits.
//!
//! An **individual chunk retry is separate from the retry of the file**, so the
//! policy is a **value** that both callers hold: it decides nothing about what is
//! being retried.
//!
//! Three decisions live here, and each of them is argued rather than assumed.
//!
//! * **The random number is an argument.** `delay(attempt, unit_random)` takes the
//!   jitter's random draw from its caller, so the engine stays sans-IO and a test
//!   can ask for the two ends of the jitter's range and get them exactly. A policy
//!   that drew the number itself would be a policy a test could only check
//!   statistically.
//! * **The ceiling is on the delay that is actually waited**, not only on the
//!   nominal one. The jitter multiplies the nominal delay, so a ceiling
//!   applied before the jitter would be exceeded by the delay the engine
//!   really sleeps for; the ceiling is applied **after** it.
//! * **`max_attempts` is a total, not a number of retries.** Five attempts
//!   means five tries — the first one and four more — so the delay asked for
//!   after the fifth failure is `None`: there is no sixth try to wait for.
//!
//! The four numbers come from the schema and from nowhere else:
//! `transfer.retry.max_attempts`, `transfer.retry.base_delay_ms`,
//! `transfer.retry.max_delay_ms` and `transfer.retry.jitter`.

use std::time::Duration;

use emuterra_session::Settings;

/// The backoff a failed attempt waits before the next one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetryPolicy {
    /// The delay of the **first** retry; every later one doubles it.
    pub base: Duration,
    /// The ceiling of the delay — of the delay that is actually waited.
    pub max_delay: Duration,
    /// The **total** number of attempts, the first one included.
    pub max_attempts: u32,
    /// The randomisation, as a **fraction** of the delay: `0.2` means ±20 %.
    pub jitter: f64,
}

impl RetryPolicy {
    /// A policy with the four numbers given.
    pub fn new(base: Duration, max_delay: Duration, max_attempts: u32, jitter: f64) -> Self {
        Self {
            base,
            max_delay,
            max_attempts,
            jitter,
        }
    }

    /// Reads the four `transfer.retry` keys out of the settings:
    /// `transfer.retry.max_attempts`, `transfer.retry.base_delay_ms`,
    /// `transfer.retry.max_delay_ms` and `transfer.retry.jitter`.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`, `Settings::num_or_default`), so this
    /// module holds no second copy of a default that could drift away from
    /// the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            base: Duration::from_millis(unsigned(
                settings.int_or_default("transfer.retry.base_delay_ms"),
            )),
            max_delay: Duration::from_millis(unsigned(
                settings.int_or_default("transfer.retry.max_delay_ms"),
            )),
            max_attempts: unsigned(settings.int_or_default("transfer.retry.max_attempts")) as u32,
            jitter: f64::from(settings.num_or_default("transfer.retry.jitter")),
        }
    }

    /// The delay to wait **after** the attempt numbered `attempt` failed.
    ///
    /// `attempt` is counted from zero: `0` is the first try, and the delay it
    /// answers is the one before the **second** try. The answer is `None` when
    /// there is no further attempt — past `max_attempts`, and always when
    /// `max_attempts` is zero.
    ///
    /// `unit_random` is the jitter's draw, in `0.0..=1.0`; a value outside
    /// that range is clamped, because a caller that drew a number it should
    /// not have must not be able to push the delay past the ceiling.
    pub fn delay(&self, attempt: u32, unit_random: f64) -> Option<Duration> {
        if self.max_attempts == 0 {
            // Zero attempts: there is no first try, so there is no retry
            // either. The policy is not "unlimited" — it is *nothing*.
            return None;
        }
        // The attempt that just failed was the last one the policy allows.
        if attempt.saturating_add(1) >= self.max_attempts {
            return None;
        }
        let nominal = self.nominal(attempt);
        let jittered = jitter(nominal, self.jitter, unit_random);
        // The ceiling is on the delay that is really waited, and it is
        // applied **once**, after the jitter.
        Some(jittered.min(self.max_delay))
    }

    /// Whether the attempt numbered `attempt` may be followed by another one.
    pub fn may_retry(&self, attempt: u32) -> bool {
        self.max_attempts > 0 && attempt.saturating_add(1) < self.max_attempts
    }

    /// The delay **without** the jitter and without the ceiling:
    /// `base * 2^attempt`.
    fn nominal(&self, attempt: u32) -> Duration {
        // `attempt` is below `max_attempts`, which is below 51, so the shift
        // cannot overflow — but the multiplication can, and an overflow that
        // wrapped would be a delay of a few nanoseconds instead of the
        // ceiling. `checked_mul` answers `None` there, and the ceiling — which
        // the caller applies — is the right answer.
        let factor = 1u64
            .checked_shl(attempt)
            .unwrap_or(u64::MAX)
            .min(u32::MAX as u64) as u32;
        match self.base.checked_mul(factor) {
            Some(delay) => delay,
            None => self.max_delay,
        }
    }
}

/// The jitter of a delay: `nominal * (1 - jitter + 2 * jitter * r)`.
///
/// At `r = 0` the answer is `nominal * (1 - jitter)`, at `r = 1` it is
/// `nominal * (1 + jitter)` — the two ends of the fraction, and the two the
/// plan's test asks for. A jitter of zero leaves the delay exactly as it was.
fn jitter(nominal: Duration, fraction: f64, unit_random: f64) -> Duration {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction == 0.0 {
        return nominal;
    }
    let r = unit_random.clamp(0.0, 1.0);
    let factor = 1.0 - fraction + 2.0 * fraction * r;
    let nanos = nominal.as_nanos() as f64 * factor;
    if nanos <= 0.0 {
        Duration::ZERO
    } else {
        Duration::from_nanos(nanos as u64)
    }
}

/// Reads an integer setting and answers it as an unsigned number.
///
/// The schema's ranges start at zero, so a negative value can only be a
/// hand-edited file — and a negative number of attempts or milliseconds is
/// not a thing.
fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
