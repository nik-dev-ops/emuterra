//! The adaptive controller and the three levels of parallelism.
//!
//! The claims here are one test each:
//! `a_fast_link_escalates_and_holds`, `a_slow_link_stays_low`,
//! `errors_halve_the_flight`, `the_ceiling_is_never_exceeded`,
//! `disabled_means_fixed`, `auto_enables_l2_only_above_the_rtt_threshold`,
//! `auto_chunks_only_above_the_multiconn_size` and
//! `custom_uses_each_level_as_set` — plus the readers of the settings.
//!
//! **The time is an argument everywhere in this file**: the controller is
//! handed the time, so twenty simulated seconds take a millisecond and the
//! answer is the same on every run.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_transfer::{AdaptiveConfig, Controller, LevelSettings, Levels, Profile};

/// A mebibyte.
const MIB: u64 = 1024 * 1024;
/// A megabyte.
const MB: u64 = 1024 * 1024;

/// How long one tick of the simulation is.
const TICK: Duration = Duration::from_millis(100);

/// A controller with the given numbers, for the tests that do not read the
/// schema.
fn controller(
    enabled: bool,
    min_files: usize,
    max_files: usize,
    step_up: usize,
    interval_ms: u64,
) -> Controller {
    Controller::new(AdaptiveConfig {
        enabled,
        min_files,
        max_files,
        step_up,
        interval: Duration::from_millis(interval_ms),
        rtt_window: 32,
    })
}

/// A link that **ramps up** and **grows with the concurrency**, up to six
/// streams: a LAN in the design's own words ("copying 200 × 5 MiB files on a
/// 1 Gbit LAN escalates from 2 to 6 streams").
///
/// The ramp is the slow start every link has.
fn fast_link(elapsed_seconds: f64, inflight: usize) -> f64 {
    let streams = inflight.min(6) as f64;
    let per_stream = (elapsed_seconds / 2.0).min(1.0) * 1_000_000.0;
    streams * per_stream
}

/// A link that does **not** grow with the concurrency: a 20 Mbit VPN, which
/// the design says "stays at 2 and does not choke the connection".
fn slow_link(_elapsed_seconds: f64, _inflight: usize) -> f64 {
    2_500_000.0
}

/// Drives the controller over simulated seconds and returns the flight after
/// every decision, together with the moment it was decided.
fn run(
    controller: &mut Controller,
    link: fn(f64, usize) -> f64,
    seconds: u64,
) -> Vec<(Duration, usize)> {
    let base = Instant::now();
    let mut history = Vec::new();
    for step in 0..(seconds * 10) {
        let now = base + TICK * (step as u32);
        let elapsed = step as f64 * 0.1;
        let bytes = (link(elapsed, controller.inflight()) * 0.1).round() as u64;
        controller.sample(bytes, Duration::from_millis(50), 0, now);
        if (step + 1) % 10 == 0 {
            let flight = controller.decide(now + TICK);
            history.push((Duration::from_millis((step + 1) * 100), flight));
        }
    }
    history
}

/// A fast link **escalates and holds**: the flight grows to the ceiling
/// within ten simulated seconds and stays there.
#[test]
fn a_fast_link_escalates_and_holds() {
    let mut controller = controller(true, 2, 6, 1, 1000);
    let history = run(&mut controller, fast_link, 20);

    let reached = history.iter().find(|(_, flight)| *flight == 6);
    let reached = reached.expect("the flight reaches the ceiling of six");
    assert!(
        reached.0 <= Duration::from_secs(10),
        "the ceiling is reached in {:?}, and the claim is ten seconds",
        reached.0
    );

    // And it **holds**: every decision after that keeps the flight at six.
    let after: Vec<usize> = history
        .iter()
        .filter(|(when, _)| *when > reached.0)
        .map(|(_, flight)| *flight)
        .collect();
    assert!(
        after.iter().all(|flight| *flight == 6),
        "the flight holds at the ceiling: {after:?}"
    );
}

/// A slow link **stays low**: the flight never leaves the minimum.
///
/// "On a 20 Mbit VPN it stays at 2 and does not choke the connection". A
/// link that does not grow with the concurrency gives the controller
/// nothing to escalate on, and the plateau arm takes the flight back down
/// to the floor — where it stays.
#[test]
fn a_slow_link_stays_low() {
    let mut controller = controller(true, 2, 6, 1, 1000);
    let history = run(&mut controller, slow_link, 20);

    assert!(
        history.iter().all(|(_, flight)| *flight <= 2),
        "the flight never goes above the minimum of two: {history:?}"
    );
    assert_eq!(
        history.last().map(|(_, flight)| *flight),
        Some(2),
        "and it is still at two at the end"
    );
}

/// An **error halves the flight**.
///
/// "latency_rising or errors > 0 → inflight = max(min, inflight * 0.5)". The
/// errors are checked **first** here, so an error on a link whose throughput
/// is still rising is still answered with a decrease — an error means the
/// last increase was not useful.
#[test]
fn errors_halve_the_flight() {
    let mut controller = controller(true, 1, 8, 1, 1000);
    let history = run(&mut controller, fast_link, 4);

    let before = history
        .last()
        .map(|(_, flight)| *flight)
        .expect("the controller decided something");
    assert_eq!(before, 4, "the flight grew to four before the error");

    // One error, and the flight is halved.
    let now = Instant::now() + Duration::from_secs(10);
    controller.sample(1_000_000, Duration::from_millis(50), 1, now);
    let after = controller.decide(now);
    assert_eq!(after, 2, "an error halves the flight: {before} → {after}");
}

/// The **ceiling is never exceeded**, whatever the samples say.
#[test]
fn the_ceiling_is_never_exceeded() {
    let mut controller = controller(true, 1, 4, 16, 1000);
    let history = run(&mut controller, fast_link, 20);

    assert!(
        history.iter().all(|(_, flight)| *flight <= 4),
        "the flight never passes the ceiling of four: {history:?}"
    );
    assert!(
        history.iter().any(|(_, flight)| *flight == 4),
        "and it does reach it: {history:?}"
    );
}

/// A **disabled** controller is a fixed number.
///
/// "The controller can be disabled (`transfer.adaptive.enabled = false`) → a
/// fixed number from `transfer.max_files`". Fixed means the same number
/// whatever the link does.
#[test]
fn disabled_means_fixed() {
    let mut controller = controller(false, 1, 4, 1, 1000);
    let base = Instant::now();

    assert_eq!(controller.inflight(), 4, "the fixed number is the ceiling");
    for step in 0..20u32 {
        let now = base + TICK * step;
        controller.sample(1_000_000, Duration::from_millis(50), 0, now);
    }
    assert_eq!(controller.decide(base + Duration::from_secs(1)), 4);
    assert_eq!(controller.inflight(), 4);
}

/// In `auto`, **L2 is on only above the RTT threshold**.
///
/// "L2 is enabled when the RTT > `transfer.auto.rtt_threshold_ms` (default
/// 25 ms)". A link that answers in 10 ms is not latency-bound, and a second
/// channel would buy nothing.
#[test]
fn auto_enables_l2_only_above_the_rtt_threshold() {
    let mut settings = Settings::default();
    settings
        .set("transfer.max_channels", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.auto.rtt_threshold_ms", "25")
        .expect("the key is in the schema");
    let cfg = LevelSettings::from_settings(&settings);

    let fast = Levels::choose(Profile::Auto, Duration::from_millis(10), MIB, &cfg);
    assert_eq!(fast.channels, 1, "a fast link needs no second channel");
    assert_eq!(
        fast.pipeline_depth, 32,
        "L1 is always on, at the schema's default"
    );

    let slow = Levels::choose(Profile::Auto, Duration::from_millis(100), MIB, &cfg);
    assert_eq!(slow.channels, 8, "a slow link gets the channels");

    // The threshold itself is **not** above it.
    let exact = Levels::choose(Profile::Auto, Duration::from_millis(25), MIB, &cfg);
    assert_eq!(exact.channels, 1, "the threshold is not above itself");
}

/// In `auto`, the **chunk parallelism and L3 are on only above the size
/// threshold** — and L3 only when a second transport is allowed.
#[test]
fn auto_chunks_only_above_the_multiconn_size() {
    let mut settings = Settings::default();
    settings
        .set("transfer.max_chunks_per_file", "4")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_ssh_connections", "2")
        .expect("the key is in the schema");
    settings
        .set("transfer.auto.multiconn_file_mb", "64")
        .expect("the key is in the schema");
    let cfg = LevelSettings::from_settings(&settings);

    let small = Levels::choose(Profile::Auto, Duration::from_millis(100), MIB, &cfg);
    assert_eq!(small.chunks_per_file, 1, "a small file is one chunk");
    assert_eq!(small.connections, 1, "and one transport");

    let large = Levels::choose(Profile::Auto, Duration::from_millis(100), 100 * MB, &cfg);
    assert_eq!(large.chunks_per_file, 4, "a large file is chunked");
    assert_eq!(large.connections, 2, "and it may use the second transport");

    // With one transport allowed, the big file still gets its chunks — the
    // chunking happens **inside** the connection — but there is no second
    // transport.
    let mut one = settings.clone();
    one.set("transfer.max_ssh_connections", "1")
        .expect("the key is in the schema");
    let cfg = LevelSettings::from_settings(&one);
    let large = Levels::choose(Profile::Auto, Duration::from_millis(100), 100 * MB, &cfg);
    assert_eq!(large.connections, 1, "one transport is one transport");
    assert_eq!(large.chunks_per_file, 4, "the chunking is inside it");
}

/// In `custom`, **every level is used as it is set**.
///
/// The operator has said what they want; the measurements are ignored.
#[test]
fn custom_uses_each_level_as_set() {
    let mut settings = Settings::default();
    settings
        .set("transfer.profile", "custom")
        .expect("the key is in the schema");
    settings
        .set("transfer.pipeline_depth", "6")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_channels", "5")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_ssh_connections", "3")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_chunks_per_file", "2")
        .expect("the key is in the schema");
    let cfg = LevelSettings::from_settings(&settings);
    assert_eq!(cfg.profile, Profile::Custom);

    // A fast link and a small file: the levels are the ones that are set.
    let levels = Levels::choose(Profile::Custom, Duration::from_millis(1), 1024, &cfg);
    assert_eq!(levels.pipeline_depth, 6);
    assert_eq!(levels.channels, 5);
    assert_eq!(levels.connections, 3);
    assert_eq!(levels.chunks_per_file, 2);

    // And a slow link with a large file gives the same answer.
    let other = Levels::choose(Profile::Custom, Duration::from_millis(500), 100 * MB, &cfg);
    assert_eq!(other, levels, "the measurements change nothing in custom");
}

/// The profile's names are the schema's two names.
#[test]
fn the_profile_names_are_the_schema_s_own() {
    assert_eq!(Profile::ALL.len(), 2);
    assert_eq!(Profile::Auto.name(), "auto");
    assert_eq!(Profile::Custom.name(), "custom");
    assert_eq!(Profile::from_name("auto"), Some(Profile::Auto));
    assert_eq!(Profile::from_name("custom"), Some(Profile::Custom));
    assert_eq!(
        Profile::from_name("fast"),
        None,
        "a name the schema does not hold is not a profile"
    );
}

/// The **six** keys of the controller are read **from the schema**.
#[test]
fn the_controller_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let cfg = AdaptiveConfig::from_settings(&settings);

    // The schema's own defaults (`crates/emuterra-session/src/defaults/`).
    assert!(cfg.enabled);
    assert_eq!(
        cfg.min_files, 3,
        "the floor is `transfer.parallel_files`: the queue starts with three \
         files in flight"
    );
    assert_eq!(cfg.max_files, 4, "the ceiling is `transfer.max_files`");
    assert_eq!(cfg.step_up, 1);
    assert_eq!(cfg.interval, Duration::from_millis(2000));
    assert_eq!(cfg.rtt_window, 32);

    // The same, read from a file that changes two of them.
    let mut changed = Settings::default();
    changed
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    changed
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");
    let cfg = AdaptiveConfig::from_settings(&changed);
    assert!(!cfg.enabled);
    assert_eq!(cfg.max_files, 8);
}

/// The **seven** keys of the levels are read **from the schema**.
#[test]
fn the_level_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let cfg = LevelSettings::from_settings(&settings);

    assert_eq!(cfg.profile, Profile::Auto);
    assert_eq!(cfg.pipeline_depth, 32);
    assert_eq!(cfg.max_channels, 8);
    assert_eq!(cfg.max_ssh_connections, 2);
    assert_eq!(cfg.max_chunks_per_file, 1);
    assert_eq!(cfg.rtt_threshold, Duration::from_millis(25));
    assert_eq!(cfg.multiconn_file_bytes, 64 * MB);
}

/// The **floor** of the flight is the queue's own number.
///
/// `transfer.parallel_files` is the number of files the queue moves at the
/// same time: the flight **starts** there and may not go below it, and the
/// controller may only grow it (up to `transfer.max_files`) or take it back
/// to it.
#[test]
fn the_floor_is_the_parallel_files_number() {
    let mut settings = Settings::default();
    settings
        .set("transfer.parallel_files", "3")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", "8")
        .expect("the key is in the schema");

    let cfg = AdaptiveConfig::from_settings(&settings);
    assert_eq!(cfg.min_files, 3, "the floor is the queue's number");

    let controller = Controller::new(cfg);
    assert_eq!(
        controller.inflight(),
        3,
        "and the flight starts there: the files the person asked to be moved \
         at the same time are the files that are moved at the same time"
    );
}

/// The floor is **bounded by the ceiling**.
///
/// A queue that promised more files than the ceiling allows would be a queue
/// that breaks its own rule: the ceiling wins.
#[test]
fn the_floor_never_goes_above_the_ceiling() {
    let mut settings = Settings::default();
    settings
        .set("transfer.parallel_files", "8")
        .expect("the key is in the schema");
    settings
        .set("transfer.max_files", "2")
        .expect("the key is in the schema");

    let cfg = AdaptiveConfig::from_settings(&settings);
    assert_eq!(cfg.min_files, 2, "the ceiling wins");
    assert_eq!(cfg.max_files, 2);
}
