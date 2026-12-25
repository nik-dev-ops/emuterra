//! ## Why these are in the `ui` crate
//!
//! Because the module under test is the window's own ([`emuterra_ui::motion`]),
//! and the window owns the clock and the drawing. The schema's half — the two
//! keys and the ceiling — is `emuterra_session::design::Motion`'s, and this file
//! asks **both** halves the same question, so the two cannot drift.
//!
//! ## Why no test here sleeps
//!
//! Because the time is **handed over**. The window's own clock is
//! [`std::time::Instant`] and a test cannot move it, so every "now" in this file
//! is a number the test chose. A test that slept would be a test that took the
//! machine's mood into account — and the repository's rule is that a timing rule
//! is a test with no sleep in it.

use std::time::{Duration, Instant};

use emuterra_session::defaults::spec_for;
use emuterra_session::design::Motion as MotionSettings;
use emuterra_session::Settings;
use emuterra_ui::motion::{Animator, MotionConfig, MAX_ANIMATION_MS};

/// Settings with the given keys written, through the schema's own `set`.
///
/// Through `set` and not by hand-editing the file, so a value here is one the
/// schema accepts.
fn settings_with(pairs: &[(&str, &str)]) -> Settings {
    let mut s = Settings::default();
    for (key, value) in pairs {
        s.set(key, value)
            .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
    }
    s
}

/// The schema's own default of a numeric key, as a number.
fn schema_default(key: &str) -> f64 {
    spec_for(key)
        .unwrap_or_else(|| panic!("{key} is not in the schema"))
        .default
        .parse()
        .unwrap_or_else(|e| panic!("the default of {key} is not a number: {e}"))
}

/// The schema's own default of a boolean key.
fn schema_default_bool(key: &str) -> bool {
    spec_for(key)
        .unwrap_or_else(|| panic!("{key} is not in the schema"))
        .default
        .parse()
        .unwrap_or_else(|e| panic!("the default of {key} is not a boolean: {e}"))
}

/// **Rule 1: no animation exceeds 200 ms.**
///
/// The bound is the **polish bar's** number and the schema accepts up to 2000
/// ms — so this is the rule that stops a person's 2000 ms from becoming a
/// two-second fade.
#[test]
fn no_animation_exceeds_200_ms() {
    for ms in [0, 1, 50, 120, 150, 180, 199, 200, 250, 500, 1000, 2000] {
        let settings = settings_with(&[
            ("ui.animations", "true"),
            ("ui.animation_ms", &ms.to_string()),
        ]);
        let config = MotionConfig::from_settings(&settings, &false);
        assert!(
            config.duration_ms() <= MAX_ANIMATION_MS,
            "ui.animation_ms = {ms} produced an animation of {} ms, above the {MAX_ANIMATION_MS} \
             ms bound",
            config.duration_ms()
        );

        // And the animation is **over** inside the bound, not merely shorter: a
        // duration that is clamped but still running would be a window that repaints
        // for ever.
        let mut animator = Animator::new(config);
        let start = Instant::now();
        if ms == 0 {
            // A duration of zero is **no animation**, not an infinitely fast one.
            assert!(
                !animator.start(start),
                "ui.animation_ms = 0 started an animation"
            );
            assert_eq!(animator.progress(start), 1.0);
            continue;
        }
        assert!(
            animator.start(start),
            "ui.animation_ms = {ms} did not start an animation although animations are on"
        );
        let end = start + Duration::from_millis(MAX_ANIMATION_MS);
        assert_eq!(
            animator.progress(end),
            1.0,
            "the animation of {ms} ms was not finished after {MAX_ANIMATION_MS} ms"
        );
        assert!(
            !animator.is_running(end),
            "the animation of {ms} ms was still running after {MAX_ANIMATION_MS} ms"
        );
    }
}

/// The two ceilings are the same number — the schema's and the window's.
///
/// They are written down in two crates, and two numbers that are meant to be one
/// number drift. The schema's is the **rule** (`design::Motion::POLISH_MAX_MS`)
/// and the window's is the same number in the unit the clock counts in.
#[test]
fn the_two_ceilings_are_the_same_number() {
    assert_eq!(
        MotionSettings::POLISH_MAX_MS as u64,
        MAX_ANIMATION_MS,
        "the schema's ceiling and the window's have drifted apart"
    );
}

/// **Rule 2: reduced motion animates nothing.**
///
/// Two doors say "no": the **person's own** setting (`ui.animations = false`,
/// the shipped default) and the **OS's** answer through the
/// [`emuterra_ui::motion::ReducedMotion`] door. Both must produce the same
/// answer, and the answer is *nothing moves* — not "a shorter animation", and
/// not "the same animation drawn faster".
#[test]
fn reduced_motion_animates_nothing() {
    let animated = settings_with(&[("ui.animations", "true"), ("ui.animation_ms", "150")]);

    // The **platform** asks for reduced motion.
    let config = MotionConfig::from_settings(&animated, &true);
    assert!(
        !config.is_enabled(),
        "the platform asks for reduced motion and the configuration still animates"
    );
    assert_eq!(
        config.duration,
        Duration::ZERO,
        "reduced motion left a duration behind, so a caller could animate with it"
    );

    let mut animator = Animator::new(config);
    let start = Instant::now();
    assert!(
        !animator.start(start),
        "an animation began although the platform asks for reduced motion"
    );
    assert_eq!(
        animator.progress(start),
        1.0,
        "reduced motion left the state at the beginning instead of at the end"
    );
    assert!(!animator.is_running(start));
    assert_eq!(
        animator.until_next_frame(start),
        None,
        "reduced motion asked for a frame"
    );

    // The **person's own** setting says the same thing.
    let off = settings_with(&[("ui.animations", "false"), ("ui.animation_ms", "150")]);
    let config = MotionConfig::from_settings(&off, &false);
    assert!(!config.is_enabled(), "ui.animations = false still animates");
    let mut animator = Animator::new(config);
    assert!(!animator.start(start));
    assert_eq!(animator.progress(start), 1.0);
    assert!(!animator.is_running(start));

    // And the platform's answer can never turn motion **on**: a machine that does
    // not ask for reduced motion and a file that says "no" is still "no".
    assert!(!MotionConfig::from_settings(&off, &false).is_enabled());
}

/// **Rule 3: the animation is driven by the injected clock.**
///
/// The time is an **argument**, so the answer is a function of the elapsed time
/// alone. Two animators that started at different moments and are asked at the
/// same elapsed time answer the same — which is what a clock that cannot be
/// moved would not be able to say.
#[test]
fn animation_is_driven_by_the_injected_clock() {
    let settings = settings_with(&[("ui.animations", "true"), ("ui.animation_ms", "150")]);
    let config = MotionConfig::from_settings(&settings, &false);
    assert!(config.is_enabled());

    let base = Instant::now();
    let mut animator = Animator::new(config);
    assert!(animator.start(base));

    assert_eq!(
        animator.progress(base),
        0.0,
        "the animation did not start at zero"
    );
    let middle = animator.progress(base + Duration::from_millis(75));
    assert!(
        middle > 0.0 && middle < 1.0,
        "halfway through a 150 ms animation the progress was {middle}"
    );
    assert_eq!(
        animator.progress(base + Duration::from_millis(150)),
        1.0,
        "the animation was not finished after its own duration"
    );
    // Past the end the answer stays at the end — it does not extrapolate.
    assert_eq!(animator.progress(base + Duration::from_secs(10)), 1.0);

    // The **same elapsed time** gives the **same answer**, whatever the moment.
    let later = base + Duration::from_secs(3600);
    let mut other = Animator::new(config);
    other.start(later);
    assert_eq!(
        other.progress(later + Duration::from_millis(75)),
        middle,
        "the progress depends on the absolute moment and not only on the elapsed time"
    );
}

/// The module reads **no** clock of its own.
///
/// The check is on the **source**, because the alternative cannot work: a module
/// that read the wall clock would answer the same in every test, so a test could
/// not tell it from a module that took the time as an argument. The check is a
/// grep over the file, and the file is the module — the same arrangement
/// `emuterra-transfer`'s "no level runs a command on the server" uses.
#[test]
fn the_module_reads_no_clock_of_its_own() {
    // Compiled in: a path read at run time from `CARGO_MANIFEST_DIR` is fixed when the binary
    // is built, and a binary reused from a removed worktree read nothing.
    let src: String = include_str!("../src/motion.rs").to_string();
    for needle in ["Instant::now", "SystemTime::now", "UNIX_EPOCH"] {
        assert!(
            !src.contains(needle),
            "src/motion.rs mentions `{needle}`: the time must be handed over, not read"
        );
    }
}

/// The two keys are read, and the schema owns their defaults.
///
/// `ui.animations` and `ui.animation_ms` were in the schema with **no reader**
/// before; a key nobody reads is a promise the program does not keep.
/// The default of `ui.animation_ms` is read out of the schema and compared
/// with what the program uses, so a change of the default is followed by the
/// program and not by a second copy of it.
#[test]
fn the_two_keys_are_read_and_their_defaults_belong_to_the_schema() {
    // The default file: `ui.animations` is off, so nothing animates.
    let defaults = Settings::default();
    let config = MotionConfig::from_settings(&defaults, &false);
    assert!(
        !config.is_enabled(),
        "the shipped default animates although ui.animations defaults to false"
    );

    // The duration is the schema's own default when the animations are on.
    let animated = settings_with(&[("ui.animations", "true")]);
    let config = MotionConfig::from_settings(&animated, &false);
    assert_eq!(
        config.duration_ms() as f64,
        schema_default("ui.animation_ms"),
        "the animation's duration is not the schema's default"
    );

    // And the schema's own `Motion` default agrees with the schema, because it is
    // **read** out of it rather than written beside it.
    let motion = MotionSettings::default();
    assert_eq!(motion.enabled, schema_default_bool("ui.animations"));
    assert_eq!(
        motion.duration_ms as f64,
        schema_default("ui.animation_ms"),
        "design::Motion::default carries a copy of the schema's default"
    );
}

/// The window asks for a frame **only** while something is moving.
///
/// A window that asked for a frame every tick would repaint for ever over an
/// animation that has already finished — which is the cost the polish bar's
/// criterion 6 (input→pixel under 16 ms) is measured against.
#[test]
fn a_frame_is_asked_for_only_while_something_moves() {
    let settings = settings_with(&[("ui.animations", "true"), ("ui.animation_ms", "150")]);
    let config = MotionConfig::from_settings(&settings, &false);
    let mut animator = Animator::new(config);

    let start = Instant::now();
    assert!(animator.start(start));
    assert!(animator.until_next_frame(start).is_some());
    assert!(animator
        .until_next_frame(start + Duration::from_millis(150))
        .is_none());

    // And a stopped animation asks for nothing.
    animator.stop();
    assert_eq!(animator.until_next_frame(start), None);
    assert_eq!(animator.progress(start), 1.0);
}
