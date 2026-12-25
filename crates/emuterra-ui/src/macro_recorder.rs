//! The **macro recorder** and its **secret guard**.
//!
//! ## What the recorder is
//!
//! A recorder is a **state machine over the input of one pane**. It is told
//! what the terminal would have received (the **bytes**) and what the mouse did
//! (a **gesture** at a cell), and it answers with the **steps** of a macro.
//!
//! Two rules make the recording worth keeping:
//!
//! 1. **The bytes, and not the keys**. What is stored is what the terminal
//!    would have received, so a **layout change does not change the playback**
//!    — a `Ctrl+Shift+P` pressed on one machine is the same three bytes on
//!    another, and a window that is resized does not move a gesture. A gesture
//!    is a **cell**, not a pixel, for the same reason.
//! 2. **The recorder never records a secret it can see**. The rules are below,
//!    and they are the reason this module is not a "just append the bytes"
//!    loop.
//!
//! ## The secret guard
//!
//! * **(1) Input to a modal panel is never recorded.** Every password,
//!   passphrase and master-password field in the program is a modal, so the
//!   bytes that go into one are not in the macro. The recorder is told that a
//!   panel is open (`InputContext::modal_open`) and drops the bytes.
//! * **(2) While the cursor's row looks like a password prompt, the recording
//!   pauses.** The check is the **program's own** —
//!   `emuterra_sshcore::kbdint::looks_like_password`, the same function that
//!   decides whether a keyboard-interactive prompt wants a secret. The macro
//!   gets a `Paused("a password prompt")` marker instead of the bytes, and the
//!   recording resumes when the row changes.
//! * **(3) A paste is recorded only after the same check.** A paste arrives at
//!   the same door as a keystroke — as bytes — so the two rules above are the
//!   two rules for it as well.
//!
//! **What the recorder cannot see** is written down in the guide and not
//! claimed away: a program that asks for a secret **without** a prompt-shaped
//! line is recorded like any other input. The guard sees the *shape* of the
//! row, and a program that prints no prompt at all has no shape.
//!
//! The **wording** of that shape is **English** — the guard matches the
//! program's own `looks_like_password`, and that function knows the English
//! words of a prompt. A program that asks for its secret in another language
//! is recorded like any other input; the gap is written down in
//! [`InputContext::row_looks_like_password`] and is a follow-up, not a claim.
//!
//! ## The row the guard reads is the **live** one
//!
//! The bytes go to the cursor, and the cursor is in the **live** screen — at
//! the bottom, where the program is writing. A view that is **scrolled back**
//! shows the history, and the row under the cursor *on the screen* is a row of
//! the past: a guard that read that row would answer for the past and record a
//! secret typed at a prompt in the live screen. The window reads the grid's
//! **own** row for the guard.
//!
//! ## The clock is an argument
//!
//! The idle time between two events is recorded as a `Sleep` step, and the
//! window's clock is [`std::time::Instant`] — a test cannot move it. So the
//! time is **handed over**, exactly as [`crate::badge_tooltip`] does for the
//! badge tooltip's delay and as [`crate::cursor`] does for the blink. Every
//! rule in this module is a test with **no sleep** in it.
//!
//! ## The time **before** the first event is not recorded
//!
//! The recording starts when the person pressed *Record*, and the first
//! event comes later: the window lays the terminal out, the person moves the
//! mouse and hesitates. That time is **not** an idle time between two
//! inputs — there is no input before it — and it is not the terminal's: it is
//! the application's work and the person's own. A macro that carried it
//! would be **the same macro on a quiet machine and a different macro on a
//! busy one**, and a recording is worth keeping only when it is the same
//! every time.
//!
//! So the recorder writes a [`Step::Sleep`] only **between** two recorded
//! steps: the gap after the first event, and the gap after a pause marker,
//! are the terminal's idle time and are recorded; the gap before the first
//! event is not a gap at all and is dropped.

use std::time::{Duration, Instant};

use emuterra_session::macros::{Gesture, Macro, Step};
use emuterra_session::Settings;
use emuterra_sshcore::kbdint::looks_like_password;

/// The idle time after which the recorder writes a [`Step::Sleep`].
///
/// A caller that wants another threshold asks for it with
/// [`Recorder::with_idle_threshold`].
pub const DEFAULT_IDLE_MS: u64 = 1_000;

/// The reason a [`Step::Paused`] carries.
///
/// The words are the status strip's and the macro's, and they are the **same
/// words**: the strip says the recording paused at a password prompt, and the
/// macro says the same thing at the place where it happened.
// Reason text shown when recording pauses for a secret entry.
pub const PAUSE_REASON: &str = "a password prompt";

/// The **setting** that says whether the gestures are recorded.
pub const RECORD_MOUSE_KEY: &str = "macro.record_mouse";

/// What the recorder knows about the place the input went.
///
/// The two facts are the two the secret guard needs: whether a **panel** has
/// the keyboard (a panel's bytes are never recorded) and what the **cursor's
/// row** says (a row that looks like a password prompt pauses the recording).
///
/// The context is a **value** and not a borrow of the window's state: the
/// recorder must be answerable without a window at all, which is the whole
/// reason a rule about secrets can be tested.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputContext {
    /// A **modal panel** has the keyboard.
    pub modal_open: bool,
    /// The text of the **cursor's row** — the row the input would go to.
    pub cursor_row_text: String,
}

impl InputContext {
    /// A context with both facts given.
    pub fn new(modal_open: bool, cursor_row_text: impl Into<String>) -> InputContext {
        InputContext {
            modal_open,
            cursor_row_text: cursor_row_text.into(),
        }
    }

    /// The context of a **terminal** — no panel is open, and the cursor is on
    /// that row.
    pub fn terminal(cursor_row_text: impl Into<String>) -> InputContext {
        InputContext::new(false, cursor_row_text)
    }

    /// The context of a **panel** — the bytes go into the panel and are not
    /// recorded.
    pub fn panel() -> InputContext {
        InputContext::new(true, String::new())
    }

    /// Whether the row **looks like a password prompt**.
    ///
    /// The check is the program's own — `looks_like_password`, the same
    /// function the keyboard-interactive guard uses — so "a row that looks
    /// like a password prompt" means **one** thing in the program and not two.
    ///
    /// ## A known gap: the wording is **English**
    ///
    /// `looks_like_password` matches the **English** words of a prompt
    /// (`Password:`, `Passphrase:`, `Verification code:`, `OTP`, …), and a
    /// program that asks for its secret in **another language** is recorded
    /// like any other input. The gap is **not** fixed here on purpose: a
    /// match that is wrong in one language is worse than a gap that is
    /// written down, and the fix belongs to the one place that owns the
    /// program's own wording — `emuterra_sshcore::kbdint` — and to the
    /// catalogue beside it.
    pub fn row_looks_like_password(&self) -> bool {
        looks_like_password(&self.cursor_row_text)
    }
}

/// The **recorder** — the state machine over one pane's input.
///
/// ## What it holds
///
/// * the **steps** so far, and the **key run** that is not closed yet
///   (consecutive bytes are one step);
/// * the **idle gap** that is waiting to become a [`Step::Sleep`];
/// * whether the recording is **paused** at a password prompt;
/// * the **clock** of the last event it saw.
#[derive(Debug, Clone)]
pub struct Recorder {
    /// The name the macro will carry.
    name: String,
    /// Whether the **gestures** are recorded (`macro.record_mouse`).
    record_mouse: bool,
    /// The idle time after which a [`Step::Sleep`] is written.
    idle_ms: u64,
    /// The steps so far.
    steps: Vec<Step>,
    /// The bytes of the run that is not closed yet.
    pending: Vec<u8>,
    /// The idle gap that is waiting to be written.
    pending_sleep_ms: Option<u64>,
    /// Whether the recording is **paused** at a password prompt.
    paused: bool,
    /// The clock of the last event.
    last_activity: Instant,
}

impl Recorder {
    /// A recorder of that name, with the mouse gestures recorded or not.
    ///
    /// The clock is the **start** of the recording — but the time before the
    /// **first** event is not recorded: see the module's own rule.
    pub fn new(name: impl Into<String>, record_mouse: bool, now: Instant) -> Recorder {
        Recorder::with_idle_threshold(name, record_mouse, DEFAULT_IDLE_MS, now)
    }

    /// A recorder whose idle threshold is given.
    ///
    /// The threshold is the time **without any input** after which the
    /// recorder writes a [`Step::Sleep`]. It is an argument and not a
    /// constant, so a caller (and a test) may choose it.
    pub fn with_idle_threshold(
        name: impl Into<String>,
        record_mouse: bool,
        idle_ms: u64,
        now: Instant,
    ) -> Recorder {
        Recorder {
            name: name.into(),
            record_mouse,
            idle_ms,
            steps: Vec::new(),
            pending: Vec::new(),
            pending_sleep_ms: None,
            paused: false,
            last_activity: now,
        }
    }

    /// A recorder that reads the program's own settings.
    ///
    /// `macro.record_mouse` is the key's **first product reader**: the
    /// schema's default is used when the file says nothing, and the schema is
    /// the only place the default lives.
    pub fn from_settings(name: impl Into<String>, settings: &Settings, now: Instant) -> Recorder {
        let record_mouse = settings
            .get_bool(RECORD_MOUSE_KEY)
            .unwrap_or_else(|| emuterra_session::defaults::default_bool(RECORD_MOUSE_KEY));
        Recorder::new(name, record_mouse, now)
    }

    /// The name the macro will carry.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the **gestures** are recorded.
    pub fn records_mouse(&self) -> bool {
        self.record_mouse
    }

    /// Whether the recording is **paused** at a password prompt.
    ///
    /// The status strip's question: the strip says *paused at a password
    /// prompt* while this is `true`, and says nothing else.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// The steps so far.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The bytes that are waiting to be closed into a step.
    ///
    /// The **instrument** of the "consecutive bytes are one step" rule: a
    /// bound that cannot be counted is a claim.
    pub fn pending_bytes(&self) -> &[u8] {
        &self.pending
    }

    /// The **bytes** the terminal would have received.
    ///
    /// ## The rules
    ///
    /// * **Nothing is recorded while a panel is open**. The bytes go into the
    ///   panel and are dropped — they are not in the macro and not in the
    ///   pending run.
    /// * **Nothing is recorded while the cursor's row looks like a password
    ///   prompt**. The first byte at such a row closes the key run and writes
    ///   a [`Step::Paused`] instead; the bytes themselves are dropped.
    /// * **The recording resumes** when the row is no longer a password row —
    ///   the bytes of the next row are recorded again.
    /// * **The idle gap** between two events is written as a [`Step::Sleep`]
    ///   before the bytes, and a run of bytes that was interrupted by an idle
    ///   gap is **two** steps, because the time between them is a fact.
    /// * **Consecutive bytes are one step**: the run is closed by a gesture,
    ///   by a pause, by an idle gap, or by [`Recorder::finish`].
    pub fn on_bytes(&mut self, bytes: &[u8], ctx: &InputContext, now: Instant) {
        if ctx.modal_open {
            // The panel's bytes are not the terminal's, and the terminal was
            // idle while they were typed: the clock is **not** moved, so the
            // idle gap that follows is the real one.
            return;
        }
        if ctx.row_looks_like_password() {
            if !self.paused {
                self.close_key_run();
                self.pending_sleep_ms = None;
                self.steps.push(Step::Paused(PAUSE_REASON.to_string()));
                self.paused = true;
            }
            self.last_activity = now;
            return;
        }
        if self.paused {
            // The row changed: the recording resumes.
            self.paused = false;
        }
        self.note_idle(now);
        self.write_pending_sleep();
        self.pending.extend_from_slice(bytes);
        self.last_activity = now;
    }

    /// A **gesture** at a cell.
    ///
    /// The rules:
    ///
    /// * **Nothing is recorded while a panel is open**, and **nothing is
    ///   recorded while the recording is paused** at a password prompt.
    /// * **Nothing is recorded when `macro.record_mouse` is off** — the
    ///   recording is keys only.
    /// * A gesture **closes the key run**: the bytes before it and the
    ///   gesture are two steps, in that order.
    pub fn on_gesture(&mut self, gesture: Gesture, ctx: &InputContext, now: Instant) {
        if ctx.modal_open || self.paused || !self.record_mouse {
            self.last_activity = now;
            return;
        }
        self.note_idle(now);
        self.close_key_run();
        self.write_pending_sleep();
        self.steps.push(Step::Mouse(gesture));
        self.last_activity = now;
    }

    /// Turns the gesture just recorded — a click — into a **drag** that ends
    /// at that cell, when the pointer was released somewhere else.
    pub fn end_drag_at(&mut self, row: u32, col: u32) {
        if let Some(Step::Mouse(g)) = self.steps.last_mut() {
            if g.kind == emuterra_session::macros::GestureKind::Click
                && (g.row, g.col) != (row, col)
            {
                g.kind = emuterra_session::macros::GestureKind::Drag;
                g.end_row = row;
                g.end_col = col;
            }
        }
    }

    /// The macro — the steps, and the name.
    ///
    /// The **key run that is still open** is closed here, so the last bytes
    /// of a recording are in it.
    pub fn finish(mut self) -> Macro {
        self.close_key_run();
        Macro::with_steps(self.name, self.steps)
    }

    /// The idle gap, if it is over the threshold.
    ///
    /// The gap is measured from the **last event the recorder saw** to this
    /// one, and it is the terminal's idle time: the bytes that went into a
    /// panel are not the terminal's, so they do not shorten it.
    fn note_idle(&mut self, now: Instant) {
        let gap = now.saturating_duration_since(self.last_activity);
        if gap > Duration::from_millis(self.idle_ms) {
            self.close_key_run();
            self.pending_sleep_ms = Some(gap.as_millis() as u64);
        }
    }

    /// Closes the key run into a step — if there is one.
    fn close_key_run(&mut self) {
        if !self.pending.is_empty() {
            let bytes = std::mem::take(&mut self.pending);
            self.steps.push(Step::Keys(bytes));
        }
    }

    /// Writes the idle gap — if there is one, and if it is **between** two
    /// recorded steps.
    ///
    /// The gap that comes **before** the first recorded step is not a gap
    /// between two inputs: it is the time from the start of the recording to
    /// the first event, and it is dropped. Without this rule a macro would
    /// carry the application's own start-up time and the person's hesitation
    /// — and the same recording would differ from one run to the next.
    fn write_pending_sleep(&mut self) {
        if self.steps.is_empty() {
            // Nothing has been recorded yet: there is no earlier step for
            // this gap to lie between, so it is not an idle time.
            self.pending_sleep_ms = None;
            return;
        }
        if let Some(ms) = self.pending_sleep_ms.take() {
            self.steps.push(Step::Sleep(ms));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn the_bytes_are_merged_into_one_step() {
        let start = Instant::now();
        let mut r = Recorder::new("deploy", true, start);
        r.on_bytes(b"ls ", &InputContext::terminal("$"), at(start, 10));
        r.on_bytes(b"-l\r", &InputContext::terminal("$"), at(start, 20));
        let m = r.finish();
        assert_eq!(m.steps, vec![Step::Keys(b"ls -l\r".to_vec())]);
    }

    #[test]
    fn the_idle_gap_becomes_a_sleep() {
        let start = Instant::now();
        let mut r = Recorder::with_idle_threshold("deploy", true, 100, start);
        r.on_bytes(b"a", &InputContext::terminal("$"), at(start, 10));
        r.on_bytes(b"b", &InputContext::terminal("$"), at(start, 5_000));
        let m = r.finish();
        assert_eq!(
            m.steps,
            vec![
                Step::Keys(b"a".to_vec()),
                Step::Sleep(4_990),
                Step::Keys(b"b".to_vec())
            ]
        );
    }

    /// The time before the **first** event is not an idle time between two
    /// inputs, and it is not recorded: the same recording must come out of a
    /// busy machine and out of a quiet one.
    #[test]
    fn the_time_before_the_first_event_is_not_a_sleep() {
        let start = Instant::now();
        let mut r = Recorder::with_idle_threshold("deploy", true, 100, start);
        r.on_bytes(b"ls\r", &InputContext::terminal("$"), at(start, 5_000));
        let m = r.finish();
        assert_eq!(m.steps, vec![Step::Keys(b"ls\r".to_vec())]);
    }

    #[test]
    fn the_gesture_is_a_cell() {
        let start = Instant::now();
        let mut r = Recorder::new("deploy", true, start);
        r.on_gesture(
            Gesture::new(emuterra_session::macros::GestureKind::Click, 1, 7, 12),
            &InputContext::terminal("$"),
            at(start, 10),
        );
        let m = r.finish();
        assert_eq!(
            m.steps,
            vec![Step::Mouse(Gesture::new(
                emuterra_session::macros::GestureKind::Click,
                1,
                7,
                12
            ))]
        );
    }
}
