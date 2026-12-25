//! The progress line of a transfer: the bytes, the rate and the time left.
//!
//! ## What this is
//!
//! The **human** half of a transfer's progress: `name — done/total bytes`,
//! and — once the samples are honest enough to say them — the rate the bytes
//! move at and the time that is left. Every copy dialog says those two, and
//! so does the window's own queue ([`RowDetails::eta_seconds`] in
//! `crates/emuterra-ui/src/transfer_queue.rs`).
//!
//! ## Where the numbers come from
//!
//! The transfer engine reports **bytes done** — not a rate and not a time. Its
//! clock is synthetic (a counter the runner moves, not a clock it reads), so
//! a rate has to be measured **here**: from the samples of the bytes that
//! arrived and the wall-clock moments they arrived at.
//!
//! The window measures its own rate the same way, and the command line cannot
//! borrow that crate's arithmetic — the window is another program, and a
//! command line that pulled a GUI crate in to format a line would take the
//! dependency budget with it. So the arithmetic lives here, in the command
//! line's own module, and the window keeps its own.
//!
//! ## The rule of the honest sample
//!
//! A rate is said only when it is **measured over a real span of time**:
//!
//! * the newest sample and the newest sample that is at least [`RATE_SPAN`]
//!   older give the span. That is a **short window**, not the average since
//!   the transfer began: the average since the beginning is the number that
//!   lies at the start of a transfer — ten kilobytes in the first tenth of a
//!   second is a hundred kilobytes a second, and the file has a gigabyte to
//!   go.
//! * a sample that is **younger** than the span gives **no** rate, and a line
//!   with no rate says **no** rate: not a `0`, not a `-`, not an `∞`. A
//!   placeholder is a claim, and the claim is not true yet.
//!
//! The line without a rate is the line the command line always printed:
//! `name — done/total bytes`. The new parts appear **only once they are
//! true**.
//!
//! ## What this does not touch
//!
//! The **result** of a command is data and goes to stdout; the **JSON** is a
//! contract and its shape does not move. This module writes the human line and
//! nothing else.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The shortest span a rate sample may cover.
///
/// A rate is measured over the most recent available span of at least 250 ms,
/// long enough to avoid per-chunk noise while keeping short transfers visible.
const RATE_SPAN: Duration = Duration::from_millis(250);

/// How long a sample is kept.
///
/// The window needs the newest sample and the one [`RATE_SPAN`] older; a
/// minute is far more than that, and it keeps the memory of a long transfer
/// bounded.
const SAMPLE_LIFE: Duration = Duration::from_secs(60);

/// Tracks transfer samples and the wall-clock average retained for completion.
#[derive(Debug, Default)]
pub struct RateTracker {
    files: BTreeMap<String, Vec<(Instant, u64)>>,
    started: BTreeMap<String, (Instant, u64)>,
    totals: BTreeMap<String, u64>,
}

impl RateTracker {
    /// A tracker with no samples.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the latest byte count and its observation time.
    pub fn note(&mut self, name: &str, done: u64, at: Instant) {
        let samples = self.files.entry(name.to_string()).or_default();
        if samples.last().is_some_and(|&(_, previous)| previous > done) {
            samples.clear();
            self.started.insert(name.to_string(), (at, done));
        } else {
            self.started.entry(name.to_string()).or_insert((at, done));
        }
        if !samples
            .last()
            .is_some_and(|&(_, previous)| previous == done)
        {
            samples.push((at, done));
        }
        samples.retain(|(when, _)| at.saturating_duration_since(*when) <= SAMPLE_LIFE);
    }

    /// The bytes per second of `name` — `None` while the sample is too young.
    pub fn rate(&self, name: &str) -> Option<u64> {
        self.files.get(name).and_then(|samples| rate_of(samples))
    }

    /// Formats a live row with a rate once two samples span at least 250 ms.
    pub fn line(&mut self, name: &str, done: u64, total: u64, at: Instant) -> String {
        self.note(name, done, at);
        self.totals.insert(name.to_string(), total);
        let rate = self
            .rate(name)
            .or_else(|| self.average_since_start(name, at));
        progress_text(name, done, total, rate)
    }

    fn average_since_start(&self, name: &str, at: Instant) -> Option<u64> {
        let (started, started_bytes) = self.started.get(name)?;
        let done = self.files.get(name)?.last()?.1;
        let speed = average_speed(
            done.saturating_sub(*started_bytes),
            at.saturating_duration_since(*started),
        );
        (speed > 0).then_some(speed)
    }

    /// Formats the final average speed and elapsed duration for a completed row.
    pub fn finished_line(&self, name: &str, finished_at: Instant) -> String {
        let done = self
            .files
            .get(name)
            .and_then(|samples| samples.last())
            .map_or(0, |sample| sample.1);
        let total = self.totals.get(name).copied().unwrap_or(done);
        let duration = self
            .started
            .get(name)
            .copied()
            .map(|(start, _)| finished_at.saturating_duration_since(start))
            .unwrap_or_default();
        let started_bytes = self.started.get(name).map_or(0, |(_, bytes)| *bytes);
        let speed = average_speed(done.saturating_sub(started_bytes), duration);
        let elapsed = if duration < Duration::from_millis(1) {
            "instant".to_string()
        } else if duration < Duration::from_secs(60) {
            format!("{:.1}s", duration.as_secs_f64())
        } else {
            eta_label(duration.as_secs())
        };
        format!(
            "{name} — {done}/{total} bytes · done in {elapsed} · {}",
            rate_label(speed)
        )
    }
}

/// Computes bytes per second from the newest sample and a sample at least 250 ms old.
pub fn rate_of(samples: &[(Instant, u64)]) -> Option<u64> {
    let (newest_at, newest) = *samples.last()?;
    let (oldest_at, oldest) = samples
        .iter()
        .rev()
        .skip(1)
        .find(|(at, _)| newest_at.saturating_duration_since(*at) >= RATE_SPAN)
        .copied()?;
    let moved = newest.saturating_sub(oldest);
    if moved == 0 {
        return None;
    }
    let span = newest_at.saturating_duration_since(oldest_at).as_secs_f64();
    (span > 0.0).then_some((moved as f64 / span) as u64)
}

/// Computes an average in bytes per second; an instant has a safe zero rate.
pub fn average_speed(bytes: u64, duration: Duration) -> u64 {
    let seconds = duration.as_secs_f64();
    if seconds <= 0.0 {
        0
    } else {
        (bytes as f64 / seconds) as u64
    }
}

/// The seconds left — `None` when there is no rate to divide by, or when the
/// file is already there.
pub fn eta_seconds(total: u64, done: u64, rate: Option<u64>) -> Option<u64> {
    let rate = rate.filter(|rate| *rate > 0)?;
    if done >= total {
        return None;
    }
    Some(total.saturating_sub(done) / rate)
}

/// The progress line of one file.
///
/// `name — done/total bytes`, and — when the rate is known and the file is
/// not there yet — `(RATE, TIME left)` beside it.
pub fn progress_text(name: &str, done: u64, total: u64, rate: Option<u64>) -> String {
    let name = crate::display_safe::display_name(name);
    let mut text = format!("{name} — {done}/{total} bytes");
    // A file that is there has no time left, and a rate would be the rate of
    // a transfer that is over.
    if done >= total {
        return text;
    }
    let Some(rate) = rate else {
        return text;
    };
    let Some(seconds) = eta_seconds(total, done, Some(rate)) else {
        return text;
    };
    text.push_str(&format!(" ({}, {})", rate_label(rate), eta_label(seconds)));
    text
}

/// The rate, in the unit a person reads it in.
fn rate_label(bytes_per_second: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let rate = bytes_per_second as f64;
    if rate >= GIB {
        format!("{:.1} GiB/s", rate / GIB)
    } else if rate >= MIB {
        format!("{:.1} MiB/s", rate / MIB)
    } else if rate >= KIB {
        format!("{:.1} KiB/s", rate / KIB)
    } else {
        format!("{bytes_per_second} B/s")
    }
}

/// The time left, in the words a person reads it in.
fn eta_label(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s left")
    } else if seconds < 3600 {
        format!("{}m {}s left", seconds / 60, seconds % 60)
    } else {
        format!("{}h {}m left", seconds / 3600, (seconds % 3600) / 60)
    }
}
