//! The rate limiter: the bucket that shapes how fast the engine may move bytes.
//!
//! `transfer.rate_limit_bps` is the ceiling in **bytes per second** and `0`
//! means *no limit* — the schema's own description says so, and a rate of zero
//! is therefore not "no bytes at all" but "every byte". `transfer.rate_limit_burst_kb`
//! is the burst allowed before the limit applies, and `transfer.rate_limit_scope`
//! says whether the limit is **per session** or **global** (shared by all of
//! them).
//!
//! "A rate limit of 10 MiB/s → measured 9–11 MiB/s".
//!
//! Two decisions are in here and both are arguments.
//!
//! * **The time is an argument.** `take(bytes, now)` is handed the time, so the bucket
//!   never reads the clock and a test can drive ten simulated seconds in a
//!   millisecond. The bucket also never reads the clock **when it is made**: the first
//!   `take` is the one that sets the bucket's starting point, and the burst is
//!   available from that moment.
//! * **A request larger than the burst is admitted over time, not refused.**
//!   The engine's unit of work is a chunk, and a chunk can be larger than the
//!   burst (the burst's default is 128 KiB and the chunk's default is 4 MiB).
//!   A bucket that refused every such request would refuse every transfer of
//!   a default-sized chunk, so the bucket's capacity grows to the size of the
//!   request — the **average** rate still holds, and the burst is still the
//!   burst.
//!
//! The scope is **reported, not enforced** here: whether the limit is per session or
//! global decides how many buckets a caller keeps, and that is the caller's business.
//! This module answers *which* scope the settings ask for and nothing more.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use emuterra_session::Settings;

/// What the rate limit applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateScope {
    /// One bucket per session — `transfer.rate_limit_scope = "session"`.
    Session,
    /// One bucket shared by every session — `transfer.rate_limit_scope = "global"`.
    Global,
}

impl RateScope {
    /// The two names the schema's `allowed` list holds.
    pub const ALL: [RateScope; 2] = [RateScope::Session, RateScope::Global];

    /// The name this scope is stored under.
    pub fn name(self) -> &'static str {
        match self {
            RateScope::Session => "session",
            RateScope::Global => "global",
        }
    }

    /// Reads a scope out of its name. An unknown name is `None` — the caller
    /// then falls back to the schema's own default, and a name that is not in
    /// the schema's list is not a scope.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "session" => Some(RateScope::Session),
            "global" => Some(RateScope::Global),
            _ => None,
        }
    }
}

/// The three keys of the rate limit, in the units the limiter uses:
/// `transfer.rate_limit_bps`, `transfer.rate_limit_scope` and
/// `transfer.rate_limit_burst_kb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimit {
    /// `transfer.rate_limit_bps` — the ceiling in bytes per second; `0` is no
    /// limit.
    pub bytes_per_second: u64,
    /// `transfer.rate_limit_scope` — per session or shared.
    pub scope: RateScope,
    /// `transfer.rate_limit_burst_kb` — the burst, in bytes.
    pub burst_bytes: u64,
}

impl RateLimit {
    /// Reads the three keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default, so
    /// this module holds no second copy of a default that could drift away
    /// from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        let scope = RateScope::from_name(settings.str_or_default("transfer.rate_limit_scope"))
            .unwrap_or(RateScope::Session);
        Self {
            bytes_per_second: unsigned(settings.int_or_default("transfer.rate_limit_bps")),
            scope,
            burst_bytes: unsigned(settings.int_or_default("transfer.rate_limit_burst_kb")) * 1024,
        }
    }

    /// The bucket these settings describe.
    pub fn bucket(&self) -> TokenBucket {
        TokenBucket::new(self.bytes_per_second, self.burst_bytes)
    }
}

/// The state of a bucket.
#[derive(Debug)]
struct State {
    /// The bytes the bucket holds right now.
    tokens: f64,
    /// The time the bucket was last refilled.
    last: Option<Instant>,
    /// The bucket's capacity — the burst, grown to the largest request it was
    /// asked for (see the module doc).
    capacity: u64,
}

/// A bucket of tokens: at most `capacity` bytes, refilled at `rate` bytes a
/// second.
#[derive(Debug)]
pub struct TokenBucket {
    rate_bps: u64,
    capacity: u64,
    state: Mutex<State>,
}

impl TokenBucket {
    /// A bucket that refills at `rate_bps` bytes a second and holds at most
    /// `burst` bytes.
    ///
    /// A rate of **zero** means no limit: the bucket admits every byte at
    /// once, and `take` never answers with a wait.
    ///
    /// The bucket does **not** read the clock here: the first `take` is the
    /// one that sets the bucket's starting point, and the burst is available
    /// from that moment.
    pub fn new(rate_bps: u64, burst: u64) -> Self {
        Self {
            rate_bps,
            capacity: burst,
            state: Mutex::new(State {
                tokens: 0.0,
                last: None,
                capacity: burst,
            }),
        }
    }

    /// The rate of this bucket, in bytes per second. Zero means no limit.
    pub fn rate_bps(&self) -> u64 {
        self.rate_bps
    }

    /// The burst of this bucket, in bytes.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Whether this bucket limits anything at all.
    pub fn is_unlimited(&self) -> bool {
        self.rate_bps == 0
    }

    /// Takes `bytes` out of the bucket, or answers how long to wait.
    ///
    /// `Ok(())` means the bytes were taken. `Err(wait)` means the bucket did
    /// not hold them yet: the caller should wait **at least** `wait` and ask
    /// again — the answer is a lower bound, because the caller may be one of
    /// several asking at the same time.
    ///
    /// `now` is the time of the call; the bucket never reads the clock.
    pub fn take(&self, bytes: u64, now: Instant) -> Result<(), Duration> {
        if self.rate_bps == 0 {
            // No limit: every byte is admitted at once.
            return Ok(());
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A request larger than the burst grows the bucket's capacity: the
        // chunk is larger than the burst, and a bucket that refused it would
        // refuse every default-sized chunk.
        state.capacity = state.capacity.max(bytes);
        match state.last {
            None => {
                // The first call: the burst is available at once.
                state.tokens = self.capacity as f64;
                state.last = Some(now);
            }
            Some(last) => {
                if now > last {
                    let elapsed = now.duration_since(last).as_secs_f64();
                    let refill = elapsed * self.rate_bps as f64;
                    state.tokens = (state.tokens + refill).min(state.capacity as f64);
                    state.last = Some(now);
                }
            }
        }
        if state.tokens >= bytes as f64 {
            state.tokens -= bytes as f64;
            Ok(())
        } else {
            let missing = bytes as f64 - state.tokens;
            Err(Duration::from_secs_f64(missing / self.rate_bps as f64))
        }
    }

    /// The bytes the bucket holds at `now`, without taking any of them.
    pub fn available(&self, now: Instant) -> u64 {
        if self.rate_bps == 0 {
            return u64::MAX;
        }
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match state.last {
            None => state.capacity,
            Some(last) if now > last => {
                let elapsed = now.duration_since(last).as_secs_f64();
                let refill = elapsed * self.rate_bps as f64;
                (state.tokens + refill).min(state.capacity as f64) as u64
            }
            Some(_) => state.tokens as u64,
        }
    }
}

/// The **speed limit of the transfer queue** (`transfer.speed_limit_kib`): one
/// ceiling for every transfer that shares it, changeable while they run.
///
/// The queue's *Speed limit* menu sets it and the engine's runners read it
/// before each chunk: [`SpeedLimit::wait_for`] answers how long to hold the
/// next chunk back. `0` KiB/s is no limit. The burst is one second of the
/// rate, so a short file is not slowed and a long one is held to the rate.
#[derive(Debug)]
pub struct SpeedLimit {
    kib: std::sync::atomic::AtomicU64,
    bucket: Mutex<std::sync::Arc<TokenBucket>>,
}

impl SpeedLimit {
    /// A limit of `kib` KiB/s (`0` = unlimited).
    pub fn new(kib: u64) -> Self {
        Self {
            kib: std::sync::atomic::AtomicU64::new(kib),
            bucket: Mutex::new(std::sync::Arc::new(Self::bucket_for(kib))),
        }
    }

    fn bucket_for(kib: u64) -> TokenBucket {
        let rate = kib.saturating_mul(1024);
        TokenBucket::new(rate, rate)
    }

    /// The limit now, in KiB/s (`0` = unlimited).
    pub fn kib(&self) -> u64 {
        self.kib.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Changes the limit; the next chunk obeys it.
    pub fn set_kib(&self, kib: u64) {
        self.kib.store(kib, std::sync::atomic::Ordering::Relaxed);
        *self
            .bucket
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) =
            std::sync::Arc::new(Self::bucket_for(kib));
    }

    /// Takes `bytes` for the next chunk, or answers how long to wait first.
    pub fn wait_for(&self, bytes: u64, now: Instant) -> Option<Duration> {
        let bucket = std::sync::Arc::clone(
            &self
                .bucket
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        bucket.take(bytes, now).err()
    }
}

/// Reads an integer setting and answers it as an unsigned number.
fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod speed_limit_tests {
    use super::*;

    #[test]
    fn unlimited_never_waits() {
        let limit = SpeedLimit::new(0);
        assert_eq!(limit.wait_for(1 << 30, Instant::now()), None);
    }

    #[test]
    fn a_limit_holds_the_second_chunk_back_and_a_change_applies_at_once() {
        let limit = SpeedLimit::new(1024);
        let now = Instant::now();
        // The burst is one second of the rate: the first MiB goes.
        assert_eq!(limit.wait_for(1 << 20, now), None);
        let wait = limit.wait_for(1 << 20, now).expect("the bucket is empty");
        assert!(wait >= Duration::from_millis(900), "{wait:?}");
        limit.set_kib(0);
        assert_eq!(limit.kib(), 0);
        assert_eq!(limit.wait_for(1 << 20, now), None);
    }
}
