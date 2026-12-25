//! The retry, the budget and the timeout — as tests.
//!
//! - the backoff **doubles** and is **capped**;
//! - a `429` and a `5xx` are **retried**, and every other `4xx` is **not**;
//!   answer beats the policy's arithmetic;
//! - the account counts the **tokens**, the **calls** and the **cost**, and a
//!   call over the budget is **refused with the reason**;
//! - the numbers come from the **schema** and from nowhere else, and a key
//!   that is absent falls back to the schema's own default.
//!
//! The **time and the randomness are arguments** everywhere: the policy is
//! handed the jitter's draw and never reads a clock, so every number in this
//! file is exact.

use std::time::Duration;

use emuterra_ai::{
    is_retryable_status, AiSettings, Budget, BudgetLimits, Decision, RetryPolicy, Timeout,
};
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

/// A policy with **no jitter**, so the doubling is visible.
fn plain_policy() -> RetryPolicy {
    RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(1), 5, 0.0)
}

/// A policy with **ten attempts**, so the doubling is visible for every one
/// of them — the ceiling is reached before the attempts run out.
fn doubling_policy() -> RetryPolicy {
    RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(1), 10, 0.0)
}

/// The delay **doubles** and is **capped**.
///
/// The cap is the whole claim: without it the delay grows without bound and a
/// call that failed thirty times would wait for a week. The jitter is
/// **zero** here, because this test is about the doubling and a jitter would
/// hide it.
#[test]
fn the_delay_doubles_and_is_capped() {
    let policy = doubling_policy();
    assert_eq!(policy.delay(0, 0.0), Some(Duration::from_millis(100)));
    assert_eq!(policy.delay(1, 0.0), Some(Duration::from_millis(200)));
    assert_eq!(policy.delay(2, 0.0), Some(Duration::from_millis(400)));
    assert_eq!(policy.delay(3, 0.0), Some(Duration::from_millis(800)));
    assert_eq!(
        policy.delay(4, 0.0),
        Some(Duration::from_secs(1)),
        "1600 ms is past the ceiling of 1000 ms, so the ceiling is the answer"
    );
    for attempt in 4..9 {
        assert_eq!(
            policy.delay(attempt, 0.0),
            Some(Duration::from_secs(1)),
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
fn the_jitter_stays_inside_its_fraction() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 5, 0.2);
    let low = policy.delay(0, 0.0).expect("a delay");
    let high = policy.delay(0, 1.0).expect("a delay");
    assert_eq!(low, Duration::from_millis(80), "100 ms less 20 %");
    assert_eq!(high, Duration::from_millis(120), "100 ms plus 20 %");
    for r in [0.1, 0.25, 0.5, 0.75, 0.9] {
        let delay = policy.delay(0, r).expect("a delay");
        assert!(
            delay >= low && delay <= high,
            "the delay {delay:?} at r={r} is outside the band {low:?}..{high:?}"
        );
    }
    // A draw outside the band is clamped, so a caller that drew a number it
    // should not have cannot push the delay past the ceiling.
    let clamped = policy.delay(0, 5.0).expect("a delay");
    assert_eq!(clamped, high, "a draw above 1 is the draw of 1");
}

/// A `429` is **retried**.
///
/// It is the exception inside the `4xx`: a rate limit is a temporary
/// condition, and every other client error is a permanent one.
#[test]
fn a_429_is_retried() {
    let policy = plain_policy();
    assert!(is_retryable_status(429));
    assert_eq!(
        policy.decide(0, 429, None, 0.0),
        Decision::Retry {
            after: Duration::from_millis(100)
        }
    );
}

/// A `5xx` is retried as well — the server failed, not the request.
#[test]
fn a_5xx_is_retried() {
    let policy = plain_policy();
    for status in [500, 502, 503, 599] {
        assert!(is_retryable_status(status), "{status} is a server error");
        assert!(
            matches!(policy.decide(0, status, None, 0.0), Decision::Retry { .. }),
            "{status} is retried"
        );
    }
}

/// A `4xx` other than a `429` is **not** retried.
///
/// A `4xx` has to end the call, because a program that keeps
/// asking a server that has already refused is a program that hangs.
#[test]
fn a_4xx_is_not_retried() {
    let policy = plain_policy();
    for status in [400, 401, 403, 404, 409, 422] {
        assert!(
            !is_retryable_status(status),
            "{status} is a client error and is not retried"
        );
        assert_eq!(
            policy.decide(0, status, None, 0.0),
            Decision::GiveUp,
            "{status} ends the call"
        );
    }
}

/// The server's own `Retry-After` is **respected**.
///
/// The server knows its own rate limit, and its answer beats the policy's
/// arithmetic: the wait is the server's three seconds and not the backoff's
/// hundred milliseconds.
#[test]
fn a_retry_after_is_respected() {
    let policy = RetryPolicy::new(Duration::from_millis(100), Duration::from_secs(10), 5, 0.0);
    assert_eq!(
        policy.decide(0, 429, Some(Duration::from_secs(3)), 0.0),
        Decision::Retry {
            after: Duration::from_secs(3)
        },
        "the server's answer is the wait"
    );
}

/// … and it is still **bounded** by the ceiling.
///
/// A server that asks for an hour must not be able to hang the program for an
/// hour: the ceiling is a bound on the wait and not on the arithmetic.
#[test]
fn a_retry_after_is_bounded_by_the_ceiling() {
    let policy = plain_policy();
    assert_eq!(
        policy.decide(0, 429, Some(Duration::from_secs(3600)), 0.0),
        Decision::Retry {
            after: Duration::from_secs(1)
        },
        "the ceiling of 1000 ms bounds the wait"
    );
}

/// The policy gives up when the attempts are spent.
#[test]
fn the_policy_gives_up_when_the_attempts_are_spent() {
    let policy = plain_policy();
    // Five attempts: 0, 1, 2, 3 are followed by another one.
    for attempt in 0..4 {
        assert!(
            policy.may_retry(attempt),
            "attempt {attempt} is followed by another one"
        );
    }
    assert!(!policy.may_retry(4), "the fifth attempt is the last one");
    assert_eq!(
        policy.decide(4, 503, None, 0.0),
        Decision::GiveUp,
        "a retriable status on the last attempt still ends the call"
    );
}

/// The **numbers come from the schema** — and the schema is the only place a
/// default lives.
///
/// `ai.max_retries` counts **repetitions**, so the total of attempts is one
/// more than it; that mapping is made once, here, and it is visible.
#[test]
fn the_policy_is_read_from_the_schema() {
    let settings = Settings::default();
    let policy = RetryPolicy::from_settings(&settings);

    assert_eq!(
        policy.base,
        Duration::from_millis(spec_uint("ai.retry.base_delay_ms")),
        "the base delay is the schema's own"
    );
    assert_eq!(
        policy.max_delay,
        Duration::from_millis(spec_uint("ai.retry.max_delay_ms")),
        "the ceiling is the schema's own"
    );
    assert_eq!(
        policy.jitter,
        f64::from(spec_num("ai.retry.jitter")),
        "the jitter is the schema's own"
    );
    assert_eq!(
        policy.max_attempts as i64,
        spec_int("ai.max_retries") + 1,
        "the schema counts repetitions and the policy counts attempts"
    );

    // And a value that is **not** the default is read as it is written.
    let mut changed = Settings::default();
    changed.set("ai.max_retries", "7").unwrap();
    changed.set("ai.retry.base_delay_ms", "900").unwrap();
    changed.set("ai.retry.max_delay_ms", "4500").unwrap();
    changed.set("ai.retry.jitter", "0.5").unwrap();

    let policy = RetryPolicy::from_settings(&changed);
    assert_eq!(policy.max_attempts, 8);
    assert_eq!(policy.base, Duration::from_millis(900));
    assert_eq!(policy.max_delay, Duration::from_millis(4500));
    assert_eq!(policy.jitter, 0.5);
}

/// The **timeout** is `ai.request_timeout_ms`, and it is the bound of **one
/// attempt**.
#[test]
fn the_timeout_is_read_from_the_schema() {
    let settings = Settings::default();
    let timeout = Timeout::from_settings(&settings);

    assert_eq!(
        timeout.after,
        Duration::from_millis(spec_uint("ai.request_timeout_ms")),
        "the timeout is the schema's own"
    );
    assert!(
        !timeout.expired(Duration::from_millis(1)),
        "an attempt that took a millisecond is inside the timeout"
    );
    assert!(
        !timeout.expired(timeout.after),
        "an attempt that took exactly the timeout is still inside it"
    );
    assert!(
        timeout.expired(timeout.after + Duration::from_millis(1)),
        "an attempt that took a millisecond more is over it"
    );

    let mut changed = Settings::default();
    changed.set("ai.request_timeout_ms", "5000").unwrap();
    assert_eq!(
        Timeout::from_settings(&changed).after,
        Duration::from_millis(5000)
    );
}

/// The **limits** are the three `ai.budget.*` keys, read out of the schema.
#[test]
fn the_limits_are_read_from_the_schema() {
    let settings = Settings::default();
    let ai = AiSettings::from_settings(&settings);

    assert_eq!(ai.budget.max_tokens, spec_int("ai.budget.max_tokens"));
    assert_eq!(
        ai.budget.max_calls_per_session,
        spec_int("ai.budget.max_calls_per_session")
    );
    assert_eq!(
        ai.budget.max_cost_per_session_usd,
        spec_num("ai.budget.max_cost_per_session_usd")
    );

    let mut changed = Settings::default();
    changed.set("ai.budget.max_tokens", "111").unwrap();
    changed
        .set("ai.budget.max_calls_per_session", "12")
        .unwrap();
    changed
        .set("ai.budget.max_cost_per_session_usd", "2.5")
        .unwrap();
    let ai = AiSettings::from_settings(&changed);
    assert_eq!(ai.budget.max_tokens, 111);
    assert_eq!(ai.budget.max_calls_per_session, 12);
    assert_eq!(ai.budget.max_cost_per_session_usd, 2.5);
}

/// The account counts the **tokens**.
#[test]
fn the_budget_counts_the_tokens() {
    let mut budget = Budget::new(limits(1000, 10, 10.0));
    budget.take(100, 0.0).expect("inside the budget");
    budget.take(250, 0.0).expect("inside the budget");
    assert_eq!(budget.tokens, 350, "the tokens of two calls are counted");
}

/// The account counts the **calls** — and a call is a call even when it
/// spends nothing.
#[test]
fn the_budget_counts_the_calls() {
    let mut budget = Budget::new(limits(1000, 10, 10.0));
    budget.take(0, 0.0).expect("inside the budget");
    budget.take(0, 0.0).expect("inside the budget");
    budget.take(0, 0.0).expect("inside the budget");
    assert_eq!(budget.calls, 3, "three calls were made");
}

/// The account counts the **cost**.
#[test]
fn the_budget_counts_the_cost() {
    let mut budget = Budget::new(limits(1000, 10, 10.0));
    budget.take(10, 0.25).expect("inside the budget");
    budget.take(20, 0.5).expect("inside the budget");
    assert!(
        (budget.cost - 0.75).abs() < 1e-6,
        "the cost of two calls is counted: {}",
        budget.cost
    );
}

/// A call over the budget is **refused with the reason**.
///
/// The refusal names **which** limit was passed and by how much — the three
/// numbers a person needs to decide whether to raise the limit or to stop —
/// and the refused call is **not** recorded, because it was not made.
#[test]
fn a_call_over_the_budget_is_refused_with_the_reason() {
    let mut budget = Budget::new(limits(1000, 10, 1.0));
    budget.take(900, 0.0).expect("inside the budget");

    let error = budget.take(200, 0.0).expect_err("the tokens are over");
    let reason = error.reason.clone();
    assert!(
        reason.contains("AI budget exceeded"),
        "the reason says what happened: {reason}"
    );
    assert!(
        reason.contains("tokens"),
        "the reason names the limit: {reason}"
    );
    assert!(
        reason.contains("1100") && reason.contains("1000"),
        "the reason names both numbers: {reason}"
    );
    assert_eq!(
        budget.tokens, 900,
        "a refused call is not recorded: it was not made"
    );
    assert_eq!(budget.calls, 1, "and it is not a call either");

    // The **calls** limit is refused with its own reason.
    let mut budget = Budget::new(limits(1000, 1, 1.0));
    budget.take(1, 0.0).expect("inside the budget");
    let error = budget.take(1, 0.0).expect_err("the calls are over");
    assert!(
        error.reason.contains("calls"),
        "the reason names the limit: {}",
        error.reason
    );

    // And the **cost** limit is refused with its own reason.
    let mut budget = Budget::new(limits(1000, 10, 1.0));
    budget.take(1, 0.75).expect("inside the budget");
    let error = budget.take(1, 0.5).expect_err("the cost is over");
    assert!(
        error.reason.contains("cost"),
        "the reason names the limit: {}",
        error.reason
    );
    assert!(
        (budget.cost - 0.75).abs() < 1e-6,
        "a refused call is not recorded: {}",
        budget.cost
    );
}

/// The account's **limits** are the ones it was made with.
#[test]
fn the_account_knows_its_limits() {
    let limits = limits(1000, 10, 2.5);
    let budget = Budget::new(limits);
    assert_eq!(budget.limits().max_tokens, 1000);
    assert_eq!(budget.limits().max_calls_per_session, 10);
    assert_eq!(budget.limits().max_cost_per_session_usd, 2.5);
}

/// The schema's own default of a key, as a string.
fn spec_default(key: &str) -> String {
    defaults::spec_for(key)
        .unwrap_or_else(|| panic!("the schema has the key {key}"))
        .default
        .to_string()
}

/// The schema's own default of an **integer** key.
fn spec_int(key: &str) -> i64 {
    spec_default(key).parse().unwrap_or_else(|_| {
        panic!(
            "the schema's default of {key} is an integer: {}",
            spec_default(key)
        )
    })
}

/// The schema's own default of an **integer** key, as an unsigned number.
fn spec_uint(key: &str) -> u64 {
    u64::try_from(spec_int(key)).unwrap_or_else(|_| panic!("{key} is not a positive number"))
}

/// The schema's own default of a **float** key.
fn spec_num(key: &str) -> f32 {
    spec_default(key).parse().unwrap_or_else(|_| {
        panic!(
            "the schema's default of {key} is a number: {}",
            spec_default(key)
        )
    })
}

/// The limits of a test's account.
fn limits(max_tokens: i64, max_calls: i64, max_cost: f32) -> BudgetLimits {
    BudgetLimits {
        max_tokens,
        max_calls_per_session: max_calls,
        max_cost_per_session_usd: max_cost,
    }
}
