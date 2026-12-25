//! The stall watchdog: a test run that hangs must say **where** it waits.
//!
//! ## Why it is here
//!
//! The push gate's own bound is six minutes per test binary, and a binary that
//! hangs inside it says **nothing**: libtest prints a test's name together
//! with its result, so a test that has not finished has not printed its name
//! yet, and the log of a hung binary names the last test that *finished* and
//! not the one that waits. The push gate lost exactly that — the
//! `emuterra-tunnels` binary ran for the whole 600 s bound and its log held
//! nothing about the test that was stuck.
//!
//! ## What it does
//!
//! A test that waits takes a **watch**: [`watch`] registers the test — libtest
//! names the thread of a test after the test, and the thread's name is the one
//! thing that says *where* a stuck run waits — and a watchdog thread watches
//! the registry. When a test has been alive for longer than the bound the run
//! is **stuck**: the message names the test and how long it has been waiting,
//! and the process ends with a failure. A stuck run is a **failed** run with a
//! name in it, not a six-minute silence.
//!
//! ## The bound
//!
//! `EMUTERRA_TUNNEL_STALL_S` sets it, in seconds; `0` turns the watchdog off.
//! The default is 300 s: longer than any test of this crate needs, and short
//! enough that a stuck run fails long before the gate's own bound of 600 s.
//!
//! ## What it is not
//!
//! It is **not** a timeout of the code under test: every wait of the forward
//! has its own bound (the channel opens within `tunnels.connect_timeout_ms`,
//! the connect within the same). The watchdog is the last line — it is what
//! turns "the run is stuck" into "the run is stuck **there**", and it is what
//! keeps a stuck run from occupying a gate for six minutes.
//!
//! ## The crate's own rule
//!
//! The crate is **sans-IO**: the model and the state machine never spawn a
//! thread and never read the clock. This module is the one exception and it
//! is **not part of the product**: it is behind the `test-support` feature
//! (and `cfg(test)`), so it is in no closure that ships, and the module that
//! carries the rules — the model, the state machine, the codec — is untouched.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The bound the watchdog uses when the environment does not say.
///
/// It is 300 s because the **gate's** own bound is 600 s: the watchdog has to
/// fire long before the gate gives up, and long after the slowest test of
/// this crate (which is a couple of seconds).
pub const DEFAULT_BOUND: Duration = Duration::from_secs(300);

/// The environment variable that sets the bound, in seconds.
pub const BOUND_ENV: &str = "EMUTERRA_TUNNEL_STALL_S";

/// The exit code of a stuck run: the one `cargo test` uses for a failed test,
/// so the gate reads it as a failure and not as a crash.
pub const STUCK_EXIT_CODE: i32 = 101;

/// One live test.
#[derive(Clone, Debug)]
struct Live {
    /// The name of the test that is running.
    label: String,
    /// When it took its watch.
    since: Instant,
}

/// The tests that are alive right now.
fn registry() -> &'static Mutex<BTreeMap<u64, Live>> {
    static REGISTRY: OnceLock<Mutex<BTreeMap<u64, Live>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The number of the next watch.
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst)
}

/// The guard a test holds while it runs.
///
/// The guard is what takes the test **out** of the registry when the test
/// returns: a test that has finished is not a stuck test.
#[derive(Debug)]
pub struct Watch {
    id: u64,
}

impl Drop for Watch {
    fn drop(&mut self) {
        registry()
            .lock()
            .expect("the lock of the stall registry")
            .remove(&self.id);
    }
}

/// Takes the watch of the running test.
///
/// The label is the name of the **test**: libtest names the thread of a test
/// after the test, and the thread's name is the one thing that says *where* a
/// stuck run waits.
pub fn watch() -> Watch {
    let id = next_id();
    let label = std::thread::current()
        .name()
        .unwrap_or("an unnamed test")
        .to_string();
    registry()
        .lock()
        .expect("the lock of the stall registry")
        .insert(
            id,
            Live {
                label,
                since: Instant::now(),
            },
        );
    ensure_watchdog();
    Watch { id }
}

/// The bound the watchdog uses.
pub fn bound() -> Duration {
    match std::env::var(BOUND_ENV) {
        Ok(value) => match value.trim().parse::<u64>() {
            Ok(seconds) => Duration::from_secs(seconds),
            Err(_) => DEFAULT_BOUND,
        },
        Err(_) => DEFAULT_BOUND,
    }
}

/// The message the watchdog prints when the run is stuck.
///
/// It is a **pure** function of the registry and the clock, so the message is
/// proved without a stuck run: the test below builds a registry that has been
/// waiting too long and asks for the words.
///
/// An **empty** registry is a stuck run too: the binary is stuck and no test
/// is waiting, which is what a hang between two tests (or after the last one)
/// looks like from here.
fn stalled_message(
    live: &BTreeMap<u64, Live>,
    bound: Duration,
    now: Instant,
    since: Instant,
) -> Option<String> {
    let oldest = live.values().map(|entry| entry.since).min();
    let age = match oldest {
        Some(oldest) => now.saturating_duration_since(oldest),
        None => now.saturating_duration_since(since),
    };
    if age < bound {
        return None;
    }
    if live.is_empty() {
        return Some(format!(
            "the test run is stuck: no test is waiting — the binary itself is stuck. \
             The run has been going for {} s and the bound is {} s, so the run ends \
             here instead of hanging.",
            age.as_secs(),
            bound.as_secs()
        ));
    }
    let mut waiting: Vec<String> = live
        .values()
        .filter(|entry| now.saturating_duration_since(entry.since) >= bound)
        .map(|entry| {
            format!(
                "{} (waiting {} s)",
                entry.label,
                now.saturating_duration_since(entry.since).as_secs()
            )
        })
        .collect();
    waiting.sort();
    Some(format!(
        "the test run is stuck: {}. A test has been waiting for {} s and the bound \
         is {} s, so the run ends here instead of hanging.",
        waiting.join(", "),
        age.as_secs(),
        bound.as_secs()
    ))
}

/// Starts the watchdog thread, once per process.
fn ensure_watchdog() {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    static WATCHDOG: OnceLock<()> = OnceLock::new();
    let started = *STARTED.get_or_init(Instant::now);
    WATCHDOG.get_or_init(|| {
        let bound = bound();
        if bound.is_zero() {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("emuterra-tunnel-stall-watchdog".to_string())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let live = registry()
                        .lock()
                        .expect("the lock of the stall registry")
                        .clone();
                    if let Some(message) = stalled_message(&live, bound, Instant::now(), started) {
                        // The run ends **here**. A hang that only the gate's own
                        // six-minute bound notices is a run that says nothing
                        // about where it waits.
                        announce(&message);
                        std::process::exit(STUCK_EXIT_CODE);
                    }
                }
            });
        assert!(spawned.is_ok(), "the stall watchdog did not start");
    });
}

/// Writes the message out, on **both** streams, and flushes them.
///
/// The reason is the exit that follows: `std::process::exit` does not flush,
/// and on Windows the last thing the run says must not be the thing it loses.
/// The message goes to the standard error (where a harness looks for it) and
/// to the standard output (where the gate's log collects it).
fn announce(message: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
    drop(out);
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{message}");
    let _ = err.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A registry with one test that has been waiting `age`.
    fn waiting(age: Duration) -> BTreeMap<u64, Live> {
        let mut live = BTreeMap::new();
        live.insert(
            1,
            Live {
                label: "a_test_that_is_stuck".to_string(),
                since: Instant::now() - age,
            },
        );
        live
    }

    /// The moment the run started, for the messages that are about the run.
    fn started() -> Instant {
        Instant::now()
    }

    #[test]
    fn a_fresh_test_is_not_a_stuck_run() {
        let live = waiting(Duration::from_secs(1));
        assert!(
            stalled_message(&live, Duration::from_secs(120), Instant::now(), started()).is_none(),
            "a test that has just started is not a stuck run"
        );
    }

    #[test]
    fn a_test_that_waits_too_long_names_the_test() {
        let live = waiting(Duration::from_secs(300));
        let message = stalled_message(&live, Duration::from_secs(120), Instant::now(), started())
            .expect("a test that waited 300 s is a stuck run");
        assert!(
            message.contains("a_test_that_is_stuck"),
            "the message does not name the test: {message}"
        );
        assert!(
            message.contains("120"),
            "the message does not name the bound: {message}"
        );
    }

    #[test]
    fn a_binary_that_is_stuck_with_no_test_waiting_is_a_stuck_run() {
        let live = BTreeMap::new();
        let message = stalled_message(
            &live,
            Duration::from_secs(120),
            Instant::now(),
            Instant::now() - Duration::from_secs(300),
        )
        .expect("a binary that has been going for 300 s is a stuck run");
        assert!(
            message.contains("the binary itself is stuck"),
            "the message does not say what is stuck: {message}"
        );
    }

    #[test]
    fn an_empty_registry_is_never_a_stuck_run() {
        let live = BTreeMap::new();
        assert!(
            stalled_message(&live, Duration::from_secs(120), Instant::now(), started()).is_none(),
            "a run that has just started is not a stuck run"
        );
    }

    #[test]
    fn the_bound_is_the_documented_one() {
        // The environment is not set by the suite; the default is the one the
        // module documents.
        assert_eq!(
            bound(),
            DEFAULT_BOUND,
            "the bound is not the documented default"
        );
    }

    #[test]
    fn a_watch_names_the_test_that_took_it() {
        let watch = watch();
        let label = std::thread::current()
            .name()
            .unwrap_or("an unnamed test")
            .to_string();
        let live = registry()
            .lock()
            .expect("the lock of the stall registry")
            .clone();
        assert!(
            live.values().any(|entry| entry.label == label),
            "the watch is in the registry under the name of the test: {live:?}"
        );
        drop(watch);
        let live = registry()
            .lock()
            .expect("the lock of the stall registry")
            .clone();
        assert!(
            !live.values().any(|entry| entry.label == label),
            "a finished test is not a stuck test: {live:?}"
        );
    }
}
