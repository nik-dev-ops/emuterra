//! The **retry policy** of one AI call: when a failed attempt is tried
//! again, and how long the program waits before it.
//!
//! "The retry (`ai.max_retries`) is a backoff on 429 and 5xx that **respects
//! `Retry-After`**", and the timeout is `ai.request_timeout_ms`.
//!
//! ## The shape is the repository's own — and the type is **not** the same one
//!
//! `crates/emuterra-transfer/src/retry.rs` has a `RetryPolicy` of exactly
//! these four fields, with the same arithmetic (the delay doubles, the jitter
//! is a fraction of it, and the ceiling is applied **after** the jitter). This
//! module is the **same shape** and a **separate type**, for two reasons that
//! are decisions rather than accidents:
//!
//! * **The AI crate does not depend on the transfer crate.** The transfer
//!   engine is the file-transfer subsystem; the AI crate is deliberately free
//!   of it, and the closure of every crate that uses the AI would grow by the
//!   transfer engine's own dependencies. The shape is copied, not the type.
//! * **The attempt counting is different, and the difference is a fact about
//!   the two settings.** `transfer.retry.max_attempts` is a **total**: five
//!   attempts means five tries, the first one included. `ai.max_retries` is a
//!   number of **repetitions** — the schema says so ("repetitions for
//!   429/5xx") — so three of them are three tries *after* the first one. The
//!   policy keeps the transfer crate's field name (`max_attempts`, a total)
//!   and the mapping is made **once**, in [`RetryPolicy::from_settings`],
//!   where a test can see it.
//!
//! ## The random number is an argument
//!
//! `delay(attempt, unit_random)` takes the jitter's draw from its caller, so
//! the module stays sans-IO (the same rule the transfer engine follows): it
//! never reads a clock and never draws a random number. A policy that drew
//! the number itself would be a policy a test could only check statistically.
//!
//! ## The server's answer beats the policy's arithmetic
//!
//! A `Retry-After` from the server is **respected**: the wait is the
//! server's, not the backoff's. It is still bounded by the policy's ceiling
//! (`ai.retry.max_delay_ms`), because a server that asks for an hour must not
//! be able to hang the program for an hour — the ceiling is a bound on the
//! wait and not on the arithmetic.
//!
//! ## The numbers come from the schema and from nowhere else
//!
//! The numbers are `ai.retry.base_delay_ms`, `ai.retry.max_delay_ms`,
//! `ai.retry.jitter` and `ai.max_retries` — and they are the **same numbers**
//! as the transfer engine's `transfer.retry.*`, because the backoff is one
//! rule in this program and one rule has one set of numbers. A key that is
//! absent falls back to the schema's own default, so this module holds no copy
//! of a default that could drift.

use std::time::Duration;

use emuterra_session::settings::Settings;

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

    /// **Reads the four numbers out of the schema.**
    ///
    /// * `ai.retry.base_delay_ms` — the first retry's delay;
    /// * `ai.retry.max_delay_ms` — the ceiling of the wait;
    /// * `ai.retry.jitter` — the randomisation of the backoff;
    /// * `ai.max_retries` — the number of **repetitions**, so the total of
    ///   attempts is one more than it.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`, `Settings::num_or_default`), so this
    /// module holds no second copy of a default.
    pub fn from_settings(settings: &Settings) -> Self {
        let retries = unsigned(settings.int_or_default("ai.max_retries"));
        Self {
            base: Duration::from_millis(unsigned(
                settings.int_or_default("ai.retry.base_delay_ms"),
            )),
            max_delay: Duration::from_millis(unsigned(
                settings.int_or_default("ai.retry.max_delay_ms"),
            )),
            // The schema counts **repetitions**; the policy counts attempts.
            max_attempts: retries.saturating_add(1).min(u32::MAX as u64) as u32,
            jitter: f64::from(settings.num_or_default("ai.retry.jitter")),
        }
    }

    /// The delay to wait **after** the attempt numbered `attempt` failed.
    ///
    /// `attempt` is counted from zero: `0` is the first try, and the delay it
    /// answers is the one before the **second** try. The answer is `None`
    /// when there is no further attempt — past `max_attempts`, and always
    /// when `max_attempts` is zero.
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

    /// **What the policy says about one failed attempt.**
    ///
    /// The rules, in their order:
    ///
    /// 1. a status that is **not** retried (a `4xx` other than `429`) ends
    ///    the call — the server has answered and the answer will not change;
    /// 2. an attempt the policy does not allow to be followed by another one
    ///    ends the call;
    /// 3. a `Retry-After` from the server is the wait — the server's own
    ///    answer beats the policy's arithmetic — bounded by the ceiling;
    /// 4. otherwise the wait is the backoff's.
    ///
    /// `attempt` is counted from zero (the attempt that just failed is `0`
    /// for the first try) and `unit_random` is the jitter's draw.
    pub fn decide(
        &self,
        attempt: u32,
        status: u16,
        retry_after: Option<Duration>,
        unit_random: f64,
    ) -> Decision {
        if !is_retryable_status(status) {
            return Decision::GiveUp;
        }
        if !self.may_retry(attempt) {
            return Decision::GiveUp;
        }
        let after = match retry_after {
            // The server's answer wins over the arithmetic — but not over
            // the ceiling.
            Some(wait) => wait.min(self.max_delay),
            None => match self.delay(attempt, unit_random) {
                Some(delay) => delay,
                None => return Decision::GiveUp,
            },
        };
        Decision::Retry { after }
    }

    /// The delay **without** the jitter and without the ceiling:
    /// `base * 2^attempt`.
    fn nominal(&self, attempt: u32) -> Duration {
        // `attempt` is below `max_attempts`, which is below 51, so the shift
        // cannot overflow — but the multiplication can, and an overflow that
        // wrapped would be a delay of a few nanoseconds instead of the
        // ceiling. `checked_mul` answers `None` there, and the ceiling —
        // which the caller applies — is the right answer.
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

/// **What the policy says about a failed attempt.**
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// **Try again**, after this long.
    Retry {
        /// How long to wait before the next attempt.
        after: Duration,
    },
    /// **Do not try again** — the call ends here.
    GiveUp,
}

/// **Whether a status is one the policy retries.**
///
/// A `429` and a `5xx` are retried; every other `4xx` is **not** — the
/// server has answered and the answer will not change.
///
/// The `429` is the exception inside the `4xx`, and it is the reason the rule
/// is written as it is: a rate limit is a temporary condition and every other
/// client error is a permanent one.
pub fn is_retryable_status(status: u16) -> bool {
    status == 429 || (500..600).contains(&status)
}

/// The **timeout** of one call — `ai.request_timeout_ms`.
///
/// It is a **value and not a number in the code**: the schema owns it, and
/// a key that is absent falls back to the schema's own default.
///
/// The timeout is the bound of **one attempt**, and it is not the retry's
/// business: a call that times out is the HTTP seam's report to make, and
/// the policy decides what happens to a *status*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeout {
    /// How long one attempt may take.
    pub after: Duration,
}

impl Timeout {
    /// A timeout of the given length.
    pub fn new(after: Duration) -> Self {
        Self { after }
    }

    /// **Reads `ai.request_timeout_ms` out of the schema.**
    ///
    /// A key that is absent falls back to the schema's own default, so this
    /// module holds no copy of a default.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            after: Duration::from_millis(unsigned(
                settings.int_or_default("ai.request_timeout_ms"),
            )),
        }
    }

    /// Whether an attempt that took `elapsed` has **run out of time**.
    ///
    /// The bound is exclusive: an attempt that took exactly the timeout is
    /// still inside it — the timeout is the moment after which the attempt is
    /// given up, and a comparison that gave up a millisecond early would
    /// make the number a lie.
    pub fn expired(&self, elapsed: Duration) -> bool {
        elapsed > self.after
    }
}

/// The jitter of a delay: `nominal * (1 - jitter + 2 * jitter * r)`.
///
/// At `r = 0` the answer is `nominal * (1 - jitter)`, at `r = 1` it is
/// `nominal * (1 + jitter)` — the two ends of the fraction, and the two the
/// tests ask for. A jitter of zero leaves the delay exactly as it was.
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
