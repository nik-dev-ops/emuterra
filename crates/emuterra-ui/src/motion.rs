//! Motion — the animations, the clock that drives them, and the two rules that
//! bound them.
//!
//! ## Why this is a module of its own
//!
//! Because a rule that lives inside a painter is a rule no test can reach, and the
//! three rules here are exactly the kind that are written once and obeyed nowhere:
//!
//! 1. **No animation is longer than 200 ms.** `ui.animation_ms` accepts up to
//!    2000 ms, so the bound is the program's, not the file's — it is applied where
//!    the value goes through ([`MotionConfig::from_settings`]).
//! 2. **Reduced motion animates nothing.** The person's own setting is
//!    `ui.animations` (default `false`) and the **OS's** own setting is read
//!    through the [`ReducedMotion`] door; either of them says *no animation at
//!    all*, and the answer is the same either way.
//! 3. **The clock is an argument.** The window's own clock is
//!    [`std::time::Instant`] and a test cannot move it, so the time is **handed
//!    over** — exactly as [`crate::badge_tooltip`] does for the badge tooltip's
//!    delay and as [`crate::cursor`] does for the blink. Every rule below is a
//!    test with **no sleep** in it.
//!
//! ## The shape of the thing
//!
//! [`Animator`] is a **state machine over one animation**: it is told when the
//! animation started and when "now" is, and it answers the eased progress. It
//! draws nothing and it holds no window — a module that could only be exercised
//! with a display server would be a module whose rules are checked by a person
//! looking at a screen.
//!
//! ## What the window is expected to do with it
//!
//! The window owns the clock and the drawing, so the wiring is the window's:
//! `Animator::start` when something changes, `Animator::progress` when it draws,
//! and `Animator::until_next_frame` to ask for the next frame **only** while
//! something is moving. A window that asked for a frame every tick would repaint
//! for ever over an animation that has already finished.

use std::time::{Duration, Instant};

use emuterra_session::design::Motion as MotionSettings;
use emuterra_session::Settings;

/// The **ceiling** on any one animation, in milliseconds.
///
/// This is the polish bar's own number and it is repeated here as a `u64`
/// because the window's clock counts in whole milliseconds. The schema's half is
/// [`MotionSettings::POLISH_MAX_MS`]; the two are the same number and the test
/// says so.
pub const MAX_ANIMATION_MS: u64 = 200;

/// The platform's own answer about reduced motion.
///
/// ## Why a trait and not a read
///
/// Because the answer is **the OS's**, and a test cannot change the OS. The
/// repository's own pattern for a platform door is the same one: the clipboard
/// behind [`crate::clipboard::Clipboard`] and the URL opener behind
/// [`crate::urls::UrlOpener`] are traits precisely so that a test can hand the
/// program a platform that says "no" — and the program must answer the same
/// either way.
///
/// `bool` implements the trait, so a caller passes `&false` for "the machine does
/// not ask for reduced motion" and `&true` for "it does".
pub trait ReducedMotion {
    /// Whether the platform asks for reduced motion.
    fn prefers_reduced_motion(&self) -> bool;
}

impl ReducedMotion for bool {
    fn prefers_reduced_motion(&self) -> bool {
        *self
    }
}

/// The platform's answer, read from the machine the program runs on.
///
/// ## What each platform can answer
///
/// * **Windows:** one call — `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION)`
///   — which is the setting *Animation effects* in the Accessibility options.
///   This is the platform the product is measured on, and it is the one whose
///   answer the criterion is about.
/// * **Linux and macOS:** **no in-process answer** without a new dependency: the
///   setting lives in the desktop's own settings (`org.gnome.desktop.interface
///   enable-animations` and the like), which are read over D-Bus or by running the
///   desktop's tool — and neither is a thing a terminal should do behind the
///   person's back. So the answer is **false** (the machine did not ask for
///   reduced motion) and the **person's own** key is the door: `ui.animations`
///   defaults to `false`, which is the reduced behaviour, and a person who wants
///   animations turns them on deliberately.
///
/// This is recorded rather than hidden: the criterion says the program *honours*
/// `prefers-reduced-motion`, and on the platform where the program can read it,
/// it does.
pub struct SystemReducedMotion;

impl ReducedMotion for SystemReducedMotion {
    fn prefers_reduced_motion(&self) -> bool {
        #[cfg(windows)]
        {
            windows_prefers_reduced_motion()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
}

/// The Windows answer: the "Animation effects" switch of the Accessibility
/// options.
///
/// `SPI_GETCLIENTAREAANIMATION` writes a `BOOL` into the pointer it is given, so
/// the value is read as a 32-bit integer and **zero** means the animations are
/// off — which is what "reduced motion" means on that platform.
#[cfg(windows)]
fn windows_prefers_reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
    };

    let mut enabled: i32 = 0;
    // SAFETY: `SystemParametersInfoW` with `SPI_GETCLIENTAREAANIMATION` writes one
    // `BOOL` (a 32-bit integer) through the pointer it is given and reads nothing
    // through it. The pointer addresses a local `i32` that is 4 bytes wide, lives
    // on the stack for the whole call, and is not aliased by anything else.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    ok != 0 && enabled == 0
}

/// What the program animates with: whether, and for how long.
///
/// ## The three rules it carries
///
/// 1. **The duration is never above [`MAX_ANIMATION_MS`].** The schema accepts
///    2000 ms; the polish bar accepts 200.
/// 2. **Reduced motion means no animation** — the platform's answer and the
///    person's own `ui.animations = false` produce the **same** answer, and the
///    same answer is *nothing moves*.
/// 3. **A duration of zero is no animation.** A person who wrote
///    `ui.animation_ms = 0` asked for no animation, not for an infinitely fast one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionConfig {
    /// Whether anything animates at all.
    pub enabled: bool,
    /// How long one animation lasts.
    pub duration: Duration,
}

impl MotionConfig {
    /// The two settings and the platform's answer, in one place.
    ///
    /// This is the **product reader** of `ui.animations` and `ui.animation_ms`:
    /// the keys are read out of the schema, the platform's answer is asked, and the
    /// result is the configuration the window animates with.
    ///
    /// The order is the rule: the **ceiling** is applied to the duration, and the
    /// platform's answer is applied to the whole thing — so a duration of 2000 ms
    /// becomes 200 ms and a machine that asks for reduced motion gets **no**
    /// animation however long the file says.
    pub fn from_settings(settings: &Settings, platform: &dyn ReducedMotion) -> MotionConfig {
        let motion = MotionSettings::from_settings(settings)
            .reduced_motion(platform.prefers_reduced_motion());
        MotionConfig::of(motion)
    }

    /// The schema's half, without the platform.
    ///
    /// The **platform's** half is what turns motion off; it is never what turns it
    /// on, so a configuration built from the schema alone is the *most* motion the
    /// program will ever do.
    pub fn of(motion: MotionSettings) -> MotionConfig {
        let ms = motion.effective_duration_ms();
        let duration = Duration::from_millis(ms.round().max(0.0) as u64);
        MotionConfig {
            enabled: motion.enabled && !duration.is_zero(),
            duration,
        }
    }

    /// Nothing animates.
    pub fn none() -> MotionConfig {
        MotionConfig {
            enabled: false,
            duration: Duration::ZERO,
        }
    }

    /// Whether anything animates at all.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The duration in whole milliseconds — the number the ceiling is about.
    pub fn duration_ms(&self) -> u64 {
        self.duration.as_millis() as u64
    }
}

/// One animation, driven by an injected clock.
///
/// ## What it is and is not
///
/// It is a **state machine**: it holds when the animation started and it answers
/// the eased progress for a given "now". It holds no window, no session and no
/// thread, and it never reads a clock of its own — the time is always handed
/// over, which is what makes every rule below a test with no sleep in it.
#[derive(Debug, Clone, Copy)]
pub struct Animator {
    config: MotionConfig,
    start: Option<Instant>,
}

impl Animator {
    /// An animator with nothing running.
    pub fn new(config: MotionConfig) -> Animator {
        Animator {
            config,
            start: None,
        }
    }

    /// The configuration this animator animates with.
    pub fn config(&self) -> MotionConfig {
        self.config
    }

    /// Starts an animation at `now` — and answers whether one **actually** began.
    ///
    /// The answer is `false` when the motion is off, and that is the whole of the
    /// reduced-motion rule: a program that asks for reduced motion must not draw
    /// a frame that moves, and the way to say that is to **not start** it. A
    /// caller that ignored the answer would animate anyway.
    pub fn start(&mut self, now: Instant) -> bool {
        if !self.config.enabled {
            self.start = None;
            return false;
        }
        self.start = Some(now);
        true
    }

    /// The eased progress, from 0 to 1.
    ///
    /// **1 when nothing is animating** — and that is the reduced-motion answer:
    /// the thing being animated is in its *final* state, drawn at once, with no
    /// frame in between.
    ///
    /// The time is handed over, so the answer is a function of the elapsed time
    /// alone: two animators that started at different moments and are asked at
    /// the same elapsed time answer the same.
    pub fn progress(&self, now: Instant) -> f32 {
        let Some(start) = self.start else {
            return 1.0;
        };
        let total = self.config.duration.as_secs_f64();
        if total <= 0.0 {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(start).as_secs_f64();
        let t = (elapsed / total).clamp(0.0, 1.0) as f32;
        MotionSettings::ease_out(t)
    }

    /// Whether an animation is still running at `now`.
    ///
    /// The answer is `false` once the duration has passed, so a caller that asks
    /// for the next frame until this says `false` stops asking — an animation
    /// that finished must not keep the window awake.
    pub fn is_running(&self, now: Instant) -> bool {
        match self.start {
            Some(start) => now.saturating_duration_since(start) < self.config.duration,
            None => false,
        }
    }

    /// Stops the animation — the state jumps to its end.
    pub fn stop(&mut self) {
        self.start = None;
    }

    /// How long until the next frame is needed — `None` when nothing is moving.
    ///
    /// The window asks for a frame when this answers `Some`, and for **no** frame
    /// when it answers `None`: a window that asked for a frame every tick would
    /// repaint for ever over an animation that has already finished.
    pub fn until_next_frame(&self, now: Instant) -> Option<Duration> {
        if !self.is_running(now) {
            return None;
        }
        let start = self.start?;
        Some(
            self.config
                .duration
                .saturating_sub(now.saturating_duration_since(start)),
        )
    }
}
