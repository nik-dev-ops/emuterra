//! The **reconnect rule**: how a failure is classified and how long the next attempt waits.
//!
//! ## The two facts this module holds
//!
//! 1. **A failure is classified.** A **transient** failure (the connection
//!    dropped, a timeout, a refused TCP connect) is worth another attempt; a
//!    **permanent** one (authentication refused, the host key changed, the
//!    bind refused, the port taken) is **not**: retrying a refused password
//!    every five minutes locks accounts, and a person who is told *retrying*
//!    about a thing that will never work is sent to the wrong place.
//! 2. **The delay doubles and is capped.** It doubles from
//!    `tunnels.reconnect_backoff_ms`, carries a ±20 % jitter, and is capped by
//!    `tunnels.reconnect_max_backoff_ms` — **after** the jitter, because the
//!    ceiling is on the delay that is **really waited** and not on the nominal
//!    one.
//!
//! ## Is this the transfer crate's policy? **No — and the difference is the point**
//!
//! `emuterra-transfer`'s [`RetryPolicy`](../../emuterra_transfer/retry.rs) is the
//! tree's own retry policy, and this module is **a different policy for a
//! different purpose**:
//!
//! | | the transfer's policy | this one |
//! |---|---|---|
//! | what is retried | a **chunk**, then a **file** | a whole **tunnel** |
//! | how many attempts | a **total** (`max_attempts`), and then there is no next try | **unbounded** — the tunnel retries until the person stops it |
//! | what the ceiling does | stops the retrying | only **caps the delay**; it never ends the retrying |
//!
//! So the two are **not** the same rule and one is not a copy of the other: a
//! file that failed five times is a file the person must be told about, and a
//! tunnel that failed five times is a tunnel that is still supposed to come
//! back. What the two share is the **shape** — a doubling delay, a jitter
//! whose draw is an argument, and a ceiling applied after the jitter — and the
//! shape is shared on purpose, because it is the shape that can be tested
//! exactly.
//!
//! ## The two arguments
//!
//! * **The time is an argument.** Nothing here reads a clock: the delay is a
//!   number of milliseconds, and the caller decides when it starts.
//! * **The random draw is an argument.** [`RetrySchedule::delay`] takes the
//!   jitter's draw from its caller, so the jitter is checked **exactly** —
//!   the two ends of its range are asked for and got. A policy that drew the
//!   number itself could only be checked statistically, and a statistical
//!   check is not a check.
//!
//! ## The jitter's number
//!
//! **±20 %** is the **specification's** number, and it is a **constant of the specification** and
//! not a setting: there is no jitter key, so there is no jitter key to read (`named-keys: absent`). It is therefore written
//! down **once** — here — and the place that builds the schedule uses this constant.

use std::time::Duration;

/// The jitter of the reconnect delay, as a **fraction**: `0.2` means ±20 %.
///
/// This is the **specification's** number and it is written down **once**,
/// here: there is no jitter key, so a second copy of this
/// number would be a number nobody could change.
pub const JITTER_FRACTION: f64 = 0.2;

/// How a failure is **classified**.
///
/// The two answers are two different facts, and the difference is the whole
/// point of the classification:
///
/// * a **transient** failure is worth another attempt;
/// * a **permanent** failure is **not**, and retrying it is not "being
///   persistent" — it is locking an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The connection dropped, a timeout, a refused TCP connect — the same
    /// attempt may work next time.
    Transient,
    /// Authentication refused, the host key changed, the bind refused, the
    /// port taken — the same attempt will fail the same way.
    Permanent,
}

impl FailureKind {
    /// The kind's own name, for a sentence.
    pub fn as_str(self) -> &'static str {
        match self {
            FailureKind::Transient => "transient",
            FailureKind::Permanent => "permanent",
        }
    }

    /// Whether this failure may be retried at all.
    ///
    /// A permanent failure never may. A transient one may — but only when the
    /// person asked for the reconnect (`tunnels.reconnect`), which is the
    /// manager's rule and not this one's.
    pub fn may_be_retried(self) -> bool {
        matches!(self, FailureKind::Transient)
    }
}

/// The schedule a tunnel's **reconnect** follows.
///
/// The delay **doubles** from the base, carries a **jitter**, and is capped
/// by the maximum — the cap **after** the jitter, because the ceiling is on
/// the delay that is really waited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetrySchedule {
    /// The delay of the **first** retry; every later one doubles it.
    pub base: Duration,
    /// The ceiling of the delay — of the delay that is **actually** waited.
    pub max: Duration,
    /// The randomisation, as a **fraction** of the delay: `0.2` means ±20 %.
    pub jitter: f64,
}

impl RetrySchedule {
    /// A schedule with the three numbers given.
    pub fn new(base: Duration, max: Duration, jitter: f64) -> Self {
        Self { base, max, jitter }
    }

    /// The delay to wait **after** the attempt numbered `attempt` failed.
    ///
    /// `attempt` is counted from zero: `0` is the first try, and the delay it
    /// answers is the one before the **second** try. There is no "no further
    /// attempt" answer here — a tunnel's reconnect is **unbounded** (until the
    /// person stops it), and that is the difference from the transfer crate's
    /// policy, which has a total number of attempts.
    ///
    /// `unit_random` is the jitter's draw, in `0.0..=1.0`; a value outside
    /// that range is clamped, because a caller that drew a number it should
    /// not have must not be able to push the delay past the ceiling.
    pub fn delay(&self, attempt: u32, unit_random: f64) -> Duration {
        let nominal = self.nominal(attempt);
        let jittered = jitter(nominal, self.jitter, unit_random);
        // The ceiling is on the delay that is really waited, and it is applied
        // **once**, after the jitter.
        jittered.min(self.max)
    }

    /// The delay **without** the jitter and without the ceiling:
    /// `base * 2^attempt`.
    ///
    /// The doubling is clamped at the ceiling, so an attempt count of a
    /// thousand cannot overflow into a delay of a few nanoseconds.
    fn nominal(&self, attempt: u32) -> Duration {
        let factor = 1u64
            .checked_shl(attempt)
            .unwrap_or(u64::MAX)
            .min(u32::MAX as u64) as u32;
        match self.base.checked_mul(factor) {
            Some(delay) => delay,
            None => self.max,
        }
    }
}

/// The jitter of a delay: `nominal * (1 - fraction + 2 * fraction * r)`.
///
/// At `r = 0` the answer is `nominal * (1 - fraction)`, at `r = 1` it is
/// `nominal * (1 + fraction)` — the two ends of the fraction, and the two a
/// test asks for. A jitter of zero leaves the delay exactly as it was.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_kinds_are_two_facts() {
        let _watch = crate::stall::watch();
        assert!(FailureKind::Transient.may_be_retried());
        assert!(!FailureKind::Permanent.may_be_retried());
        assert_eq!(FailureKind::Transient.as_str(), "transient");
        assert_eq!(FailureKind::Permanent.as_str(), "permanent");
    }

    /// The jitter's two ends, **exactly**.
    ///
    /// The draw is an argument, so the two ends of the range are asked for and
    /// got — a statistical check would be a check that could pass by luck.
    #[test]
    fn the_jitter_has_two_exact_ends() {
        let _watch = crate::stall::watch();
        let s = RetrySchedule::new(
            Duration::from_millis(1000),
            Duration::from_millis(300_000),
            JITTER_FRACTION,
        );
        assert_eq!(s.delay(0, 0.0), Duration::from_millis(800));
        assert_eq!(s.delay(0, 0.5), Duration::from_millis(1000));
        assert_eq!(s.delay(0, 1.0), Duration::from_millis(1200));
    }
}
