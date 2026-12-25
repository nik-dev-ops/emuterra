//! Frame time, input→pixel, and an RSS sampler.
//!
//! "Input → pixel | < 16 ms (p95) | instrumented". Nothing was instrumented, so nothing
//! could be checked, and the row in `docs/budgets.md` was `NOT MEASURED` — which the gate
//! reports as a failure rather than a success, correctly.
//!
//! This file is the measurement. Three parts, none of which needs a display server, a GPU
//! or a window, so every claim here is checkable by a test:
//!
//! | what | how | on |
//! |------|-----|----|
//! | frame time | a fixed ring of durations | every platform |
//! | input → pixel | a mark at the keypress, read at the frame | every platform |
//! | RSS | `/proc/self/status`, `GetProcessMemoryInfo` | Linux / Windows |
//!
//! ## Two numbers that are easy to conflate and are not the same thing
//!
//! **Frame time** is how long the draw took. **Input→pixel** is how long it took between a
//! person pressing a key and the frame that showed the result — which includes the time the
//! event spent in the queue, which is *not* this code's time and is usually the larger half
//! on a busy machine.
//!
//! A frame time of 3 ms with an input→pixel of 40 ms is not a fast application; it is a fast
//! renderer waiting in a queue. Both are measured because only the pair is diagnosable.
//!
//! ## Why the ring is fixed-size
//!
//! A `Vec` that grows would allocate **inside the frame it is measuring**, and the
//! allocation would show up in the number. So the window is a `[f32; N]` written once at
//! startup, and the per-frame work is one store and one index bump.
//!
//! The consequence is stated rather than hidden: **the window is a sample, not a total**.
//! `frames_total` counts every frame; `frames_sampled` counts the ones still in the ring. A
//! reader who sees `n=256` learns the ring has wrapped, which is the honest way of saying
//! "this percentile is of the last 256 frames".

use std::fmt;
use std::time::{Duration, Instant};

/// How many frames the ring holds.
///
/// It is a **power of two**, so the index wraps with a mask rather than a division.
pub const WINDOW: usize = 256;

/// The memory column: the design's "Idle RSS, 0 sessions | < 60 MB".
pub const RSS_BUDGET_BYTES: u64 = 60 * 1024 * 1024;

/// The frame column: the design's "Input → pixel | < 16 ms (p95)".
pub const FRAME_BUDGET_MS: f32 = 16.0;

/// A percentile, or the absence of one.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub p50: Option<f32>,
    pub p95: Option<f32>,
    pub last: Option<f32>,
    pub mean: Option<f32>,
    pub max: Option<f32>,
    /// How many samples the numbers above come from.
    pub count: usize,
}

impl Sample {
    /// Nothing measured. Every field `None`.
    pub const NONE: Sample = Sample {
        p50: None,
        p95: None,
        last: None,
        mean: None,
        max: None,
        count: 0,
    };

    /// One line for the overlay.
    // The line is the **measurement's** own label (`p50`, `p95`, `max`, `n=`)
    // and the overlay is the developer's instrument, not a panel a person
    // reads.
    //
    // The one **sentence** the line can hold is the catalogue's: a person who
    // opens the overlay reads it in the window's language, and the words are
    // not the developer's to keep.
    pub fn line(&self, label: &str) -> String {
        match self.p95 {
            None => emuterra_session::tr!("instrument.not-measured", "label" => label),
            Some(p95) => format!(
                "{label}  p50 {:>6.1}  p95 {:>6.1}  max {:>6.1}  last {:>6.1} ms   n={}",
                self.p50.unwrap_or(0.0),
                p95,
                self.max.unwrap_or(0.0),
                self.last.unwrap_or(0.0),
                self.count
            ),
        }
    }
}

impl fmt::Display for Sample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.line(""))
    }
}

/// A fixed window of millisecond readings.
#[derive(Debug)]
pub struct Ring {
    ms: [f32; WINDOW],
    /// Where the next reading goes.
    next: usize,
    /// How many readings were ever written, wrapping included.
    written: u64,
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            ms: [0.0; WINDOW],
            next: 0,
            written: 0,
        }
    }
}

impl Ring {
    /// An empty ring. Allocated once; the per-frame path allocates nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// One reading, in milliseconds.
    pub fn push_ms(&mut self, ms: f32) {
        self.ms[self.next] = ms;
        self.next = (self.next + 1) % WINDOW;
        self.written += 1;
    }

    /// One reading, from a `Duration`.
    pub fn push(&mut self, took: Duration) {
        self.push_ms(took.as_secs_f32() * 1000.0);
    }

    /// How many readings are still in the ring.
    pub fn len(&self) -> usize {
        (self.written as usize).min(WINDOW)
    }

    /// Whether nothing has been recorded yet.
    ///
    /// `len() == 0` would say the same thing, but clippy's `len_without_is_empty` is right
    /// that a pair of accessors reads better than a call to `len()` at every call site — and
    /// the ring's "empty" is not the same as "all readings are zero", which is what a caller
    /// checking `len() == 0` might actually mean.
    pub fn is_empty(&self) -> bool {
        self.written == 0
    }

    /// Whether the ring has wrapped, so the numbers are a **sample** and not a total.
    pub fn has_wrapped(&self) -> bool {
        self.written as usize > WINDOW
    }

    /// The statistics over what is in the ring.
    ///
    /// Allocates a `Vec` and sorts it, and that is deliberate: this is called when the
    /// **overlay is built**, which is not inside a frame. Sorting 256 floats once per
    /// overlay refresh costs less than the frame it is reporting on.
    pub fn sample(&self) -> Sample {
        let n = self.len();
        if n == 0 {
            return Sample::NONE;
        }
        // In ring order, so `last` is genuinely the newest. The oldest entries are the ones
        // the next write will overwrite, so the read starts where that will be.
        let oldest = if self.has_wrapped() { self.next } else { 0 };
        let mut v: Vec<f32> = (0..n).map(|i| self.ms[(oldest + i) % WINDOW]).collect();
        let last = *v.last().expect("n is non-zero");
        let mean = v.iter().sum::<f32>() / n as f32;
        let max = v.iter().copied().fold(f32::MIN, f32::max);
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        Sample {
            // **Nearest-rank**, not an interpolation: p95 of 20 readings is the 19th, and
            // nearest-rank is the definition under which a reported percentile is a value
            // that was actually observed. An interpolated percentile can be a number no
            // frame ever took, which is worse in an overlay whose whole job is to report
            // what happened.
            p50: Some(rank(&v, 0.50)),
            p95: Some(rank(&v, 0.95)),
            last: Some(last),
            mean: Some(mean),
            max: Some(max),
            count: n,
        }
    }
}

/// The `q`-th nearest-rank percentile of a **sorted** slice.
fn rank(sorted: &[f32], q: f64) -> f32 {
    let n = sorted.len();
    let idx = (((n as f64) * q).ceil() as usize).clamp(1, n) - 1;
    sorted[idx]
}

/// What one frame did, so that recording it is a **value** and not a sequence of calls.
///
/// ## Why this type exists
///
/// Three mutations of the draw path were run against `tests/instrumentation.rs`, and
/// **none of them failed**:
///
/// ```text
/// the draw is not timed at all            ->  15 passed, 0 failed
/// a failed frame is dropped               ->  15 passed, 0 failed
/// the input mark is never taken           ->  15 passed, 0 failed
/// ```
///
/// The tests called [`Metrics::record_frame`] and [`Metrics::record_failed_frame`]
/// **directly**, so they proved the counter works and said nothing about whether `draw`
/// ever calls it. That is the shape of test that cannot fail, and the fix is not a better
/// assertion — it is making the wiring into something a test can reach.
///
/// So the draw path computes a [`FrameOutcome`] and records it in one place. A test can
/// build the outcome a failing render produces and assert that recording it counts a
/// failure, and the only line that can be wrong is one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameOutcome {
    /// The frame was drawn in this many milliseconds.
    Drawn { ms: f32 },
    /// The frame could not be drawn.
    Failed,
}

impl FrameOutcome {
    /// The outcome of a `Result` and a duration.
    ///
    /// A `Result<_, E>` where **any** error is a failure: the draw path has one error type
    /// and it is always "the frame did not happen". A success carries the elapsed
    /// milliseconds; a failure carries no duration at all, because a frame that failed spent
    /// no measurable time on the GPU and a number here would be a fabrication.
    pub fn of<E>(took: std::time::Duration, result: Result<(), E>) -> FrameOutcome {
        match result {
            Ok(()) => FrameOutcome::Drawn {
                ms: took.as_secs_f32() * 1000.0,
            },
            Err(_) => FrameOutcome::Failed,
        }
    }

    /// Whether this frame was drawn.
    pub fn is_drawn(self) -> bool {
        matches!(self, FrameOutcome::Drawn { .. })
    }

    /// The error's message, if there was one.
    ///
    /// `String` and not `Option<E>` because `FrameOutcome` has to be `Copy` and `Eq` to be
    /// comparable in a test; the message is carried alongside by the caller, which is the
    /// one place that has the error in hand.
    pub fn error_message<E: fmt::Display>(result: &Result<(), E>) -> Option<String> {
        result.as_ref().err().map(|e| e.to_string())
    }
}

impl Metrics {
    /// Records a frame's outcome.
    ///
    /// The one entry point, so that "a failed frame is not counted as a fast one" is a
    /// property of this function and not of every call site that has to remember it.
    pub fn record(&mut self, outcome: FrameOutcome) {
        match outcome {
            FrameOutcome::Drawn { ms } => self.record_frame(Duration::from_secs_f32(ms / 1000.0)),
            FrameOutcome::Failed => self.record_failed_frame(),
        }
    }
}

/// The window's measurements.
#[derive(Debug, Default)]
pub struct Metrics {
    frame: Ring,
    latency: Ring,
    /// The **motion** cost of a frame — the time the frame spent stepping the
    /// animator and reading the fade (polish bar criterion 5).
    motion: Ring,
    /// How many animations were running on the last frame that recorded motion.
    pub motion_animations: usize,
    /// When the last input was accepted, and whether one is outstanding.
    input_at: Option<Instant>,
    /// Frames submitted since construction.
    pub frames_total: u64,
    /// Frames that ended in an error, which is a different number from "frames drawn".
    pub frames_failed: u64,
}

impl Metrics {
    /// A fresh, empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that an input event was accepted at `at`.
    ///
    /// Only the **latest** mark is kept, deliberately: if two keys arrive inside one frame
    /// the interesting pair is (latest → frame), and a queue of marks would be measuring the
    /// queue — which is the event loop's time, not this window's.
    pub fn mark_input(&mut self, at: Instant) {
        self.input_at = Some(at);
    }

    /// Whether an input has been accepted that no frame has shown the result of yet.
    ///
    /// ## Why a proof needs this
    ///
    /// "Input → pixel" closes the mark on the frame that showed it, so this is also the
    /// cheapest honest answer to *"is this window still busy with something somebody
    /// asked for?"* — and that is the question `ci/mouse-demo.sh` was getting wrong. Its
    /// three wheel clicks went out 0.5 s apart and the proof read the surface back
    /// **between** two of them: the last four notches arrived after the first readback, the
    /// view moved 12 lines, and a window behaving correctly was reported as one that let the
    /// reader's text move. A readback that starts while `true` is not reading a settled
    /// window, whatever the grid says.
    pub fn input_pending(&self) -> bool {
        self.input_at.is_some()
    }

    /// Records one frame, given how long it took.
    ///
    /// This also closes out an outstanding input mark, because this frame is the one that
    /// showed its result. That is what "input → pixel" means, and it is the only definition
    /// of the phrase that does not need a second clock somewhere.
    pub fn record_frame(&mut self, took: Duration) {
        self.frame.push(took);
        self.frames_total += 1;
        if let Some(at) = self.input_at.take() {
            self.latency.push(at.elapsed());
        }
    }

    /// Records a frame that could not be drawn.
    ///
    /// **Not** counted in the ring: a frame that failed spent no measurable GPU time, so
    /// putting its duration in would make a window that is failing look fast.
    pub fn record_failed_frame(&mut self) {
        self.frames_failed += 1;
    }

    /// The frame-time statistics.
    pub fn frame_time(&self) -> Sample {
        self.frame.sample()
    }

    /// The input→pixel statistics.
    pub fn input_to_pixel(&self) -> Sample {
        self.latency.sample()
    }

    /// Records the **animation's cost** for one frame: the time the frame spent
    /// in motion, and how many animations were running as it read them.
    ///
    /// Fed from the frame's own timing path — the same [`Self::record_frame`]
    /// tick this belongs to — and read by the F12 overlay on refresh.
    pub fn record_motion(&mut self, took: Duration, active: usize) {
        self.motion.push(took);
        self.motion_animations = active;
    }

    /// The motion-time statistics.
    pub fn motion_time(&self) -> Sample {
        self.motion.sample()
    }

    /// How many frames the ring holds.
    pub fn frames_sampled(&self) -> usize {
        self.frame.len()
    }

    /// Whether the frame-time numbers are a **sample** rather than a total.
    pub fn has_wrapped(&self) -> bool {
        self.frame.has_wrapped()
    }

    /// The process's resident set size, if this platform can read it.
    pub fn rss_bytes(&self) -> Option<u64> {
        rss_bytes()
    }
}

// ── the RSS reader ──────────────────────────────────────────────────────────────

/// The process's resident set size in bytes, or `None` where it cannot be read.
///
/// ## Linux: `VmRSS` out of `/proc/self/status`
///
/// `statm` would be two numbers cheaper, but its unit is **pages** and turning that into
/// bytes needs `sysconf(_SC_PAGESIZE)`, whose value is a libc constant that differs between
/// glibc and musl and between architectures. Assuming 4096
/// and claiming it is true everywhere is a wrong answer written
/// as a right one. `VmRSS` is already in kB, so the whole conversion is `× 1024` and there
/// is no constant to get wrong.
///
/// ## Windows: `GetProcessMemoryInfo`
///
/// `PROCESS_MEMORY_COUNTERS.WorkingSetSize`, which is the same quantity. `windows-sys` is
/// already in the tree through `winit` and `wgpu`, so this adds **no** weight to the binary.
#[cfg(target_os = "linux")]
pub fn rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    // `continue` on a non-match, **not** `?`.
    //
    // Writing `line.strip_prefix("VmRSS:")?`with `?` inside a loop body
    // returns from the **whole function** — then `Name:`, which is line 1 of
    // `/proc/self/status`, matches nothing and the reader answers `None` for every
    // process on every run.
    //
    // A `?` that reads like "give up if this line is not it" is not a refusal to read this
    // line; it is a refusal to read the file. The distinction is invisible in the source
    // and total in the behaviour.
    for line in status.lines() {
        // `VmRSS:` — and **not** `VmHWM` (the peak) or `VmSize` (the virtual size, which for
        // a GPU process is gigabytes of address space nobody has touched).
        let Some(rest) = line.strip_prefix("VmRSS:") else {
            continue;
        };
        let Some(kb) = rest
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        return Some(kb.saturating_mul(1024));
    }
    None
}

#[cfg(target_os = "windows")]
pub fn rss_bytes() -> Option<u64> {
    // `ProcessStatus`, **not** `ProcessDiagnostics`: that is where MSDN documents the
    // function and where it was in older `windows-sys`, and in 0.61 the module was moved and
    // the old feature name no longer exists — the build fails with "`windows-sys` does not
    // have that feature" rather than a link error, which is at least unambiguous.
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: `GetCurrentProcess` returns the pseudo-handle `-1`, which is valid for this
    // query and must not be closed. The counters struct is zeroed and its `cb` set, which is
    // what makes it a **versioned** request — without `cb` the call reads whatever length it
    // believes the struct has.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        );
        (ok != 0).then_some(counters.WorkingSetSize as u64)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn rss_bytes() -> Option<u64> {
    // macOS would be `proc_pidinfo`, which needs `libc`'s bindings. **Not** implemented, and
    // saying so is better than returning a number that means nothing: the overlay prints
    // "RSS not available on this platform" rather than a plausible wrong figure.
    None
}

/// How much of the process's memory is **its own**, from `/proc/self/smaps_rollup`.
///
/// ## Why this exists, given that `rss_bytes` already answers the question
///
/// It does not.
///
/// ```text
///  57832 kB  libLLVM.so.21          <- the software rasteriser's JIT
///  35244 kB  [heap]                 <- the Rust heap: this application's own memory
///  18624 kB  /memfd:allocation
///  10176 kB  libgallium-26.0.8      <- Mesa's GL driver
///   7468 kB  libvulkan_lvp          <- lavapipe
/// ```
///
/// **75 % of the figure is the graphics driver's LLVM**, which any two processes on the box
/// would share, and the part the application owns is **35 MiB** — under the budget. An RSS
/// number on a machine with no GPU cannot distinguish those, and a reader who is told only
/// "151 MiB, over budget" goes looking for a leak in the wrong place.
///
/// ## `pss` and not a hand-summed list
///
/// Proportional set size is the kernel's own fair-share arithmetic: a page shared with
/// another process is divided among them. Summing the named libraries here would produce a
/// number that changes with the driver's link order and with what else happens to be
/// running, which is the opposite of what a measurement is for.
///
/// **Linux only**, and `None` elsewhere: `smaps_rollup` is a Linux interface. macOS and
/// Windows have their own, and reporting `None` says "not measured here" rather than
/// inventing an equivalent.
#[cfg(target_os = "linux")]
pub fn memory_detail() -> Option<MemoryDetail> {
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
    let field = |name: &str| -> Option<u64> {
        rollup.lines().find_map(|line| {
            let rest = line.strip_prefix(name)?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
    };
    Some(MemoryDetail {
        rss_bytes: field("Rss:")?.checked_mul(1024)?,
        pss_bytes: field("Pss:")?.checked_mul(1024)?,
        pss_anon_bytes: field("Pss_Anon:")?.checked_mul(1024)?,
        private_bytes: field("Private_Clean:")?
            .checked_add(field("Private_Dirty:")?)?
            .checked_mul(1024)?,
    })
}

#[cfg(not(target_os = "linux"))]
pub fn memory_detail() -> Option<MemoryDetail> {
    None
}

/// The resident, proportional, anonymous and private numbers from one
/// `/proc/self/smaps_rollup` snapshot, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryDetail {
    /// Resident set size from the same snapshot as the PSS fields.
    pub rss_bytes: u64,
    /// Proportional set size: shared pages divided among the processes holding them.
    pub pss_bytes: u64,
    /// The anonymous part of it — memory this process allocated, as against library text.
    pub pss_anon_bytes: u64,
    /// Pages no other process can see, clean or dirty.
    pub private_bytes: u64,
}

impl MemoryDetail {
    /// One line for the overlay.
    ///
    /// `rss / pss` printed as a ratio, because the ratio is the question: "how much of this
    /// would go away if the machine had a GPU" is answered by the two numbers and by nothing
    /// else.
    // developer's own: proof report
    pub fn line(self) -> String {
        format!(
            "pss {}   anon {}   rss/pss {:.2}   (a high ratio is shared library text)",
            format_bytes(self.pss_bytes),
            format_bytes(self.pss_anon_bytes),
            self.rss_bytes as f64 / self.pss_bytes.max(1) as f64
        )
    }
}

/// Human-readable bytes, for the overlay.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [(&str, u64); 4] = [
        ("GiB", 1 << 30),
        ("MiB", 1 << 20),
        ("KiB", 1 << 10),
        ("B", 1),
    ];
    for (name, scale) in UNITS {
        if bytes >= scale {
            // **Whole bytes have no decimal.** `format_bytes(1023)` returning `"1023.0 B"`
            // reads as a measurement to one decimal place of something that is exact, and
            // an overlay that shows precision it does not have is the same lie as showing
            // 0.0 ms for a window that has never drawn.
            return if scale == 1 {
                format!("{bytes} B")
            } else {
                format!("{:.1} {}", bytes as f64 / scale as f64, name)
            };
        }
    }
    format!("{bytes} B")
}

/// The overlay's lines, from the measurements and the frame count.
///
/// Owns its `String`s because the overlay is built **once per refresh**, not once per
/// frame, and a frame that allocates is a frame that shows up in the frame time.
// developer's own: proof report
pub fn overlay_lines(m: &Metrics) -> Vec<String> {
    let mut out = vec![
        m.frame_time().line("frame"),
        m.input_to_pixel().line("input->pixel"),
    ];
    // **The animation's cost**: the time a drawn frame spent in motion, and how
    // many animations were running. Fed from the frame-timing path, so the overlay
    // answers the question without a second clock.
    out.push(format!(
        "{}   animations {}",
        m.motion_time().line("motion"),
        m.motion_animations
    ));
    let frames = if m.has_wrapped() {
        format!("frames {} (last {})", m.frames_total, m.frames_sampled())
    } else {
        format!("frames {}", m.frames_total)
    };
    out.push(frames);
    if m.frames_failed > 0 {
        out.push(format!("FAILED {} of them", m.frames_failed));
    }
    let memory = memory_detail();
    let rss = memory
        .map(|detail| detail.rss_bytes)
        .or_else(|| m.rss_bytes());
    out.push(match rss {
        Some(rss) => format!(
            "rss {}   budget {}   {}",
            format_bytes(rss),
            format_bytes(RSS_BUDGET_BYTES),
            if rss <= RSS_BUDGET_BYTES {
                "within"
            } else {
                "OVER"
            }
        ),
        None => "rss not available on this platform".to_string(),
    });
    // The breakdown, **only** when the platform has one. On a machine with no GPU it is the
    // difference between "the driver costs 75 MiB" and "we are 151 MiB over", and those two
    // sentences send a reader to opposite ends of the program.
    if let Some(detail) = memory {
        out.push(detail.line());
    }
    out.push(format!(
        "budget frame p95 {:.0} ms   {}",
        FRAME_BUDGET_MS,
        match m.frame_time().p95 {
            Some(p95) if p95 > FRAME_BUDGET_MS => "**OVER**",
            Some(_) => "within",
            None => "not measured",
        }
    ));
    out
}

// ── when the process started ────────────────────────────────────────────────────

/// The instant `main()` was entered, captured the first time anything asks.
///
/// A `OnceLock`, not an argument: the caller that would otherwise pass it in is `main()`,
/// and `main()` is exactly where a `println!` about timing is wrong — the cost of
/// printing is inside the window being printed. Asking here means the clock starts on the
/// first **measurement**, which is the closest honest approximation to process start that
/// code inside the process can reach.
///
/// **It does not include `exec` or dynamic linking**, which happen before any Rust runs and
/// cannot be measured from in here. `ci/measure.py` times the whole process separately and
/// reports both numbers, so the gap is a number a reader can see rather than an assumption.
pub fn process_start() -> std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    *START.get_or_init(std::time::Instant::now)
}

// ── the report the gate reads ───────────────────────────────────────────────────

/// What the window measured, in a form `ci/measure.py` can read.
///
/// ## Why a file and not stdout
///
/// The numbers are already on the overlay, and the overlay is the right place for a person.
/// But a **gate** cannot read a picture, and it cannot read an overlay that only exists
/// while a window is open. So the same numbers are written, once, at exit, as JSON.
///
/// Hand-written JSON and not `serde`: the golden-VT fixtures are hand-written for the same
/// reason (a fixture a library wrote cannot be checked by reading it), and this shape is
/// nine keys deep.
///
/// ## Every number that could be missing **is** `null`
///
/// `p95: 0.0` for a window that never drew is a lie with a decimal point, and the gate
/// would then compare it against the bound and pass it. `null` makes the row report
/// `NOT MEASURED`, which is what it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Milliseconds from `main()`'s first line to the first frame that drew.
    ///
    /// **From `main()`, not from process exec**: the exec and dynamic-link time happen
    /// before any of this code runs, and a number that cannot see them must not claim to.
    /// `ci/measure.py` measures the whole process separately and reports both, so the gap
    /// is visible rather than assumed away.
    pub first_frame_ms: Option<f64>,
    pub frames: u64,
    pub frames_failed: u64,
    pub frame_ms: Sample,
    pub input_to_pixel_ms: Sample,
    /// The last reading of the process's own RSS.
    pub rss_bytes: Option<u64>,
    /// What the RSS is made of, where the platform can say.
    pub memory: Option<MemoryDetail>,
    /// The last render error, if the last frame failed.
    pub last_render_error: Option<String>,
    /// The grid's size in cells, as the child was last told.
    ///
    /// ## Why a terminal size belongs in a performance report
    ///
    /// And because `ci/mouse-demo.sh` needs it to check the **splitter**: it reads the
    /// column count before a drag and after it, and "the grid got wider" is the only thing
    /// that distinguishes a drag that reached the child from one that merely redrew.
    ///
    /// `None` when nothing was applied — a window that never sized its grid has no size,
    /// and `0 × 0` would read as a real answer.
    pub grid: Option<(u16, u16)>,
    /// How many **bytes** the scrollback holds, and how many lines are in it.
    ///
    /// The process's own RSS cannot answer that — it also carries the window,
    /// the four bundled faces and the driver, and those are the rows' own
    /// business (`gui_idle_rss` is where they are measured). The scrollback
    /// knows what **it** holds, exactly.
    ///
    /// `None` when the window has no pane or the platform cannot say.
    pub scrollback: Option<(u64, u64)>,
    /// One entry per SSH session whose prompt became visible: the session's
    /// title and the moments (`crate::prompt_watch`). Empty when none did.
    pub prompt_events: Vec<(String, crate::prompt_watch::PromptTimes)>,
    /// `(title, lines, bytes)` of **every** pane's scrollback, so a harness can check that
    /// each session's history really filled (`scrollback` above is the active pane's only).
    pub pane_scrollback: Vec<(String, u64, u64)>,
    /// The **glyph atlas** the GPU path holds, so a reader can tell the atlas's own
    /// texture memory from the window's whole GPU memory.
    ///
    /// A row that carried the total would be measuring the driver and calling it
    /// the atlas.
    ///
    /// `None` when the window does not know — the CPU path holds no GPU atlas,
    /// and a report that cannot say must not guess.
    pub atlas: Option<AtlasDetail>,
}

/// The glyph atlas the GPU path holds: its edge and the texture's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasDetail {
    /// The atlas's edge in pixels; the texture is `dim × dim` R8.
    pub dim: u32,
    /// How many atlas textures the window holds (the GPU path holds one).
    pub textures: u32,
    /// The texture memory of the atlas, in bytes: `dim²` per texture.
    pub bytes: u64,
}

impl Report {
    /// What the window has measured so far.
    pub fn of(
        m: &Metrics,
        first_frame: Option<std::time::Duration>,
        error: Option<&str>,
    ) -> Report {
        Report {
            first_frame_ms: first_frame.map(|d| d.as_secs_f64() * 1000.0),
            frames: m.frames_total,
            frames_failed: m.frames_failed,
            frame_ms: m.frame_time(),
            input_to_pixel_ms: m.input_to_pixel(),
            rss_bytes: m.rss_bytes(),
            memory: memory_detail(),
            last_render_error: error.map(str::to_string),
            grid: None,
            scrollback: None,
            prompt_events: Vec::new(),
            pane_scrollback: Vec::new(),
            atlas: None,
        }
    }

    /// The report with the grid's cell size attached — the setter, not a second
    /// constructor, because "the window measured itself" is a different statement from "the
    /// window knew how big its grid was".
    pub fn with_grid(mut self, cols: u16, rows: u16) -> Self {
        // A zero is not a size. `grid_size` clamps to one column and one row for exactly
        // the reasons its own doc gives, so a `(0, 0)` here can only mean "nothing was
        // applied" — and that is the `null` this field documents.
        self.grid = (cols > 0 && rows > 0).then_some((cols, rows));
        self
    }

    /// The report with the scrollback's own size attached.
    ///
    /// The setter, not a second constructor, for the reason
    /// [`Report::with_grid`] gives: "the window measured itself" and "the
    /// window knows how big its history is" are two different statements.
    pub fn with_scrollback(mut self, bytes: u64, lines: u64) -> Self {
        self.scrollback = Some((bytes, lines));
        self
    }

    /// The report with every pane's scrollback size attached.
    pub fn with_pane_scrollback(mut self, panes: Vec<(String, u64, u64)>) -> Self {
        self.pane_scrollback = panes;
        self
    }

    /// The report with the "prompt visible" events attached.
    pub fn with_prompt_events(
        mut self,
        events: Vec<(String, crate::prompt_watch::PromptTimes)>,
    ) -> Self {
        self.prompt_events = events;
        self
    }

    /// The report with the glyph atlas attached.
    ///
    /// The setter, not a second constructor, for the reason
    /// [`Report::with_grid`] gives.
    pub fn with_atlas(mut self, dim: u32, textures: u32) -> Self {
        self.atlas = Some(AtlasDetail {
            dim,
            textures,
            bytes: u64::from(dim) * u64::from(dim) * u64::from(textures),
        });
        self
    }

    /// The JSON the gate parses.
    pub fn to_json(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str("{\n");
        push_opt_f64(&mut out, "  \"first_frame_ms\"", self.first_frame_ms);
        out.push_str(&format!("  \"frames\": {},\n", self.frames));
        out.push_str(&format!("  \"frames_failed\": {},\n", self.frames_failed));
        push_sample(&mut out, "  \"frame_ms\"", &self.frame_ms);
        push_sample(&mut out, "  \"input_to_pixel_ms\"", &self.input_to_pixel_ms);
        match self.rss_bytes {
            Some(b) => out.push_str(&format!("  \"rss_bytes\": {b},\n")),
            None => out.push_str("  \"rss_bytes\": null,\n"),
        }
        match self.memory {
            Some(m) => {
                out.push_str(&format!("  \"pss_bytes\": {},\n", m.pss_bytes));
                out.push_str(&format!("  \"pss_anon_bytes\": {},\n", m.pss_anon_bytes));
                out.push_str(&format!("  \"private_bytes\": {},\n", m.private_bytes));
            }
            None => out.push_str(
                "  \"pss_bytes\": null,\n  \"pss_anon_bytes\": null,\n  \"private_bytes\": null,\n",
            ),
        }
        // Before `last_render_error`, because that one is written **without** a trailing
        // comma as the last key. A grid nobody sized is `null` and not `0 × 0`, for the
        // reason every other number here follows that rule.
        match self.grid {
            Some((c, r)) => {
                out.push_str(&format!("  \"grid\": {{\"cols\": {c}, \"rows\": {r}}},\n"))
            }
            None => out.push_str("  \"grid\": null,\n"),
        }
        match self.scrollback {
            Some((bytes, lines)) => out.push_str(&format!(
                "  \"scrollback\": {{\"bytes\": {bytes}, \"lines\": {lines}}},\n"
            )),
            None => out.push_str("  \"scrollback\": null,\n"),
        }
        let events: Vec<String> = self
            .prompt_events
            .iter()
            .map(|(title, t)| {
                format!(
                    "{{\"session\": {}, \"kind\": \"{}\", \"connected_ms\": {:.3}, \
                     \"first_output_ms\": {:.3}, \"prompt_ms\": {:.3}, \"presented_ms\": {:.3}}}",
                    json_string(title),
                    t.kind.name(),
                    t.connected_ms,
                    t.first_output_ms,
                    t.prompt_ms,
                    t.presented_ms
                )
            })
            .collect();
        out.push_str(&format!("  \"prompt_events\": [{}],\n", events.join(", ")));
        let panes: Vec<String> = self
            .pane_scrollback
            .iter()
            .map(|(title, lines, bytes)| {
                format!(
                    "{{\"session\": {}, \"lines\": {lines}, \"bytes\": {bytes}}}",
                    json_string(title)
                )
            })
            .collect();
        out.push_str(&format!("  \"pane_scrollback\": [{}],\n", panes.join(", ")));
        match self.atlas {
            Some(a) => out.push_str(&format!(
                "  \"atlas\": {{\"dim\": {}, \"textures\": {}, \"bytes\": {}}},\n",
                a.dim, a.textures, a.bytes
            )),
            None => out.push_str("  \"atlas\": null,\n"),
        }
        match &self.last_render_error {
            Some(e) => out.push_str(&format!("  \"last_render_error\": {}\n", json_string(e))),
            None => out.push_str("  \"last_render_error\": null\n"),
        }
        out.push_str("}\n");
        out
    }
    /// Writes the report, creating the file and reporting **why** if it could not.
    ///
    /// A `Result` and not a silent `Ok`: a metrics file that was never written is a
    /// measurement that never happened, and a caller that cannot tell the two apart will
    /// report "0 ms" for a window that never opened.
    pub fn write(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        std::fs::write(path, self.to_json())
    }
}

/// `null` for a number nobody measured, because `0.0` would compare as a real answer.
fn push_opt_f64(out: &mut String, key: &str, value: Option<f64>) {
    match value {
        Some(v) => out.push_str(&format!("{key}: {v:.3},\n")),
        None => out.push_str(&format!("{key}: null,\n")),
    }
}

fn push_sample(out: &mut String, key: &str, s: &Sample) {
    let field = |name: &str, v: Option<f32>| match v {
        Some(x) => format!("\"{name}\": {x:.3}"),
        None => format!("\"{name}\": null"),
    };
    out.push_str(&format!(
        "{key}: {{ {}, {}, {}, {}, \"count\": {} }},\n",
        field("p50", s.p50),
        field("p95", s.p95),
        field("max", s.max),
        field("last", s.last),
        s.count
    ));
}

/// A JSON string literal, escaping the four characters JSON requires and **nothing**
/// else.
///
/// Escaping every non-ASCII as `\u` would be correct and would make a render error
/// unreadable in a file a person opens; not escaping the control characters would make
/// the file unparseable, which is worse. So: the quote, the backslash, and the two
/// characters below 0x20, with `\n` for the one that has a name.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_set_measures_nothing_rather_than_zero() {
        let m = Metrics::new();
        assert_eq!(m.frame_time(), Sample::NONE);
        assert_eq!(m.input_to_pixel(), Sample::NONE);
        // **Not** `Some(0.0)`: "no frames yet" is not "frames took no time", and an overlay
        // printing 0.0 ms for a window that has never drawn is lying in a way nobody notices.
        // The sentence is the **catalogue's**, in whatever language the window
        // speaks — so the assertion is the catalogue's own row and not an
        // English word: a Serbian locale must not fail this test.
        let expected = emuterra_session::tr!("instrument.not-measured", "label" => "frame");
        assert_eq!(
            m.frame_time().line("frame"),
            expected,
            "the line is not the catalogue's sentence"
        );
        // The English row is the sentence the overlay drew before the
        // catalogue took it over, and it says so.
        let english = emuterra_session::i18n::Translator::for_language("en");
        assert!(
            english
                .t("instrument.not-measured")
                .contains("not measured"),
            "the English row no longer says the measurement is missing"
        );
        assert_eq!(m.frames_total, 0);
    }

    #[test]
    fn a_percentile_is_a_value_that_was_actually_observed() {
        // Nearest-rank, so every reported percentile is in the sample. This is the property
        // an interpolated percentile breaks.
        let mut r = Ring::new();
        for i in 1..=100 {
            r.push_ms(i as f32);
        }
        let s = r.sample();
        assert_eq!(
            s.p95,
            Some(95.0),
            "p95 of 1..100 is the 95th, not an interpolation"
        );
        assert_eq!(s.p50, Some(50.0));
        assert_eq!(s.max, Some(100.0));
        assert_eq!(s.mean, Some(50.5));
        assert_eq!(s.last, Some(100.0));
        assert_eq!(s.count, 100);
    }

    #[test]
    fn one_sample_is_every_percentile() {
        let mut r = Ring::new();
        r.push_ms(7.25);
        let s = r.sample();
        assert_eq!(
            (s.p50, s.p95, s.max, s.count),
            (Some(7.25), Some(7.25), Some(7.25), 1)
        );
    }

    #[test]
    fn the_ring_wraps_and_drops_the_oldest() {
        let mut m = Metrics::new();
        for i in 0..(WINDOW + 10) {
            m.record_frame(Duration::from_millis(i as u64));
        }
        let s = m.frame_time();
        assert_eq!(s.count, WINDOW, "the ring must hold exactly WINDOW samples");
        assert!(
            m.has_wrapped(),
            "after WINDOW + 10 frames the ring has wrapped"
        );
        assert_eq!(s.last, Some((10 + WINDOW - 1) as f32));
        assert_eq!(s.max, Some((10 + WINDOW - 1) as f32));
        // p50 of the 256 survivors, which are 10..=265 sorted, is the 128th — **index 127**,
        // because nearest rank is `ceil(n·q) − 1` and `ceil(256 × 0.5) = 128`. The first
        // version of this assertion wrote `10 + WINDOW / 2` and expected 138, and the code
        // said 137; the code was right and the expectation was off by one, which is what an
        // interpolation would have hidden.
        assert_eq!(s.p50, Some((10 + 127) as f32));
        assert!(
            s.p50.unwrap() >= 10.0,
            "a frame from before the wrap is still in the numbers: p50 was {}",
            s.p50.unwrap()
        );
        // And `frames_total` counts **all** of them, because a wrapped ring losing frames
        // from the sample must not also lose them from the count.
        assert_eq!(m.frames_total, (WINDOW + 10) as u64);
    }

    #[test]
    fn the_newest_reading_is_the_newest_even_after_a_wrap() {
        let mut r = Ring::new();
        for i in 0..(WINDOW + 5) {
            r.push_ms(i as f32);
        }
        assert_eq!(r.sample().last, Some((WINDOW + 4) as f32));
        assert_eq!(r.sample().max, Some((WINDOW + 4) as f32));
    }

    #[test]
    fn a_frame_that_failed_has_no_duration_at_all() {
        // The property the draw path depends on: an `Err` produces `Failed` and **not** a
        // `Drawn` with the elapsed time in it. A `Drawn` for a frame that failed would put
        // the time spent finding out that it failed into the frame-time percentile.
        let ok: Result<(), &str> = Ok(());
        let err: Result<(), &str> = Err("the surface is gone");
        assert_eq!(
            FrameOutcome::of(Duration::from_millis(4), ok),
            FrameOutcome::Drawn { ms: 4.0 }
        );
        assert_eq!(
            FrameOutcome::of(Duration::from_millis(4), err),
            FrameOutcome::Failed
        );
        assert!(FrameOutcome::of(Duration::from_millis(4), ok).is_drawn());
        assert!(!FrameOutcome::of(Duration::from_millis(4), err).is_drawn());
    }

    #[test]
    fn recording_an_outcome_is_the_only_way_a_frame_is_counted() {
        // `Metrics::record` is the entry point the draw path uses, and this asserts the
        // property through it rather than through the two methods underneath — because the
        // mutation "a failed frame is dropped" is in the **draw path**, and a test that
        // calls `record_failed_frame` says nothing about the draw path.
        let mut m = Metrics::new();
        m.record(FrameOutcome::Drawn { ms: 3.0 });
        m.record(FrameOutcome::Failed);
        m.record(FrameOutcome::Drawn { ms: 5.0 });
        assert_eq!(
            m.frame_time().count,
            2,
            "the failed frame entered the percentile"
        );
        assert_eq!(m.frames_total, 2);
        assert_eq!(m.frames_failed, 1);
        assert_eq!(m.frame_time().p50, Some(3.0));
        assert_eq!(m.frame_time().max, Some(5.0));
    }

    #[test]
    fn a_failed_frame_is_not_counted_as_a_fast_one() {
        let mut m = Metrics::new();
        m.record_frame(Duration::from_millis(4));
        m.record_failed_frame();
        assert_eq!(m.frame_time().count, 1);
        assert_eq!(m.frames_total, 1);
        assert_eq!(m.frames_failed, 1);
        // A window failing every frame has **no** frame measurement, not a flattering one.
        let mut only_failures = Metrics::new();
        only_failures.record_failed_frame();
        assert_eq!(only_failures.frame_time(), Sample::NONE);
        assert!(
            overlay_lines(&only_failures)
                .iter()
                .any(|l| l.contains("FAILED 1")),
            "a window whose every frame failed does not say so: {:?}",
            overlay_lines(&only_failures)
        );
    }

    #[test]
    fn input_to_pixel_is_measured_from_the_mark_to_the_frame_that_showed_it() {
        let mut m = Metrics::new();
        m.mark_input(Instant::now());
        std::thread::sleep(Duration::from_millis(5));
        m.record_frame(Duration::from_millis(1));
        let s = m.input_to_pixel();
        assert_eq!(
            s.count, 1,
            "the frame that showed the input closed the mark"
        );
        let p50 = s.p50.expect("one measurement");
        assert!(
            (3.0..=60.0).contains(&p50),
            "input->pixel was {p50:.1} ms, which is neither the frame's 1 ms nor plausible \
             for a 5 ms sleep"
        );
        // A second frame with no new input must **not** add a sample.
        m.record_frame(Duration::from_millis(1));
        assert_eq!(
            m.input_to_pixel().count,
            1,
            "a frame with no input added a sample"
        );
    }

    #[test]
    fn only_the_latest_input_is_kept() {
        let mut m = Metrics::new();
        m.mark_input(Instant::now() - Duration::from_millis(30));
        m.mark_input(Instant::now() - Duration::from_millis(1));
        m.record_frame(Duration::from_millis(1));
        assert_eq!(m.input_to_pixel().count, 1);
        let p50 = m.input_to_pixel().p50.expect("one measurement");
        assert!(
            p50 < 20.0,
            "the older mark was reported: {p50:.1} ms, and the two marks were 29 ms apart"
        );
    }

    #[test]
    fn the_memory_detail_adds_up_and_is_smaller_than_the_rss() {
        // The three numbers come from one file and have to agree with each other: PSS is a
        // **subset** of RSS by construction (it is RSS with shared pages divided), and the
        // anonymous part is a subset of that. A number that broke those relations would make
        // the whole breakdown a set of unrelated figures.
        //
        // ## Why Windows asserts the documented behaviour instead
        //
        // This test ran on Windows and failed with *"the memory breakdown is
        // unavailable"* — which is `memory_detail()` returning `None`, and `None` is
        // the **deliberate** answer. The three fields are
        // `/proc/self/smaps_rollup` quantities:
        //
        // | field | meaning | a Windows equivalent? |
        // |---|---|---|
        // | `pss_bytes` | proportional set size — RSS with shared pages divided between the processes holding them | **no.** `GetProcessMemoryInfo` reports `WorkingSetSize`, which **is** RSS. Putting it in the PSS field would make `pss <= rss` an identity and put the number a person already has in the field whose whole job is to say what RSS is made of |
        // | `pss_anon_bytes` | the anonymous part of the PSS | **no.** Windows does not expose a shared/private split of the working set through any documented, cheap call — `QueryWorkingSetEx` can enumerate pages but is neither documented for this nor cheap |
        // | `private_bytes` | resident private pages, clean and dirty | **no.** `PrivateUsage` is the process's *commit charge*, which counts reserved-and-committed pages whether or not they are resident. It is a different measurement under the same name |
        //
        // So filling the three fields from `PROCESS_MEMORY_COUNTERS_EX` would not
        // implement the breakdown, it would **rename** three differently-defined
        // numbers, and the one relation this test exists to protect — PSS is a
        // subset of RSS — would become unfalsifiable. `memory_detail`'s own
        // doc comment says it: *"reporting `None` says 'not measured here' rather
        // than inventing an equivalent."*
        //
        // What is asserted off Linux is therefore the **decision**, not a skip: the
        // breakdown is absent, and the overlay says so instead of printing a
        // number.
        // Each platform asserts what is true **of that platform**, behind `#[cfg]`
        // rather than behind an `assert!` over `cfg!`: an assertion over a
        // compile-time constant is folded away at compile time, so it reads like
        // a check while deciding nothing at run time — which is what clippy's
        // `assertions_on_constants` says, and it was right.
        #[cfg(target_os = "linux")]
        {
            let detail = memory_detail().expect(
                "the breakdown reads /proc/self/smaps_rollup and this is Linux, so it is \
                 here; without it an over-budget RSS cannot be explained by anything \
                 but the raw total",
            );
            let rss = detail.rss_bytes;
            assert!(detail.pss_bytes > 0, "PSS is zero: {detail:?}");
            assert!(
                detail.pss_bytes <= rss,
                "PSS ({}) is larger than RSS ({rss}); PSS is RSS with shared pages \
                 divided between the processes that hold them, so it cannot exceed it",
                detail.pss_bytes
            );
            assert!(
                detail.pss_anon_bytes <= detail.pss_bytes,
                "the anonymous part ({}) is larger than the whole PSS ({})",
                detail.pss_anon_bytes,
                detail.pss_bytes
            );
            assert!(
                detail.private_bytes <= detail.pss_bytes,
                "private pages ({}) exceed PSS ({})",
                detail.private_bytes,
                detail.pss_bytes
            );
        }

        #[cfg(not(target_os = "linux"))]
        {
            assert!(
                memory_detail().is_none(),
                "this platform has no `smaps_rollup`, so a breakdown here means a set \
                 of differently-defined numbers wearing the same three names"
            );
            // The overlay's answer to "no breakdown here" is to print **no pss row
            // at all** — `overlay_lines` pushes one only when `memory_detail()` is
            // `Some` — and that is the decision worth pinning: a row of zeroes in
            // the same column as the real numbers reads as a measurement of zero.
            let lines = overlay_lines(&Metrics::new());
            assert!(
                !lines.iter().any(|l| l.starts_with("pss ")),
                "the overlay invented a breakdown on a platform that has none: {lines:?}"
            );
        }
    }

    #[test]
    fn the_rss_line_says_when_the_ratio_is_shared_text() {
        // A ratio near 1 means almost everything this process shows is its own; near 0.1
        // means it is mostly library text another process also holds. The overlay says which,
        // because "151 MiB" alone sends a reader hunting in the wrong place.
        let all_ours = MemoryDetail {
            rss_bytes: 105,
            pss_bytes: 100,
            pss_anon_bytes: 90,
            private_bytes: 95,
        };
        let line = all_ours.line();
        assert!(line.contains("rss/pss 1.05"), "{line}");
    }

    #[test]
    fn bytes_are_formatted_in_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        assert_eq!(format_bytes(60 * 1024 * 1024), "60.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GiB");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rss_is_readable_here_from_one_sample() {
        let Some(rss) = rss_bytes() else {
            panic!("RSS could not be read on this platform, so the memory row is unmeasurable");
        };
        assert!(rss > 0, "RSS is zero");
        // VmRSS and statm are separate kernel snapshots. Under parallel UI tests, allocator
        // activity can legitimately change resident pages between those reads. The sampler's
        // contract is that one VmRSS snapshot parses to a positive byte count; comparing it
        // with a later statm snapshot makes the test race with unrelated allocations.
    }

    #[test]
    fn the_process_clock_is_captured_once_and_does_not_move() {
        // Two asks in a row must be the **same** instant, or a window that drew 300 frames
        // would report 300 different start times and the first-frame number would be
        // whichever one happened to be largest.
        let a = process_start();
        let b = process_start();
        assert_eq!(a, b, "the process clock moved between two reads");
        // And it is in the past: a process that has been running to reach this line has
        // taken **some** time. This is the check that would fail if `process_start()`
        // returned `Instant::now()` every time — the mutation that makes every first-frame
        // measurement zero, which passes a `< 300 ms` bound.
        std::thread::sleep(std::time::Duration::from_millis(2));
        assert!(
            process_start().elapsed() >= std::time::Duration::from_millis(2),
            "the process clock reports no elapsed time, so it is being re-taken per call"
        );
    }

    #[test]
    fn an_unmeasured_number_is_null_and_not_zero() {
        // The gate compares against a bound. `0.0` passes a `< 16 ms` bound, so a window
        // that never drew would be reported as **faster than the budget** — which is the
        // one thing a performance gate must never say.
        let r = Report::of(&Metrics::new(), None, None);
        let json = r.to_json();
        assert!(json.contains("\"first_frame_ms\": null"), "{json}");
        assert!(json.contains("\"p95\": null"), "{json}");
        assert!(json.contains("\"count\": 0"), "{json}");
        // `rss_bytes` is the one field that is **not** null here, because `/proc` answers it
        // on Linux. Asserting it is null would fail on Linux
        // and pass on a platform where RSS cannot be read — the assertion would
        // really be about "this platform", while its name says "unmeasured", and the two are
        // not the same property. What has to hold everywhere is that it is either `null` or
        // a **positive** number.
        let rss_line = json
            .lines()
            .find(|l| l.contains("\"rss_bytes\""))
            .expect("the report has an rss line");
        // Either `null` or a positive number, and nothing else. Written as a shape check
        // rather than as two contradictory assertions so that it says what it means: the
        // condition `contains("null") || ends_with("null") == false` would be true
        // for **every** line — a line containing "null" satisfies the left side and a line
        // not containing it satisfies the right — so it asserted nothing at all.
        let is_null = rss_line.contains("null");
        let is_number = rss_line
            .split(':')
            .nth(1)
            .map(|v| v.trim().trim_end_matches(',').parse::<u64>().is_ok())
            .unwrap_or(false);
        assert!(
            is_null || is_number,
            "the rss field is neither null nor a number: `{rss_line}`"
        );
        if let Some(value) = rss_line
            .split(':')
            .nth(1)
            .map(|v| v.trim().trim_end_matches(','))
            .and_then(|v| v.parse::<u64>().ok())
        {
            assert!(value > 0, "RSS reported as zero: {rss_line}");
        }
        // The decimal-point check stays, and it is the one that matters: no **float** field
        // may be `0.000`, because that is the shape a missing measurement would take if it
        // were defaulted.
        assert!(
            !json.contains(": 0.000"),
            "a zero-decimal number is standing in for a missing measurement: {json}"
        );
    }

    #[test]
    fn a_measured_number_is_a_number_and_the_counts_are_not_missing() {
        let mut m = Metrics::new();
        m.record_frame(Duration::from_millis(4));
        m.record_frame(Duration::from_millis(9));
        m.record_failed_frame();
        let r = Report::of(
            &m,
            Some(Duration::from_millis(123)),
            Some("the surface is gone"),
        );
        let json = r.to_json();
        assert!(json.contains("\"frames\": 2"), "{json}");
        assert!(json.contains("\"frames_failed\": 1"), "{json}");
        assert!(json.contains("\"p95\": 9.000"), "{json}");
        assert!(json.contains("\"first_frame_ms\": 123.000"), "{json}");
        assert!(
            json.contains("\"last_render_error\": \"the surface is gone\""),
            "{json}"
        );
    }

    fn python_command() -> std::process::Command {
        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut command = std::process::Command::new("python");
        #[cfg(windows)]
        hide_console(&mut command);
        command
    }

    #[cfg(windows)]
    fn hide_console(command: &mut std::process::Command) {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    fn python_works() -> bool {
        python_command()
            .args(["-c", "print(1)"])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[test]
    fn the_json_is_parseable_by_something_that_is_not_this_program() {
        // `python -c "import json"` — the gate is Python, and a JSON file that only Rust
        // can read is not a contract. This test runs the same parser the gate runs.
        let mut m = Metrics::new();
        m.record_frame(Duration::from_millis(2));
        let json = Report::of(
            &m,
            Some(Duration::from_millis(7)),
            Some("a \"quoted\" \\ error"),
        )
        .to_json();
        let dir = std::env::temp_dir().join(format!("emuterra-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let path = dir.join("report.json");
        Report::of(
            &m,
            Some(Duration::from_millis(7)),
            Some("a \"quoted\" \\ error"),
        )
        .write(&path)
        .expect("the report is written");
        let out = python_command()
            .arg("-c")
            .arg(
                "import json,sys; d=json.load(open(sys.argv[1])); \
                 print(d['frames'], d['frame_ms']['p95'], d['last_render_error'])",
            )
            .arg(&path)
            .output();
        let _ = std::fs::remove_dir_all(&dir);
        // `python` may not exist, and in minimal environments. The claim of this
        // test is "something that is **not this program** can parse the report",
        // and it needs a second parser to make it. Without one there is no second
        // opinion available on that machine, so the test says so and makes no
        // claim.
        //
        // It used to `expect("python runs on this machine")`, and on the Windows
        // runner that printed two screens of the Microsoft Store's *"Python was not
        // found"* text, which is a **failure that looks like a JSON bug**.
        //
        // Asking "did it start?" is not enough either. The Store's execution alias
        // is a **stub that starts, prints that text and exits non-zero**, so the
        // a skip that only asks that would not fire and the assertion below would fail
        // anyway. Hence the probe: a Python that cannot run `print(1)` is not a
        // Python, whatever the operating system says its name resolves to.
        if !python_works() {
            eprintln!(
                "skipping: `python` is not available here. The claim needs a parser that \
                 is not this program; where there is none, there is no second opinion to ask."
            );
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let Ok(out) = out else {
            eprintln!(
                "skipping: `python` could not be started at all. The claim needs a parser \
                 that is not this program; where there is none, there is no second opinion \
                 to ask."
            );
            return;
        };
        assert!(
            out.status.success(),
            "python could not parse the report: {}\n{json}\n{}",
            String::from_utf8_lossy(&out.stderr),
            json
        );
        // Python prints a float in its **shortest** form, so the file's `2.000` comes back
        // as `2.0`. Expecting `2.000` would fail; the file is
        // right and that expectation would not be — a JSON number carries no trailing zeros, and
        // insisting on them would be asserting on the formatter rather than on the
        // contract.
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "1 2.0 a \"quoted\" \\ error"
        );
    }

    #[test]
    fn the_report_carries_the_prompt_events() {
        use crate::prompt_watch::{PromptKind, PromptTimes};
        let empty = Report::of(&Metrics::new(), None, None).to_json();
        assert!(empty.contains("\"prompt_events\": []"), "{empty}");
        assert!(empty.contains("\"pane_scrollback\": []"), "{empty}");
        let panes = Report::of(&Metrics::new(), None, None)
            .with_pane_scrollback(vec![("web-1".to_string(), 50_000, 123)])
            .to_json();
        assert!(
            panes.contains("{\"session\": \"web-1\", \"lines\": 50000, \"bytes\": 123}"),
            "{panes}"
        );
        let json = Report::of(&Metrics::new(), None, None)
            .with_prompt_events(vec![(
                "web-1".to_string(),
                PromptTimes {
                    kind: PromptKind::Quiet,
                    connected_ms: 12.5,
                    first_output_ms: 20.0,
                    prompt_ms: 21.0,
                    presented_ms: 30.25,
                },
            )])
            .to_json();
        assert!(json.contains("\"session\": \"web-1\""), "{json}");
        assert!(json.contains("\"kind\": \"quiet\""), "{json}");
        assert!(json.contains("\"presented_ms\": 30.250"), "{json}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_report_carries_the_breakdown_beside_the_total() {
        // The breakdown travels with it so the reader is not left with a total and a guess.
        let json = Report::of(&Metrics::new(), None, None).to_json();
        assert!(json.contains("\"pss_bytes\":"), "{json}");
        assert!(json.contains("\"pss_anon_bytes\":"), "{json}");
        assert!(json.contains("\"private_bytes\":"), "{json}");
        // And python must still be able to read the three new keys: a report the gate cannot
        // parse is a report nobody gets.
        let v = json_value(&json, "pss_bytes").expect("pss_bytes is a number");
        assert!(v > 0, "pss_bytes is {v}");
    }

    /// The integer value of a top-level JSON key, via `python` — the parser the gate uses.
    #[cfg(target_os = "linux")]
    fn json_value(json: &str, key: &str) -> Option<i64> {
        let dir = std::env::temp_dir().join(format!("emuterra-val-{}-{key}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join("r.json");
        std::fs::write(&path, json).ok()?;
        let out = python_command()
            .arg("-c")
            .arg(format!(
                "import json,sys; print(json.load(open(sys.argv[1]))['{key}'])"
            ))
            .arg(&path)
            .output()
            .ok()?;
        let _ = std::fs::remove_dir_all(&dir);
        if !out.status.success() {
            return None;
        }
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    }

    #[test]
    fn the_grid_is_a_pair_or_null_and_never_a_zero() {
        // `ci/mouse-demo.sh` reads this to check that a splitter drag reached the child,
        // so a window that never sized its grid must **not** report `0 × 0` — that would
        // read as a grid of no columns, and a script comparing two of them would report
        // "nothing changed" for a window that changed a great deal.
        let no_grid = Report::of(&Metrics::new(), None, None);
        assert_eq!(no_grid.grid, None);
        assert!(
            no_grid.to_json().contains("\"grid\": null"),
            "{}",
            no_grid.to_json()
        );

        let sized = Report::of(&Metrics::new(), None, None).with_grid(120, 35);
        assert_eq!(sized.grid, Some((120, 35)));
        assert!(
            sized
                .to_json()
                .contains("\"grid\": {\"cols\": 120, \"rows\": 35}"),
            "{}",
            sized.to_json()
        );

        assert_eq!(no_grid.with_grid(0, 0).grid, None, "0 x 0 is not a size");
    }

    #[cfg(windows)]
    #[test]
    fn python_helper_has_no_console_window() {
        use std::process::Command;

        let mut command = Command::new("python");
        command.args(["-c", "import time; time.sleep(1.5)"]);
        hide_console(&mut command);
        let mut child = command.spawn().expect("start Python helper");
        std::thread::sleep(Duration::from_millis(100));
        let has_window = has_console_window(child.id());
        child.kill().expect("stop Python helper");
        child.wait().expect("reap Python helper");
        assert!(
            !has_window,
            "the test helper must not own a ConsoleWindowClass window"
        );
    }

    #[cfg(windows)]
    fn has_console_window(pid: u32) -> bool {
        use core::ffi::c_void;

        type Hwnd = *mut c_void;
        type Lparam = isize;
        type Bool = i32;
        type Callback = Option<unsafe extern "system" fn(Hwnd, Lparam) -> Bool>;

        #[link(name = "user32")]
        unsafe extern "system" {
            fn EnumWindows(callback: Callback, lparam: Lparam) -> Bool;
            fn GetWindowThreadProcessId(window: Hwnd, process_id: *mut u32) -> u32;
            fn GetClassNameW(window: Hwnd, class_name: *mut u16, max_count: i32) -> i32;
        }

        struct Search {
            pid: u32,
            found: bool,
        }

        unsafe extern "system" fn visit(window: Hwnd, lparam: Lparam) -> Bool {
            // SAFETY: lparam points to the live Search on the caller's stack; EnumWindows
            // invokes this callback synchronously and does not retain the pointer.
            let search = unsafe { &mut *(lparam as *mut Search) };
            let mut owner = 0;
            // SAFETY: both output locations are valid for the duration of the call.
            unsafe { GetWindowThreadProcessId(window, &mut owner) };
            let mut class_name = [0u16; 64];
            // SAFETY: the buffer is writable for its declared element count.
            let len =
                unsafe { GetClassNameW(window, class_name.as_mut_ptr(), class_name.len() as i32) };
            if owner == search.pid
                && String::from_utf16_lossy(&class_name[..len.max(0) as usize])
                    == "ConsoleWindowClass"
            {
                search.found = true;
                0
            } else {
                1
            }
        }

        let mut search = Search { pid, found: false };
        // SAFETY: search lives for the synchronous EnumWindows call; visit only reads and writes
        // that value and calls user32 with valid window and buffer arguments.
        unsafe { EnumWindows(Some(visit), &mut search as *mut Search as Lparam) };
        search.found
    }

    #[test]
    fn the_report_names_the_glyph_atlas_or_says_it_has_none() {
        // A report that does not know says `null`, because `0` would read as
        // "an atlas of no bytes" and pass every bound.
        let none = Report::of(&Metrics::new(), None, None);
        assert_eq!(none.atlas, None, "a report with no atlas has none");
        assert!(
            none.to_json().contains("\"atlas\": null"),
            "the JSON says so too: {}",
            none.to_json()
        );

        let with = Report::of(&Metrics::new(), None, None).with_atlas(2048, 1);
        let atlas = with.atlas.expect("the atlas is named");
        assert_eq!(atlas.dim, 2048);
        assert_eq!(atlas.textures, 1);
        assert_eq!(
            atlas.bytes,
            2048 * 2048,
            "the texture is dim × dim R8: one byte per pixel"
        );
        let json = with.to_json();
        assert!(
            json.contains("\"atlas\": {\"dim\": 2048, \"textures\": 1, \"bytes\": 4194304}"),
            "the JSON carries the atlas: {json}"
        );
    }

    #[test]
    fn a_report_that_cannot_be_written_says_so() {
        // A metrics file that was never written is a measurement that never happened,
        // and a caller that cannot tell the two apart will report "0 ms" for a window
        // that never opened.
        //
        // **The unwritable path is a regular FILE used as a directory**, and that is
        // the only construction that fails on every platform: using
        // `/proc/definitely/not/a/directory/r.json` would be correct on Linux and
        // **not** on Windows: `/proc` there is an ordinary directory that can be
        // created, so the write would succeed and the test fail on the runner with
        //
        //     writing under /proc succeeded: ()
        //
        // A file where a directory has to be is `ENOTDIR` on Unix and
        // `ERROR_PATH_NOT_FOUND` on Windows, and `create_dir_all` in `write` fails
        // on it too — which is the branch worth testing, since that is the call that
        // has to report the fault.
        let blocker = std::env::temp_dir().join(format!(
            "emuterra-not-a-directory-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&blocker, b"this is a file, not a directory")
            .expect("the blocking file is created");
        let under = blocker.join("r.json");

        let r = Report::of(&Metrics::new(), None, None);
        let err = r
            .write(&under)
            .expect_err("writing under a regular file succeeded");
        assert!(
            !err.to_string().is_empty(),
            "a failed write reported no reason, which is the same as reporting success"
        );
        // The file the caller asked for must not exist afterwards: a write that
        // reports a fault and leaves a file behind has still lied about one of the
        // two.
        assert!(
            !under.exists(),
            "the write reported {err} and left a file at {}",
            under.display()
        );

        let _ = std::fs::remove_file(&blocker);
    }

    #[test]
    fn the_overlay_says_when_it_is_over_budget_and_not_only_when_it_is_under() {
        let mut fast = Metrics::new();
        for _ in 0..20 {
            fast.record_frame(Duration::from_millis(4));
        }
        let lines = overlay_lines(&fast);
        assert!(
            lines.iter().any(|l| l.contains("within")),
            "a 4 ms frame reported nothing about the 16 ms budget: {lines:?}"
        );

        let mut slow = Metrics::new();
        for _ in 0..20 {
            slow.record_frame(Duration::from_millis(40));
        }
        let lines = overlay_lines(&slow);
        assert!(
            lines.iter().any(|l| l.contains("**OVER**")),
            "a 40 ms frame was reported as within budget: {lines:?}"
        );
    }

    #[test]
    fn the_overlay_shows_a_sample_count_so_a_wrapped_ring_is_visible() {
        let mut m = Metrics::new();
        for _ in 0..5 {
            m.record_frame(Duration::from_millis(1));
        }
        assert!(
            overlay_lines(&m).iter().any(|l| l == "frames 5"),
            "an unwrapped ring should say so plainly: {:?}",
            overlay_lines(&m)
        );
        for _ in 0..WINDOW {
            m.record_frame(Duration::from_millis(1));
        }
        assert!(
            overlay_lines(&m)
                .iter()
                .any(|l| l == &format!("frames {} (last {})", WINDOW + 5, WINDOW)),
            "a wrapped ring should say that its numbers are a sample: {:?}",
            overlay_lines(&m)
        );
    }

    /// **The overlay shows the animation's cost**: one row carries the time a
    /// drawn frame spent in motion and the number of animations that were running
    /// — fed from the frame-timing path (`Metrics::record_motion`), not from a
    /// second clock.
    #[test]
    fn the_overlay_shows_the_animations_cost() {
        // A window that never animated: the row stands, and says so plainly.
        let fresh = overlay_lines(&Metrics::new());
        assert!(
            fresh
                .iter()
                .any(|l| l.contains("motion") && l.contains("animations 0")),
            "a fresh window shows no motion row with nothing running: {fresh:?}"
        );

        // A window whose frames paid for motion: the row names the sample and
        // the count, on one line.
        let mut m = Metrics::new();
        for _ in 0..3 {
            m.record_frame(Duration::from_millis(1));
            m.record_motion(Duration::from_micros(120), 2);
        }
        let lines = overlay_lines(&m);
        let line = lines
            .iter()
            .find(|l| l.contains("motion"))
            .expect("the overlay has no motion row at all");
        assert!(
            line.contains("animations 2") && line.contains("ms") && line.contains("n=3"),
            "the motion row does not say what the animation cost: {line}"
        );
        // The frame row and the motion row are **different** rows: an overlay
        // that folded the two would say nothing about what the motion was worth.
        assert_ne!(
            line,
            &m.frame_time().line("frame"),
            "the motion row is the frame row wearing another label"
        );
    }
}
