//! The adaptive concurrency controller.
//!
//! The controller decides **how many files are in flight**. It is fed two things — a sample of what
//! the link did, and the time — and it answers a number. The time is an **argument**, so a test can
//! drive twenty simulated seconds in a millisecond and get the same answer every run.
//!
//! ```text
//! if throughput_rising and latency_stable:  inflight += step_up      # additive increase
//! elif throughput_plateaued:                 inflight = max(min, inflight * 0.75)
//! elif latency_rising or errors > 0:         inflight = max(min, inflight * 0.5)  # multiplicative decrease
//! ```
//!
//! Five decisions are in here, and each of them is an argument rather than a
//! preference.
//!
//! * The arms are the same four numbers; only the order is different, and the order is the safety.
//! * **The rise is measured against the EWMA of the earlier samples**, not against a fixed band. A
//!   band would be a number of ours with no place in the schema, and the EWMA already is one: a
//!   sample that is higher than the average of the ones before it is a rise, and the window is
//!   `transfer.adaptive.rtt_window`.
//! * The two **safety** arms (errors, latency) still shrink it at the ceiling.
//! * **The EWMA is folded at the decision, not at the sample.** The comparison
//!   the rule needs is "this sample against the average of the earlier ones",
//!   and folding at the decision is what keeps the earlier average earlier.
//!
//! The controller keeps **both** figures, and says which is which: the **total** throughput is what
//! the decision is about (the question is whether *another* stream would add bytes, and the total
//! answers that and the per-channel figure cannot), and the **per-channel** figure is what the
//! window reports, because it is the one that says how well one stream is doing.

use std::time::{Duration, Instant};

use emuterra_session::Settings;

/// The controller's configuration — the six numbers of the design.
///
/// Every one of them comes from the schema and from nowhere else:
/// `transfer.adaptive.enabled`, `transfer.adaptive.min_files`,
/// `transfer.adaptive.step_up`, `transfer.adaptive.interval_ms`,
/// `transfer.adaptive.rtt_window` and the hard ceiling
/// `transfer.max_files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveConfig {
    /// `transfer.adaptive.enabled` — `false` means the flight is a fixed
    /// number and the controller decides nothing.
    pub enabled: bool,
    /// `transfer.adaptive.min_files` — the lower bound of the flight.
    ///
    /// The bound is **not** below `transfer.parallel_files`: the queue keeps
    /// that many files in flight from the start, and the controller may
    /// only go above it (up to `transfer.max_files`) or back down to it.
    pub min_files: usize,
    /// `transfer.max_files` — the **hard ceiling**: the controller never
    /// answers a number above it, whatever the samples say.
    pub max_files: usize,
    /// `transfer.adaptive.step_up` — the additive increase.
    pub step_up: usize,
    /// `transfer.adaptive.interval_ms` — how often a decision is made.
    pub interval: Duration,
    /// `transfer.adaptive.rtt_window` — the window of the two averages.
    pub rtt_window: usize,
}

impl AdaptiveConfig {
    /// Reads the six keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`, `Settings::bool_or_default`), so this
    /// module holds no second copy of a default that could drift away from
    /// the schema's.
    ///
    /// ## The floor is `transfer.parallel_files`
    ///
    /// The queue's own number is the **floor** of the flight and the number
    /// the flight **starts** at: the files the person asked to be moved at
    /// the same time are the files that are moved at the same time, and the
    /// controller may grow the flight on a good link (`transfer.max_files`)
    /// or take it back to the floor on a bad one.
    pub fn from_settings(settings: &Settings) -> Self {
        let max_files = unsigned(settings.int_or_default("transfer.max_files")).max(1);
        let parallel = unsigned(settings.int_or_default("transfer.parallel_files")).max(1);
        let min_files = unsigned(settings.int_or_default("transfer.adaptive.min_files"))
            .max(1)
            .max(parallel)
            .min(max_files);
        Self {
            enabled: settings.bool_or_default("transfer.adaptive.enabled"),
            min_files,
            max_files,
            step_up: unsigned(settings.int_or_default("transfer.adaptive.step_up")),
            interval: Duration::from_millis(unsigned(
                settings.int_or_default("transfer.adaptive.interval_ms"),
            ) as u64),
            rtt_window: unsigned(settings.int_or_default("transfer.adaptive.rtt_window")).max(1),
        }
    }
}

/// One measurement of the link.
#[derive(Debug, Clone, Copy)]
struct Sample {
    /// The throughput of the interval, in bytes per second.
    throughput_bps: f64,
    /// The round-trip time of the interval, in milliseconds.
    rtt_ms: f64,
}

/// The adaptive concurrency controller of the design.
#[derive(Debug)]
pub struct Controller {
    cfg: AdaptiveConfig,
    /// The number of files in flight.
    inflight: usize,
    /// The time of the last sample — the start of the interval the next
    /// sample measures.
    last_sample_at: Option<Instant>,
    /// The last measurement.
    last_sample: Option<Sample>,
    /// The average of the throughput of the samples **before** the last one.
    ewma_throughput: Option<f64>,
    /// The average of the RTT of the samples **before** the last one.
    ewma_rtt: Option<f64>,
    /// The errors seen since the last decision.
    pending_errors: u32,
    /// The time of the last decision.
    last_decision_at: Option<Instant>,
}

impl Controller {
    /// A controller with the given configuration.
    ///
    /// The flight starts at the configured **minimum**: the controller has no
    /// evidence yet, and the minimum is the number the operator asked for.
    pub fn new(cfg: AdaptiveConfig) -> Self {
        Self {
            inflight: cfg.min_files,
            cfg,
            last_sample_at: None,
            last_sample: None,
            ewma_throughput: None,
            ewma_rtt: None,
            pending_errors: 0,
            last_decision_at: None,
        }
    }

    /// The configuration this controller was made with.
    pub fn config(&self) -> AdaptiveConfig {
        self.cfg
    }

    /// The number of files that should be in flight.
    pub fn inflight(&self) -> usize {
        if self.cfg.enabled {
            self.inflight
        } else {
            self.cfg.max_files
        }
    }

    /// Feeds the controller one measurement of the link.
    ///
    /// `bytes` is what moved since the **previous** sample, `rtt` is the
    /// round-trip time it took, and `errors` is how many attempts failed in
    /// the same interval.
    ///
    /// The first sample has no interval to measure, so it only starts the
    /// clock: the controller knows nothing about the link until the second
    /// sample.
    pub fn sample(&mut self, bytes: u64, rtt: Duration, errors: u32, now: Instant) {
        self.pending_errors = self.pending_errors.saturating_add(errors);
        let Some(previous) = self.last_sample_at else {
            self.last_sample_at = Some(now);
            return;
        };
        let elapsed = now.saturating_duration_since(previous);
        if elapsed.is_zero() {
            // Two samples at the same instant measure nothing.
            return;
        }
        self.last_sample_at = Some(now);
        self.last_sample = Some(Sample {
            throughput_bps: bytes as f64 / elapsed.as_secs_f64(),
            rtt_ms: rtt.as_secs_f64() * 1000.0,
        });
    }

    /// Decides how many files should be in flight and answers the number.
    ///
    /// A decision is made **once per interval** (`transfer.adaptive.interval_ms`):
    /// a call that comes earlier answers the number that is in force and
    /// changes nothing, so a caller may ask as often as it likes.
    ///
    /// 1. **errors, or a latency that is rising** → half the flight,
    /// 2. **throughput rising** → one `step_up` more,
    /// 3. **throughput plateaued** → three quarters of the flight — and not at
    ///    all at the ceiling.
    ///
    /// The answer is never below `transfer.adaptive.min_files` and never above
    /// `transfer.max_files`.
    pub fn decide(&mut self, now: Instant) -> usize {
        if !self.cfg.enabled {
            // A disabled controller is a fixed number.
            self.inflight = self.cfg.max_files;
            return self.inflight;
        }
        if let Some(last) = self.last_decision_at {
            if now.saturating_duration_since(last) < self.cfg.interval {
                // Too early for another decision: the number in force stands.
                return self.inflight;
            }
        }
        self.last_decision_at = Some(now);

        let Some(sample) = self.last_sample else {
            // No measurement yet: there is no evidence for any of the arms.
            return self.inflight;
        };
        let errors = self.pending_errors;
        self.pending_errors = 0;

        let rising = self
            .ewma_throughput
            .is_some_and(|average| sample.throughput_bps > average);
        let latency_rising = self.ewma_rtt.is_some_and(|average| sample.rtt_ms > average);

        let next = if errors > 0 || latency_rising {
            halve(self.inflight)
        } else if rising {
            self.inflight.saturating_add(self.cfg.step_up)
        } else if self.inflight < self.cfg.max_files {
            // The throughput plateaued: three quarters of the flight. The
            // ceiling is exempt — there is no room to grow into, and shrinking
            // there would undo an escalation for nothing.
            scale(self.inflight, 0.75)
        } else {
            self.inflight
        };

        self.inflight = next.clamp(self.cfg.min_files, self.cfg.max_files);

        // The measurement is folded into the averages **after** the decision,
        // so the comparison above was against the samples that came before it.
        let alpha = self.alpha();
        self.ewma_throughput = Some(match self.ewma_throughput {
            Some(average) => average + alpha * (sample.throughput_bps - average),
            None => sample.throughput_bps,
        });
        self.ewma_rtt = Some(match self.ewma_rtt {
            Some(average) => average + alpha * (sample.rtt_ms - average),
            None => sample.rtt_ms,
        });

        self.inflight
    }

    /// The average throughput of the link, in bytes per second.
    ///
    /// `None` until the second sample — the first one has no interval to
    /// measure.
    pub fn throughput_bps(&self) -> Option<f64> {
        self.ewma_throughput
    }

    /// The average throughput **per channel**, in bytes per second.
    pub fn throughput_per_channel_bps(&self) -> Option<f64> {
        self.ewma_throughput
            .map(|total| total / self.inflight().max(1) as f64)
    }

    /// The average round-trip time of the link, in milliseconds.
    pub fn rtt_ms(&self) -> Option<f64> {
        self.ewma_rtt
    }

    /// The weight of the newest measurement in the averages.
    ///
    /// It is the usual EWMA weight, `2 / (window + 1)`, and the window is
    /// `transfer.adaptive.rtt_window`.
    fn alpha(&self) -> f64 {
        2.0 / (self.cfg.rtt_window as f64 + 1.0)
    }
}

/// Half of a flight, rounded to the nearest whole number.
///
/// A flight of one stays one: half of one is not zero files, and a controller
/// that answered "no files at all" would stop the transfer.
fn halve(inflight: usize) -> usize {
    scale(inflight, 0.5)
}

/// A flight scaled by a factor and rounded to the nearest whole number.
fn scale(inflight: usize, factor: f64) -> usize {
    (inflight as f64 * factor).round() as usize
}

/// Reads an integer setting and answers it as an unsigned number.
///
/// The schema's ranges start above zero, so a negative value can only be a
/// hand-edited file — and a negative number of files is not a thing.
fn unsigned(value: i64) -> usize {
    usize::try_from(value).unwrap_or(0)
}
