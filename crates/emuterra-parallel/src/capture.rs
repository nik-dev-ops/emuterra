//! The **output capture** of a parallel run.
//!
//! ## What a capture holds
//!
//! Two things, kept **apart**: the **stdout** and the **stderr** of one
//! task. A run that merges them is a run whose error messages cannot be told
//! from its output, and the error is the reason the person ran it at all.
//!
//! ## The three rules that are decisions
//!
//! * **The head and the tail.** The output of a command is captured into
//!   `parallel.output_limit_bytes` as the **first half** and the **last half**,
//!   with a `… N bytes omitted …` marker between them. The end of a failing
//!   command is usually where the error is, and the beginning is usually
//!   where the context is; the middle is the part nobody reads.
//! * **The omitted bytes are counted.** The marker says **how many** were
//!   dropped, so a row that shows half of an output says so — a capture that
//!   silently lost the middle is a capture that lies.
//! * **`collect_stdout = false` keeps the stderr and the status.** The
//!   stdout of a task is then not captured at all: the row carries the exit
//!   code and the error output, and the (possibly enormous) output of a
//!   command that prints a megabyte is not held in memory for nothing.
//!
//! ## The limit
//!
//! The limit is the cap on **one stream** of **one task**, and it is applied
//! to the head and the tail together: a stream holds at most `limit` bytes
//! (`limit / 2` at the head and the rest at the tail). The two streams of a
//! task are captured apart, so a task whose command writes to both may hold
//! twice the limit — the schema's own wording is *"output limit per host"*,
//! and the two are the same rule seen from two sides.
//!
//! A limit of **zero** means **no limit** — the same convention as
//! `parallel.default_timeout_ms`, whose own description says *"0 = no
//! timeout"*.
//!
//! ## Sans-IO
//!
//! Nothing here opens a socket, reads a clock, spawns a thread or touches a
//! file. The capture is a function of the bytes it was given.

use crate::scheduler::OutputSink;

/// Which stream a piece of output came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// The command's **standard output**.
    Stdout,
    /// The command's **standard error**.
    Stderr,
}

/// The marker that stands between the head and the tail.
///
/// The text is **one** function, so the capture and the test that reads it
/// cannot disagree about what a cut output says.
pub fn omitted_marker(omitted: u64) -> String {
    format!("… {omitted} bytes omitted …")
}

/// One stream's captured bytes: the head, the tail, and what was left out.
///
/// The head is filled first and is **never** dropped — it is the part that
/// says what the command was doing. The tail keeps the **last** bytes and
/// drops the oldest ones as the stream grows, so the end of a failing
/// command is always there.
#[derive(Debug, Clone)]
struct StreamCapture {
    /// The first bytes of the stream.
    head: Vec<u8>,
    /// The last bytes of the stream.
    tail: Vec<u8>,
    /// How many bytes the stream carried in all.
    seen: u64,
    /// How many bytes the head may hold.
    head_cap: usize,
    /// How many bytes the tail may hold.
    tail_cap: usize,
}

impl StreamCapture {
    /// A capture with a limit — zero means **no limit**.
    fn new(limit: usize) -> Self {
        let (head_cap, tail_cap) = if limit == 0 {
            (usize::MAX, 0)
        } else {
            (limit / 2, limit - limit / 2)
        };
        Self {
            head: Vec::new(),
            tail: Vec::new(),
            seen: 0,
            head_cap,
            tail_cap,
        }
    }

    /// Take the bytes into the capture.
    fn push(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.seen += bytes.len() as u64;
        if self.head.len() < self.head_cap {
            let room = self.head_cap - self.head.len();
            let take = room.min(bytes.len());
            self.head.extend_from_slice(&bytes[..take]);
            let rest = &bytes[take..];
            if rest.is_empty() {
                return;
            }
            self.push_tail(rest);
            return;
        }
        self.push_tail(bytes);
    }

    /// Take the bytes into the tail, dropping the oldest ones.
    fn push_tail(&mut self, bytes: &[u8]) {
        if self.tail_cap == 0 {
            return;
        }
        self.tail.extend_from_slice(bytes);
        if self.tail.len() > self.tail_cap {
            let excess = self.tail.len() - self.tail_cap;
            self.tail.drain(..excess);
        }
    }

    /// How many bytes were left out.
    fn omitted(&self) -> u64 {
        let held = (self.head.len() + self.tail.len()) as u64;
        self.seen.saturating_sub(held)
    }

    /// The captured text — the head, the marker, the tail.
    fn text(&self) -> String {
        let omitted = self.omitted();
        let mut out = String::new();
        out.push_str(&String::from_utf8_lossy(&self.head));
        if omitted > 0 {
            out.push('\n');
            out.push_str(&omitted_marker(omitted));
            out.push('\n');
        }
        out.push_str(&String::from_utf8_lossy(&self.tail));
        out
    }
}

/// The captured output of one task.
///
/// The two streams are **apart**, and the stdout is captured only when the
/// person asked for it (`parallel.collect_stdout`).
#[derive(Debug, Clone)]
pub struct Capture {
    /// The cap on one stream, in bytes — zero means no limit.
    limit: usize,
    /// Whether the stdout is captured at all.
    collect_stdout: bool,
    /// The command's standard output.
    stdout: StreamCapture,
    /// The command's standard error.
    stderr: StreamCapture,
}

impl Capture {
    /// A capture with a limit and the person's choice about the stdout.
    pub fn new(limit: usize, collect_stdout: bool) -> Self {
        Self {
            limit,
            collect_stdout,
            stdout: StreamCapture::new(limit),
            stderr: StreamCapture::new(limit),
        }
    }

    /// The cap on one stream, in bytes.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Whether the stdout is captured at all.
    pub fn collects_stdout(&self) -> bool {
        self.collect_stdout
    }

    /// Take the command's standard output into the capture.
    ///
    /// Nothing is kept when `collect_stdout` is off — and the bytes are not
    /// counted either, because a capture that dropped them on purpose has
    /// omitted nothing.
    pub fn push_stdout(&mut self, bytes: &[u8]) {
        if !self.collect_stdout {
            return;
        }
        self.stdout.push(bytes);
    }

    /// Take the command's standard error into the capture.
    pub fn push_stderr(&mut self, bytes: &[u8]) {
        self.stderr.push(bytes);
    }

    /// The captured standard output.
    pub fn stdout(&self) -> String {
        self.stdout.text()
    }

    /// The captured standard error.
    pub fn stderr(&self) -> String {
        self.stderr.text()
    }

    /// How many bytes of the standard output were left out.
    pub fn omitted_stdout(&self) -> u64 {
        self.stdout.omitted()
    }

    /// How many bytes of the standard error were left out.
    pub fn omitted_stderr(&self) -> u64 {
        self.stderr.omitted()
    }

    /// How many bytes were left out of both streams.
    pub fn omitted_bytes(&self) -> u64 {
        self.omitted_stdout() + self.omitted_stderr()
    }
}

impl OutputSink for Capture {
    fn stdout(&mut self, bytes: &[u8]) {
        self.push_stdout(bytes);
    }

    fn stderr(&mut self, bytes: &[u8]) {
        self.push_stderr(bytes);
    }
}
