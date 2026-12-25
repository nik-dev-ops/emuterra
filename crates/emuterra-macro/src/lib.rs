//! The **playback engine** — a macro that is played back.
//!
//! ## What a playback is
//!
//! A playback is a **pure state machine**: [`Playback::next`] answers what the
//! window should do — send these bytes, perform this gesture, wait, it is done,
//! it stopped — and it answers it from the state it holds and **two arguments**:
//! the moment it is asked at and the text the pane is showing.
//!
//! ## Why the time is an **argument**
//!
//! A `sleep` is a wait and a `wait_for` is a wait, and neither of them may
//! **burn** time: the engine never sleeps, never reads a clock and never
//! blocks. It says *until this moment* and the window asks again then. A test
//! can therefore prove every rule about a wait without a test that waits, and
//! the same arrangement the repository uses everywhere else a rule must be
//! reachable without a real clock (`badge_tooltip.rs`, `cursor.rs`,
//! `copy_mode.rs`).
//!
//! ## What is resolved **before** the first byte
//!
//! A macro may **call** another macro. Every call is resolved when the macro is
//! **loaded**, not when the call is reached, and two things are refused there:
//!
//! * a **cycle** — `a` calls `b` calls `a` — is refused with the **chain** that
//!   goes round it. A cycle is not discovered by running out of depth: the
//!   person is told *why* the macro cannot be played, and the answer names the
//!   way round the cycle goes.
//! * a call **deeper than `macro.max_call_depth`** is refused with the chain
//!   and the limit.
//!
//! The cycle is checked **before** the depth, and that order is the rule: a
//! cycle is a cycle, and a macro that calls itself is refused as one even when
//! the depth limit would have caught it a step later.
//!
//! ## Why the calls are **inlined**
//!
//! A loaded macro is a **flat list of actions**: a folder's steps are in it in
//! the place the folder stands, and a called macro's steps are in it in the
//! place the call stands. The list is therefore the order the pane will see,
//! and the window has one thing to walk.
//!
//! ## The two numbers a person decides
//!
//! `macro.wait_timeout_ms` (how long a wait for a text may last when the step
//! names no timeout of its own) and `macro.max_call_depth` (how deep a call
//! may nest) are **settings**, read through
//! [`PlaybackSettings::from_settings`] — the schema holds their defaults and
//! this module holds no copy of them.
//!
//! The engine's own **granularity** — how long it asks to wait before it looks
//! at the screen again — is not one of them: it is not a decision a person
//! makes, and it is the same kind of constant as
//! `emuterra_ui::urls::MAX_URL_LEN`, a bound the engine works within.
//!
//! ## What a `paused` marker does
//!
//! A `paused` step is a place where the **recording** paused — at a password
//! prompt, most of the time. The playback **stops** there with the marker's
//! reason: the bytes that followed it were never recorded, because the recorder
//! would not look at a secret, and typing them blind would be typing into a
//! field nobody can see.
//!
//! ## Which **pane** the macro plays into
//!
//! A macro is recorded in **one** pane, and the file says which one: the
//! playback carries that pane's identity, and the window plays the macro
//! **there** — and into the **active** pane when the window does not have
//! that pane any more. A macro that names no pane (a file written by hand, or
//! an old one) plays into the active pane, as it always did.

use std::fmt;
use std::time::{Duration, Instant};

use emuterra_session::macros::{Gesture, Macro, MacroError, MacroStore, Step};
use emuterra_session::tr;
use emuterra_session::Settings;

/// How long the engine asks to wait before it looks at the screen again.
///
/// This is the engine's own **granularity**, and not a person's decision: the
/// two numbers a person decides about a wait are the settings
/// `macro.wait_timeout_ms` and `macro.max_call_depth`, and this is neither of
/// them. It is the same kind of constant as `emuterra_ui::urls::MAX_URL_LEN` —
/// a bound the engine works within, written down once.
pub const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The most actions one playback may expand to, calls and folders included.
///
/// `macro.max_call_depth` bounds the **nesting** and not the total work: ten
/// calls to a macro that makes ten calls, eight deep, is 10^8 actions. This is
/// the total bound, an engine constant like [`POLL_INTERVAL`] and not a
/// person's setting; a load over it is refused with [`LoadError::TooLarge`]
/// before the playback exists.
pub const MAX_EXPANDED_ACTIONS: usize = 100_000;

/// The longest a single `sleep` or `wait_for` may ask for: one day. A macro
/// file holds any `u64` of milliseconds, and `Instant + Duration` panics when
/// the sum does not fit, so the engine clamps the step before it adds.
const MAX_STEP_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

// ── the effects ─────────────────────────────────────────────────────────────

/// What the engine asks the window to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// **Send these bytes** to the pane, exactly as they are.
    Send(Vec<u8>),
    /// **Perform this gesture** in the pane, at the cell it names.
    Mouse(Gesture),
    /// **Nothing to do now.** The playback asks again at or after this
    /// moment; the moment is the end of a `sleep` and the next look at the
    /// screen of a `wait_for`.
    Wait(Instant),
    /// **The macro is over.** Every step has been performed.
    Done,
    /// **The playback stopped**, and this is why.
    Stopped(String),
}

// ── the actions ─────────────────────────────────────────────────────────────

/// One thing the playback does, after the calls and the folders are resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Send these bytes.
    Send(Vec<u8>),
    /// Perform this gesture.
    Mouse(Gesture),
    /// Wait this long.
    Sleep(Duration),
    /// Wait until this text is on the screen, at most this long.
    WaitFor {
        /// The text to wait for.
        text: String,
        /// How long the wait may last.
        timeout: Duration,
    },
    /// The recording paused here, and this is why.
    Paused(String),
}

// ── the settings ────────────────────────────────────────────────────────────

/// The two numbers the playback reads out of the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackSettings {
    /// How many calls a macro may nest.
    pub max_call_depth: usize,
    /// How long a wait for a text may last, when the step names no timeout of
    /// its own.
    pub wait_timeout_ms: u64,
}

impl PlaybackSettings {
    /// The numbers the schema gives.
    ///
    /// The defaults are **read**, not copied: a key that is absent falls back
    /// to the schema's own value, and a change of that value is a change of the
    /// engine's behaviour with nothing else edited.
    pub fn from_settings(settings: &Settings) -> PlaybackSettings {
        PlaybackSettings {
            max_call_depth: settings.int_or_default("macro.max_call_depth").max(1) as usize,
            wait_timeout_ms: settings.int_or_default("macro.wait_timeout_ms").max(0) as u64,
        }
    }
}

// ── the errors ──────────────────────────────────────────────────────────────

/// What went wrong when a macro was loaded.
#[derive(Debug)]
pub enum LoadError {
    /// The macro itself could not be read — the file is not there, or it does
    /// not parse (and the store has set it aside).
    Macro(MacroError),
    /// A `call` names a macro that is **not there**.
    Missing {
        /// The name the call named.
        name: String,
        /// The macro that called it.
        called_from: String,
    },
    /// The calls go **round in a circle**, and the chain says how.
    Cycle {
        /// The names, from the macro that was loaded to the one that closed
        /// the circle.
        chain: Vec<String>,
    },
    /// The calls are **deeper** than the limit, and the chain says how.
    TooDeep {
        /// The names, from the macro that was loaded to the call that was too
        /// deep.
        chain: Vec<String>,
        /// The limit that was in force.
        limit: usize,
    },
    /// The calls **fan out** past the total budget of expanded actions.
    TooLarge {
        /// The names, from the macro that was loaded to the call that went
        /// over the budget.
        chain: Vec<String>,
        /// The budget that was in force, [`MAX_EXPANDED_ACTIONS`].
        limit: usize,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Macro(e) => write!(f, "{e}"),
            LoadError::Missing { name, called_from } => write!(
                f,
                "{}",
                tr!(
                    "macro-playback.no-macro-named",
                    "name" => &name,
                    "called_from" => &called_from,
                )
            ),
            LoadError::Cycle { chain } => write!(
                f,
                "{}",
                tr!(
                    "macro-playback.macros-call-each-other",
                    "chain" => &chain.join(" → "),
                )
            ),
            LoadError::TooLarge { chain, limit } => write!(
                f,
                "{}",
                tr!(
                    "macro-playback.expansion-too-large",
                    "limit" => &limit.to_string(),
                    "chain" => &chain.join(" → "),
                )
            ),
            LoadError::TooDeep { chain, limit } => write!(
                f,
                "{}",
                tr!(
                    "macro-playback.calls-too-deep",
                    "limit" => &limit.to_string(),
                    "chain" => &chain.join(" → "),
                )
            ),
        }
    }
}

impl std::error::Error for LoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LoadError::Macro(e) => Some(e),
            _ => None,
        }
    }
}

// ── the playback ────────────────────────────────────────────────────────────

/// What the playback is **waiting** for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wait {
    /// A `sleep`: the moment it ends.
    Sleep { until: Instant },
    /// A `wait_for`: the text it waits for, the moment it gives up and how
    /// long it was allowed to wait.
    WaitFor {
        text: String,
        deadline: Instant,
        timeout: Duration,
    },
}

/// A **playback** — the actions of a macro and where it is in them.
#[derive(Debug, Clone)]
pub struct Playback {
    /// The name of the macro that was loaded.
    name: String,
    /// The actions, in the order the pane will see them.
    actions: Vec<Action>,
    /// Which action comes next.
    index: usize,
    /// What the playback is waiting for, if it is waiting.
    waiting: Option<Wait>,
    /// Why the playback stopped, if it has stopped.
    stopped: Option<String>,
    /// The **pane** the macro was recorded in — the pane's identity as a
    /// number, and `None` for a macro that names no pane.
    ///
    /// The window asks for it and plays the macro **there**: a macro
    /// recorded in the SSH pane is a macro of that pane and not of whichever
    /// pane happens to be active when it is played.
    pane: Option<u64>,
}

impl Playback {
    /// Loads the macro of that name, with the numbers the **schema** gives.
    ///
    /// Every `call` is resolved here: a macro that is not there, a circle of
    /// calls, or calls deeper than `macro.max_call_depth` is refused **before**
    /// the first byte is sent.
    pub fn load(
        name: &str,
        store: &MacroStore,
        settings: &Settings,
    ) -> Result<Playback, LoadError> {
        Playback::load_with(name, store, &PlaybackSettings::from_settings(settings))
    }

    /// Loads the macro of that name, with the numbers given.
    pub fn load_with(
        name: &str,
        store: &MacroStore,
        settings: &PlaybackSettings,
    ) -> Result<Playback, LoadError> {
        let (actions, pane) = expand(store, name, settings)?;
        Ok(Playback {
            name: name.to_string(),
            actions,
            index: 0,
            waiting: None,
            stopped: None,
            pane,
        })
    }

    /// The playback of a macro that is **already in memory**.
    ///
    /// ## Why there is a second way in
    ///
    /// Because a macro is not always a **file**: a **sealed startup macro**
    /// is a blob in a bookmark, and it is opened into a [`Macro`] before it
    /// is played — there is no file for [`Playback::load`] to read.
    ///
    /// ## The `store` is `None` when there is none
    ///
    /// A `call` names a macro **by name**, and a name means a file in the
    /// macro directory. A macro that is not on the disk has no file to call,
    /// so a `call` in it is refused **by name** — the same refusal a missing
    /// file gets.
    pub fn from_macro(
        m: &Macro,
        store: Option<&MacroStore>,
        settings: &PlaybackSettings,
    ) -> Result<Playback, LoadError> {
        let mut chain = vec![m.name.clone()];
        let mut actions = Vec::new();
        expand_steps(store, &m.steps, settings, &mut chain, 0, &mut actions)?;
        Ok(Playback {
            name: m.name.clone(),
            actions,
            index: 0,
            waiting: None,
            stopped: None,
            pane: m.pane,
        })
    }

    /// The name of the macro that was loaded.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The **pane** the macro was recorded in — the pane's identity as a
    /// number, and `None` for a macro that names no pane.
    ///
    /// The window asks for it and plays the macro **there**, and falls back to
    /// the active pane when the window does not have that pane any more.
    pub fn pane(&self) -> Option<u64> {
        self.pane
    }

    /// The actions, in the order the pane will see them.
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// Whether the playback is over.
    pub fn is_done(&self) -> bool {
        self.stopped.is_some() || (self.index >= self.actions.len() && self.waiting.is_none())
    }

    /// What the playback asks the window to do **now**.
    ///
    /// * `now` is the moment the question is asked at — the engine never reads
    ///   a clock of its own;
    /// * `screen_text` is the text the pane is showing, and it is what a
    ///   `wait_for` is matched against.
    ///
    /// The answer is one of the five [`Effect`]s, and it is **the same answer**
    /// every time the same state is asked about: a playback that has stopped
    /// says so, and a playback that is waiting asks for the same moment.
    pub fn next(&mut self, now: Instant, screen_text: &str) -> Effect {
        if let Some(reason) = &self.stopped {
            return Effect::Stopped(reason.clone());
        }
        loop {
            if let Some(wait) = self.waiting.clone() {
                match wait {
                    Wait::Sleep { until } => {
                        if now < until {
                            return Effect::Wait(until);
                        }
                        self.waiting = None;
                    }
                    Wait::WaitFor {
                        text,
                        deadline,
                        timeout,
                    } => {
                        if screen_text.contains(text.as_str()) {
                            // The text is there: the wait is over, and the
                            // playback carries on with the next action.
                            self.waiting = None;
                            continue;
                        }
                        if now >= deadline {
                            let reason = tr!(
                                "macro-playback.text-did-not-appear",
                                "text" => &format!("{text:?}"),
                                "ms" => &timeout.as_millis().to_string(),
                            );
                            self.stopped = Some(reason.clone());
                            return Effect::Stopped(reason);
                        }
                        return Effect::Wait(deadline.min(now + POLL_INTERVAL));
                    }
                }
            }

            let Some(action) = self.actions.get(self.index).cloned() else {
                return Effect::Done;
            };
            self.index += 1;
            match action {
                Action::Send(bytes) => return Effect::Send(bytes),
                Action::Mouse(gesture) => return Effect::Mouse(gesture),
                Action::Sleep(duration) => {
                    let until = now + duration;
                    self.waiting = Some(Wait::Sleep { until });
                    return Effect::Wait(until);
                }
                Action::WaitFor { text, timeout } => {
                    let deadline = now + timeout;
                    if screen_text.contains(text.as_str()) {
                        // The text is already there: the wait is over before it
                        // began, and the playback carries on.
                        continue;
                    }
                    self.waiting = Some(Wait::WaitFor {
                        text: text.clone(),
                        deadline,
                        timeout,
                    });
                    return Effect::Wait(deadline.min(now + POLL_INTERVAL));
                }
                Action::Paused(reason) => {
                    self.stopped = Some(reason.clone());
                    return Effect::Stopped(reason);
                }
            }
        }
    }
}

/// A step's wait, clamped to [`MAX_STEP_WAIT`] so the sum with "now" always
/// fits an `Instant` (CODE-B-9).
fn clamped_wait(ms: u64) -> Duration {
    Duration::from_millis(ms).min(MAX_STEP_WAIT)
}

// ── the expansion ───────────────────────────────────────────────────────────

/// The actions of a macro, with the folders flattened and the calls inlined,
/// and the **pane** the macro was recorded in.
fn expand(
    store: &MacroStore,
    name: &str,
    settings: &PlaybackSettings,
) -> Result<(Vec<Action>, Option<u64>), LoadError> {
    let mut out = Vec::new();
    let mut chain = vec![name.to_string()];
    let pane = expand_macro(store, name, settings, &mut chain, 0, &mut out)?;
    Ok((out, pane))
}

/// The actions of one macro, appended to `out`, and the **pane** that macro
/// was recorded in.
///
/// `chain` is the **way** the engine came to this macro — the names from the
/// macro that was loaded down to this one — and `calls` is how many calls that
/// is. The chain is what the cycle is found in and what the refusals name.
fn expand_macro(
    store: &MacroStore,
    name: &str,
    settings: &PlaybackSettings,
    chain: &mut Vec<String>,
    calls: usize,
    out: &mut Vec<Action>,
) -> Result<Option<u64>, LoadError> {
    let m = match store.load(name) {
        Ok(m) => m,
        Err(MacroError::NotFound { name: missing, .. }) if calls > 0 => {
            // The **caller** is the macro before this one on the way here —
            // the chain is the way the engine came, and this macro is its
            // last name.
            let called_from = if chain.len() >= 2 {
                chain[chain.len() - 2].clone()
            } else {
                String::new()
            };
            return Err(LoadError::Missing {
                name: missing,
                called_from,
            });
        }
        Err(other) => return Err(LoadError::Macro(other)),
    };
    expand_steps(Some(store), &m.steps, settings, chain, calls, out)?;
    Ok(m.pane)
}

/// The actions of a list of steps, appended to `out`.
///
/// The list is the steps of one macro: the macro's own, or the steps of a
/// folder inside it. The `store` is `None` when the macro is not a file — a
/// sealed startup macro — and a `call` in such a macro is refused **by
/// name**, because a name means a file and there is none.
fn expand_steps(
    store: Option<&MacroStore>,
    steps: &[Step],
    settings: &PlaybackSettings,
    chain: &mut Vec<String>,
    calls: usize,
    out: &mut Vec<Action>,
) -> Result<(), LoadError> {
    for step in steps {
        expand_step(store, step, settings, chain, calls, out)?;
        // The **total** bound (CODE-B-7): checked after every step, at every
        // level, so a fan-out is refused while it is small and not after it
        // has used the memory.
        if out.len() > MAX_EXPANDED_ACTIONS {
            return Err(LoadError::TooLarge {
                chain: chain.clone(),
                limit: MAX_EXPANDED_ACTIONS,
            });
        }
    }
    Ok(())
}

/// The actions of one step, appended to `out`.
fn expand_step(
    store: Option<&MacroStore>,
    step: &Step,
    settings: &PlaybackSettings,
    chain: &mut Vec<String>,
    calls: usize,
    out: &mut Vec<Action>,
) -> Result<(), LoadError> {
    match step {
        Step::Keys(bytes) => out.push(Action::Send(bytes.clone())),
        Step::Mouse(gesture) => out.push(Action::Mouse(*gesture)),
        Step::Sleep(ms) => out.push(Action::Sleep(clamped_wait(*ms))),
        Step::WaitFor { text, timeout_ms } => {
            let timeout = clamped_wait(timeout_ms.unwrap_or(settings.wait_timeout_ms));
            out.push(Action::WaitFor {
                text: text.clone(),
                timeout,
            });
        }
        Step::Call(callee) => {
            // **The cycle check comes first.** A macro that is already on the
            // way here is a circle, and a circle is refused as a circle — not
            // as a call that happened to be too deep.
            if chain.iter().any(|n| n == callee) {
                let mut walked = chain.clone();
                walked.push(callee.clone());
                return Err(LoadError::Cycle { chain: walked });
            }
            let calls = calls + 1;
            if calls > settings.max_call_depth {
                let mut walked = chain.clone();
                walked.push(callee.clone());
                return Err(LoadError::TooDeep {
                    chain: walked,
                    limit: settings.max_call_depth,
                });
            }
            // A macro that is **not a file** has no macro to call: a name
            // means a file in the macro directory, and a sealed startup macro
            // is not one. The refusal is the same one a missing file gets —
            // the name and the macro that called it.
            let Some(store) = store else {
                return Err(LoadError::Missing {
                    name: callee.clone(),
                    called_from: chain.last().cloned().unwrap_or_default(),
                });
            };
            chain.push(callee.clone());
            let result = expand_macro(store, callee, settings, chain, calls, out);
            chain.pop();
            // The **called** macro's pane is not the pane of the macro that is
            // played: the call runs **in** the pane the caller plays into.
            let _ = result?;
        }
        Step::Folder { steps, .. } => {
            expand_steps(store, steps, settings, chain, calls, out)?;
        }
        Step::Paused(reason) => out.push(Action::Paused(reason.clone())),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Effect, LoadError, Playback, PlaybackSettings};
    use emuterra_session::macros::{Macro, Step};
    use std::time::{Duration, Instant};

    #[test]
    fn shared_playback_sends_the_recording_to_its_pane_and_finishes() {
        let macro_ =
            Macro::with_steps("proof", vec![Step::Keys(b"echo proof\r".to_vec())]).in_pane(41);
        let settings = PlaybackSettings {
            max_call_depth: 4,
            wait_timeout_ms: 1000,
        };
        let mut playback = Playback::from_macro(&macro_, None, &settings).expect("macro loads");

        assert_eq!(playback.pane(), Some(41));
        assert_eq!(
            playback.next(Instant::now(), ""),
            Effect::Send(b"echo proof\r".to_vec())
        );
        assert_eq!(playback.next(Instant::now(), ""), Effect::Done);
        assert!(playback.is_done());
    }

    #[test]
    fn shared_playback_waits_until_screen_text_arrives() {
        let macro_ = Macro::with_steps(
            "proof",
            vec![Step::WaitFor {
                text: "ready".into(),
                timeout_ms: Some(500),
            }],
        );
        let settings = PlaybackSettings {
            max_call_depth: 4,
            wait_timeout_ms: 1000,
        };
        let mut playback = Playback::from_macro(&macro_, None, &settings).expect("macro loads");
        let now = Instant::now();

        assert!(
            matches!(playback.next(now, ""), Effect::Wait(until) if until <= now + Duration::from_millis(50))
        );
        assert_eq!(
            playback.next(now + Duration::from_millis(1), "ready"),
            Effect::Done
        );
    }

    /// The settings the tests use: two calls deep, a second of patience.
    fn settings() -> PlaybackSettings {
        PlaybackSettings {
            max_call_depth: 2,
            wait_timeout_ms: 1000,
        }
    }

    /// A macro that calls **itself** is a circle, and a circle is refused as a
    /// circle — and not as a call that happened to be too deep.
    ///
    /// The cycle is checked **before** the depth, so the answer names the
    /// circle and not a limit.
    #[test]
    fn a_macro_that_calls_itself_is_refused_as_a_circle() {
        let macro_ = Macro::with_steps("loop", vec![Step::Call("loop".to_string())]);
        let error =
            Playback::from_macro(&macro_, None, &settings()).expect_err("a circle is refused");
        match error {
            LoadError::Cycle { chain } => {
                assert_eq!(chain, vec!["loop".to_string(), "loop".to_string()]);
            }
            other => panic!("a circle is not another kind of refusal: {other:?}"),
        }
    }

    /// A `call` that names a macro that is **not there** is refused with the
    /// name and with the macro that called it.
    #[test]
    fn a_call_to_a_macro_that_is_not_there_is_refused_with_both_names() {
        let macro_ = Macro::with_steps("caller", vec![Step::Call("absent".to_string())]);
        let error =
            Playback::from_macro(&macro_, None, &settings()).expect_err("the call is refused");
        match error {
            LoadError::Missing { name, called_from } => {
                assert_eq!(name, "absent");
                assert_eq!(called_from, "caller");
            }
            other => panic!("a missing macro is not another kind of refusal: {other:?}"),
        }
    }

    /// A wait for a text that names **no timeout** waits for the setting's.
    #[test]
    fn a_wait_without_a_timeout_of_its_own_waits_for_the_settings() {
        let macro_ = Macro::with_steps(
            "waiter",
            vec![Step::WaitFor {
                text: "ready".into(),
                timeout_ms: None,
            }],
        );
        let mut playback = Playback::from_macro(&macro_, None, &settings()).expect("macro loads");
        let now = Instant::now();
        assert!(
            matches!(playback.next(now, ""), Effect::Wait(until) if until <= now + Duration::from_millis(1000)),
            "the wait did not take the setting's timeout"
        );
    }

    /// A **folder** of steps is a group, and the group is expanded in place.
    #[test]
    fn a_folder_of_steps_is_expanded_in_place() {
        let macro_ = Macro::with_steps(
            "grouped",
            vec![
                Step::Keys(b"one\r".to_vec()),
                Step::Folder {
                    name: "inner".to_string(),
                    steps: vec![Step::Keys(b"two\r".to_vec())],
                },
                Step::Keys(b"three\r".to_vec()),
            ],
        );
        let mut playback = Playback::from_macro(&macro_, None, &settings()).expect("macro loads");
        assert_eq!(
            playback.next(Instant::now(), ""),
            Effect::Send(b"one\r".to_vec())
        );
        assert_eq!(
            playback.next(Instant::now(), ""),
            Effect::Send(b"two\r".to_vec())
        );
        assert_eq!(
            playback.next(Instant::now(), ""),
            Effect::Send(b"three\r".to_vec())
        );
        assert_eq!(playback.next(Instant::now(), ""), Effect::Done);
    }

    /// A step whose wait is the largest number a macro file can hold is not
    /// a panic: `Instant + Duration` overflows, and the engine clamps first.
    #[test]
    fn a_step_with_an_unbounded_wait_does_not_panic() {
        for step in [
            Step::Sleep(u64::MAX),
            Step::WaitFor {
                text: "never".into(),
                timeout_ms: Some(u64::MAX),
            },
        ] {
            let macro_ = Macro::with_steps("forever", vec![step]);
            let mut playback =
                Playback::from_macro(&macro_, None, &settings()).expect("macro loads");
            let now = Instant::now();
            assert!(
                matches!(playback.next(now, ""), Effect::Wait(_)),
                "an unbounded wait is a wait, not a panic"
            );
            // And it is asked about again without a panic.
            let _ = playback.next(now + Duration::from_millis(60), "");
        }
    }

    /// A macro library whose calls fan out at every level is refused by the
    /// total budget before the expansion exhausts memory.
    #[test]
    fn a_macro_with_many_calls_at_depth_is_refused_before_it_exhausts_memory() {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-macro-fanout-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = emuterra_session::macros::MacroStore::new(&dir);
        // m0 calls m1 thirty times, m1 calls m2 thirty times, ... m4 sends
        // one key: 30^4 = 810,000 actions without a budget.
        store
            .save(&Macro::with_steps("m4", vec![Step::Keys(b"x".to_vec())]))
            .expect("save");
        for level in (0..4).rev() {
            let callee = format!("m{}", level + 1);
            store
                .save(&Macro::with_steps(
                    format!("m{level}"),
                    vec![Step::Call(callee); 30],
                ))
                .expect("save");
        }
        let deep = PlaybackSettings {
            max_call_depth: 8,
            wait_timeout_ms: 1000,
        };
        let result = Playback::load_with("m0", &store, &deep);
        let _ = std::fs::remove_dir_all(&dir);
        match result {
            Err(LoadError::TooLarge { chain, limit }) => {
                assert_eq!(limit, super::MAX_EXPANDED_ACTIONS);
                assert_eq!(chain.first().map(String::as_str), Some("m0"));
            }
            Err(other) => panic!("expected TooLarge, got {other:?}"),
            Ok(p) => panic!("expanded {} actions without a refusal", p.actions.len()),
        }
    }
}
