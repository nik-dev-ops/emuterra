//! The machine-readable **"the shell prompt is visible"** signal.
//!
//! `docs/budgets.md`'s `gui_bookmark_click_lan` row is "bookmark click to a
//! visible shell prompt", and a harness cannot read pixels to find out when
//! that happened. The window says it itself: one [`PromptWatch`] per session
//! records the moments below, and the metrics report (`--metrics`) carries
//! them as `prompt_events`.
//!
//! ## What "prompt visible" means
//!
//! 1. **`shell_mark`** — the remote shell has shell integration and printed
//!    `OSC 133 ; B` (the end of the prompt, `ESC ] 133 ; B`). That is a fact
//!    the shell states about itself, so it is preferred.
//! 2. **`quiet`** — otherwise: the first output followed by [`QUIET`] with no
//!    more output. A shell that printed its banner and is waiting for a line
//!    looks exactly like that. It is a heuristic and the report says so.
//!
//! The event is **complete** when a frame has been **presented** after the
//! last output that made the prompt (the frame that actually shows it).
//!
//! ## Time
//!
//! Every method takes the `Instant` it happened at, so the unit tests drive a
//! fake clock and the window passes `Instant::now()`.
//!
//! ## What is not here
//!
//! The TCP connect and the authentication happen inside the connector's
//! thread, which hands the window one finished session; the window sees
//! `connected` as one moment (TCP + key exchange + auth + PTY + shell start).

use std::time::{Duration, Instant};

/// How long the output must be silent for the fallback to call it a prompt.
pub const QUIET: Duration = Duration::from_millis(100);

/// The bytes that end a prompt in the shell-integration protocol.
const PROMPT_END: &[u8] = b"\x1b]133;B";

/// Which rule decided that the prompt was visible.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    /// The shell sent `OSC 133 ; B`.
    ShellMark,
    /// First output, then [`QUIET`] of silence.
    Quiet,
}

impl PromptKind {
    /// The word the report uses.
    pub fn name(self) -> &'static str {
        match self {
            PromptKind::ShellMark => "shell_mark",
            PromptKind::Quiet => "quiet",
        }
    }
}

/// The finished measurement of one session, all in milliseconds from `opened`.
#[derive(Clone, Debug, PartialEq)]
pub struct PromptTimes {
    /// How the prompt was recognised.
    pub kind: PromptKind,
    /// The connector returned a session (TCP, key exchange, auth, PTY, shell).
    pub connected_ms: f64,
    /// The first byte of the shell's output was parsed.
    pub first_output_ms: f64,
    /// The moment the output that is the prompt arrived.
    pub prompt_ms: f64,
    /// The first frame presented after it.
    pub presented_ms: f64,
}

/// One session's watch.
#[derive(Clone, Debug)]
pub struct PromptWatch {
    opened: Instant,
    connected: Option<Instant>,
    first_output: Option<Instant>,
    last_output: Option<Instant>,
    mark: Option<Instant>,
    /// The first frame presented since the last output.
    frame_since_output: Option<Instant>,
    /// The tail of the previous chunk, so a sequence split across reads is
    /// still found.
    carry: Vec<u8>,
    done: bool,
}

impl PromptWatch {
    /// Starts at the moment the open was requested (the IPC request's arrival
    /// or the click handler: both call `start_connecting_target`).
    pub fn new(opened: Instant) -> Self {
        Self {
            opened,
            connected: None,
            first_output: None,
            last_output: None,
            mark: None,
            frame_since_output: None,
            carry: Vec::new(),
            done: false,
        }
    }

    /// The connector handed the window a session.
    pub fn connected(&mut self, at: Instant) {
        self.connected.get_or_insert(at);
    }

    /// Bytes of the shell's output were parsed at `at`.
    pub fn output(&mut self, at: Instant, bytes: &[u8]) {
        if self.done || bytes.is_empty() {
            return;
        }
        self.first_output.get_or_insert(at);
        self.last_output = Some(at);
        self.frame_since_output = None;
        if self.mark.is_none() {
            let mut joined = std::mem::take(&mut self.carry);
            joined.extend_from_slice(bytes);
            if joined.windows(PROMPT_END.len()).any(|w| w == PROMPT_END) {
                self.mark = Some(at);
            } else {
                let keep = PROMPT_END.len() - 1;
                let from = joined.len().saturating_sub(keep);
                self.carry = joined[from..].to_vec();
            }
        }
    }

    /// A frame was presented at `at`.
    pub fn frame_presented(&mut self, at: Instant) {
        if !self.done && self.last_output.is_some() {
            self.frame_since_output.get_or_insert(at);
        }
    }

    /// Asks whether the measurement is complete at `now`.
    ///
    /// Returns the times once, then `None` forever.
    pub fn poll(&mut self, now: Instant) -> Option<PromptTimes> {
        if self.done {
            return None;
        }
        let first = self.first_output?;
        let (kind, prompt) = match self.mark {
            Some(at) => (PromptKind::ShellMark, at),
            None => {
                let last = self.last_output?;
                if now.saturating_duration_since(last) < QUIET {
                    return None;
                }
                (PromptKind::Quiet, last)
            }
        };
        let presented = self.frame_since_output?;
        self.done = true;
        let ms = |t: Instant| t.saturating_duration_since(self.opened).as_secs_f64() * 1000.0;
        Some(PromptTimes {
            kind,
            connected_ms: self.connected.map_or(0.0, ms),
            first_output_ms: ms(first),
            prompt_ms: ms(prompt),
            presented_ms: ms(presented),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn a_shell_mark_is_the_prompt_without_waiting() {
        let t0 = Instant::now();
        let mut w = PromptWatch::new(t0);
        w.connected(at(t0, 30));
        w.output(at(t0, 40), b"Welcome\r\n");
        assert!(w.poll(at(t0, 41)).is_none());
        w.output(at(t0, 45), b"\x1b]133;A\x07\x1b]133;B\x07$ ");
        w.frame_presented(at(t0, 50));
        let got = w.poll(at(t0, 50)).expect("complete");
        assert_eq!(got.kind, PromptKind::ShellMark);
        assert_eq!(got.connected_ms, 30.0);
        assert_eq!(got.first_output_ms, 40.0);
        assert_eq!(got.prompt_ms, 45.0);
        assert_eq!(got.presented_ms, 50.0);
        assert!(w.poll(at(t0, 500)).is_none(), "reported once");
    }

    #[test]
    fn a_mark_split_across_two_reads_is_found() {
        let t0 = Instant::now();
        let mut w = PromptWatch::new(t0);
        w.output(at(t0, 10), b"x\x1b]13");
        w.output(at(t0, 11), b"3;B\x07$ ");
        w.frame_presented(at(t0, 12));
        assert_eq!(w.poll(at(t0, 12)).unwrap().kind, PromptKind::ShellMark);
    }

    #[test]
    fn without_a_mark_the_prompt_is_the_output_followed_by_quiet() {
        let t0 = Instant::now();
        let mut w = PromptWatch::new(t0);
        w.output(at(t0, 40), b"banner\r\n");
        w.frame_presented(at(t0, 45));
        // Not quiet long enough yet.
        assert!(w.poll(at(t0, 100)).is_none());
        w.output(at(t0, 110), b"user@host:~$ ");
        w.frame_presented(at(t0, 115));
        assert!(
            w.poll(at(t0, 200)).is_none(),
            "output 90 ms ago is not quiet"
        );
        let got = w.poll(at(t0, 215)).expect("100 ms of silence");
        assert_eq!(got.kind, PromptKind::Quiet);
        assert_eq!(got.prompt_ms, 110.0);
        assert_eq!(got.presented_ms, 115.0, "the frame after the last output");
    }

    #[test]
    fn nothing_is_reported_before_a_frame_shows_the_prompt() {
        let t0 = Instant::now();
        let mut w = PromptWatch::new(t0);
        w.output(at(t0, 10), b"\x1b]133;B\x07");
        assert!(w.poll(at(t0, 500)).is_none());
        w.frame_presented(at(t0, 501));
        assert!(w.poll(at(t0, 501)).is_some());
    }

    #[test]
    fn a_frame_before_any_output_does_not_count() {
        let t0 = Instant::now();
        let mut w = PromptWatch::new(t0);
        w.frame_presented(at(t0, 5));
        w.output(at(t0, 10), b"$ ");
        assert!(
            w.poll(at(t0, 300)).is_none(),
            "the frame predates the output"
        );
    }
}
