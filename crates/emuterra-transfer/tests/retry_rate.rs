//! The retry policy and the rate limiter.
//!
//! The claims here are one test each:
//! `the_delay_doubles_and_is_capped`, `jitter_stays_inside_its_fraction`,
//! `attempts_beyond_the_limit_give_up`, `zero_attempts_means_no_retry`,
//! `a_rate_of_ten_mib_admits_ten_mib_per_second`, `the_burst_is_allowed_once`
//! and `rate_zero_is_unlimited` — plus the two readers of the settings.
//!
//! The **time is an argument** everywhere in this file: the bucket is handed
//! the time, so ten simulated seconds take a millisecond and the answer is the
//! same on every run.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::{RateLimit, RateScope, RetryPolicy, TokenBucket};

/// A mebibyte.
const MIB: u64 = 1024 * 1024;

/// A delay of `base * 2^attempt`, capped at `max_delay`.
///
/// The cap is the whole claim: without it the delay grows without bound and a
/// transfer that failed thirty times would wait for a week. The jitter is
/// **zero** here, because this test is about the doubling and a jitter would
/// hide it.
#[test]
fn the_delay_doubles_and_is_capped() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(1), 10, 0.0);
    assert_eq!(policy.delay(0, 0.0), Some(Duration::from_millis(100)));
    assert_eq!(policy.delay(1, 0.0), Some(Duration::from_millis(200)));
    assert_eq!(policy.delay(2, 0.0), Some(Duration::from_millis(400)));
    assert_eq!(policy.delay(3, 0.0), Some(Duration::from_millis(800)));
    assert_eq!(
        policy.delay(4, 0.0),
        Some(Duration::from_millis(1000)),
        "1600 ms is past the ceiling of 1000 ms, so the ceiling is the answer"
    );
    for attempt in 4..9 {
        assert_eq!(
            policy.delay(attempt, 0.0),
            Some(Duration::from_millis(1000)),
            "the ceiling holds for every later attempt too (attempt {attempt})"
        );
    }
    assert!(
        policy.delay(9, 0.0).is_none(),
        "and the tenth attempt is the last one the policy of ten allows"
    );
}

/// The jitter stays **inside its fraction**.
///
/// The two ends are the whole claim: `unit_random` of `0` gives the delay
/// minus the fraction and `1` gives it plus the fraction, and nothing in
/// between leaves the band.
#[test]
fn jitter_stays_inside_its_fraction() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 5, 0.2);
    let nominal = 100.0_f64;
    let low = policy.delay(0, 0.0).expect("a delay is due");
    let mid = policy.delay(0, 0.5).expect("a delay is due");
    let high = policy.delay(0, 1.0).expect("a delay is due");

    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    assert!(
        (ms(low) - nominal * 0.8).abs() < 0.001,
        "the low end is the nominal delay minus the fraction: {} ms",
        ms(low)
    );
    assert!(
        (ms(high) - nominal * 1.2).abs() < 0.001,
        "the high end is the nominal delay plus the fraction: {} ms",
        ms(high)
    );
    assert!(
        (ms(mid) - nominal).abs() < 0.001,
        "the middle of the band is the nominal delay: {} ms",
        ms(mid)
    );
    assert!(low <= mid && mid <= high, "the band is ordered");

    // The band is the fraction of the **nominal** delay, and the nominal
    // delay doubles: the second attempt's band is twice as wide.
    let low2 = policy.delay(1, 0.0).expect("a delay is due");
    let high2 = policy.delay(1, 1.0).expect("a delay is due");
    assert!(
        (ms(low2) - 200.0 * 0.8).abs() < 0.001,
        "the band follows the doubling: {} ms",
        ms(low2)
    );
    assert!(
        (ms(high2) - 200.0 * 1.2).abs() < 0.001,
        "and so does its upper end: {} ms",
        ms(high2)
    );

    // A jitter of zero changes nothing at all.
    let plain = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 5, 0.0);
    assert_eq!(plain.delay(2, 0.0), plain.delay(2, 1.0));
}

/// The attempts past the limit **give up**.
///
/// `max_attempts` is a **total**, not a number of retries: five attempts mean
/// five tries, and the delay asked for after the fifth failure is `None`,
/// because there is no sixth try to wait for.
#[test]
fn attempts_beyond_the_limit_give_up() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 5, 0.0);
    for attempt in 0..4 {
        assert!(
            policy.delay(attempt, 0.0).is_some(),
            "attempt {attempt} is inside the limit of five"
        );
        assert!(policy.may_retry(attempt));
    }
    assert!(
        policy.delay(4, 0.0).is_none(),
        "the fifth attempt was the last one the policy allows"
    );
    assert!(!policy.may_retry(4));
    assert!(
        policy.delay(5, 0.0).is_none(),
        "and past it there is nothing to wait for"
    );
}

/// **Zero** attempts means no retry at all.
///
/// Not "an unlimited number of attempts" and not "one attempt": the policy
/// allows no attempt, so there is nothing to wait for and nothing to try.
#[test]
fn zero_attempts_means_no_retry() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 0, 0.0);
    assert!(policy.delay(0, 0.0).is_none());
    assert!(policy.delay(1, 0.0).is_none());
    assert!(!policy.may_retry(0));
}

/// A rate of ten mebibytes a second admits **ten mebibytes a second**.
///
/// "A rate limit of 10 MiB/s → measured 9–11 MiB/s". Ten simulated seconds
/// are driven with a **fake clock** — real instants offset by a known amount
/// — so the whole test takes a millisecond and every run gives the same
/// number.
#[test]
fn a_rate_of_ten_mib_admits_ten_mib_per_second() {
    let rate = 10 * MIB;
    let bucket = TokenBucket::new(rate, MIB);
    let base = Instant::now();
    let tick = Duration::from_millis(100);
    let ticks_per_second: u32 = 10;

    let mut admitted = 0u64;
    let mut per_second = Vec::new();
    for second in 0..10u32 {
        let mut in_second = 0u64;
        for step in 0..ticks_per_second {
            let now = base + tick * (second * ticks_per_second + step);
            if bucket.take(MIB, now).is_ok() {
                in_second += MIB;
            }
        }
        per_second.push(in_second);
        admitted += in_second;
    }

    for (second, bytes) in per_second.iter().enumerate() {
        let mib = *bytes as f64 / MIB as f64;
        assert!(
            (9.0..=11.0).contains(&mib),
            "second {second} admitted {mib} MiB, and the bound is 9–11 MiB"
        );
    }
    let rate_mib = admitted as f64 / MIB as f64 / 10.0;
    assert!(
        (9.0..=11.0).contains(&rate_mib),
        "ten seconds admitted {rate_mib} MiB/s, and the bound is 9–11 MiB/s"
    );
}

/// The burst is allowed **once**.
///
/// The burst is the bucket's capacity: the bytes of the burst are there at the
/// first moment, and the next request has to wait for the bucket to refill.
#[test]
fn the_burst_is_allowed_once() {
    let burst = 128 * 1024;
    let bucket = TokenBucket::new(10 * MIB, burst);
    let base = Instant::now();

    assert!(
        bucket.take(burst, base).is_ok(),
        "the burst is available at once"
    );
    let second = bucket.take(burst, base);
    assert!(
        second.is_err(),
        "the bucket is empty now, so the second request has to wait"
    );
    let wait = second.expect_err("the second request has to wait");
    let expected = burst as f64 / (10 * MIB) as f64;
    assert!(
        (wait.as_secs_f64() - expected).abs() < 0.001,
        "the wait is the time the bucket needs to refill: {wait:?}"
    );

    // And the bucket has refilled after that wait.
    let later = base + wait;
    assert!(
        bucket.take(burst, later).is_ok(),
        "after the wait the bucket holds the burst again"
    );
}

/// A rate of **zero** is no limit at all.
///
/// The schema says so ("0 = no limit"), and a rate of zero must not be read as
/// "no bytes may move".
#[test]
fn rate_zero_is_unlimited() {
    let bucket = TokenBucket::new(0, 0);
    assert!(bucket.is_unlimited());
    let base = Instant::now();
    assert!(
        bucket.take(1024 * MIB, base).is_ok(),
        "a bucket with no limit admits everything"
    );
    assert!(
        bucket.take(1024 * MIB, base).is_ok(),
        "and it admits it again, at the same moment"
    );

    // The same, with a burst but no rate.
    let burst_only = TokenBucket::new(0, 128 * 1024);
    assert!(burst_only.take(1024 * MIB, base).is_ok());
}

/// The four `transfer.retry.*` keys are read **from the schema**.
#[test]
fn the_retry_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let policy = RetryPolicy::from_settings(&settings);

    // The schema's own defaults (`crates/emuterra-session/src/defaults/`):
    // 5 attempts, a 250 ms base, a 30 000 ms ceiling and a jitter of 0.2.
    assert_eq!(policy.max_attempts, 5);
    assert_eq!(policy.base, Duration::from_millis(250));
    assert_eq!(policy.max_delay, Duration::from_millis(30_000));
    assert!(
        (policy.jitter - 0.2).abs() < 0.0001,
        "the jitter is the schema's own: {}",
        policy.jitter
    );

    // The same, read from a file that changes two of them.
    let mut changed = Settings::default();
    changed
        .set("transfer.retry.max_attempts", "3")
        .expect("the key is in the schema");
    changed
        .set("transfer.retry.base_delay_ms", "100")
        .expect("the key is in the schema");
    let policy = RetryPolicy::from_settings(&changed);
    assert_eq!(policy.max_attempts, 3);
    assert_eq!(policy.base, Duration::from_millis(100));
    assert_eq!(
        policy.max_delay,
        Duration::from_millis(30_000),
        "the keys that were not changed keep the schema's own values"
    );
}

/// The three `transfer.rate_limit_*` keys are read **from the schema**.
#[test]
fn the_rate_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let limit = RateLimit::from_settings(&settings);

    // The schema's own defaults: no limit, per session, a 128 KiB burst.
    assert_eq!(limit.bytes_per_second, 0);
    assert_eq!(limit.scope, RateScope::Session);
    assert_eq!(limit.burst_bytes, 128 * 1024);

    // The same, read from a file that changes two of them.
    let mut changed = Settings::default();
    changed
        .set("transfer.rate_limit_bps", "1048576")
        .expect("the key is in the schema");
    changed
        .set("transfer.rate_limit_scope", "global")
        .expect("the key is in the schema");
    changed
        .set("transfer.rate_limit_burst_kb", "256")
        .expect("the key is in the schema");
    let limit = RateLimit::from_settings(&changed);
    assert_eq!(limit.bytes_per_second, 1024 * 1024);
    assert_eq!(limit.scope, RateScope::Global);
    assert_eq!(limit.burst_bytes, 256 * 1024);

    // The bucket the settings describe is the one the limiter uses.
    let bucket = limit.bucket();
    assert_eq!(bucket.rate_bps(), 1024 * 1024);
    assert_eq!(bucket.capacity(), 256 * 1024);
    assert!(!bucket.is_unlimited());
}

/// The scope's two names are the schema's two names.
#[test]
fn the_scope_names_are_the_schema_s_own() {
    assert_eq!(RateScope::ALL.len(), 2);
    assert_eq!(RateScope::Session.name(), "session");
    assert_eq!(RateScope::Global.name(), "global");
    assert_eq!(RateScope::from_name("session"), Some(RateScope::Session));
    assert_eq!(RateScope::from_name("global"), Some(RateScope::Global));
    assert_eq!(
        RateScope::from_name("everything"),
        None,
        "a name the schema does not hold is not a scope"
    );
}
