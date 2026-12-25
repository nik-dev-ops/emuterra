//! The **playback engine** — its claims, as tests.
//!
//! ## What is being claimed
//!
//! A macro that is played back is a **pure state machine**: `next(now, screen_text)`
//! answers what the window should do, and the time is an **argument** — no test
//! sleeps, and no test waits for a real clock.
//!
//! The seven claims of the plan, one test each:
//!
//! 1. `the_steps_come_out_in_order_and_folders_are_flattened`
//! 2. `a_sleep_is_a_wait_until_and_burns_nothing`
//! 3. `a_wait_for_that_matches_continues`
//! 4. `a_wait_for_that_never_matches_stops_and_says_why`
//! 5. `a_call_runs_the_named_macro`
//! 6. `a_call_cycle_is_refused_when_the_macro_is_loaded`
//! 7. `a_call_deeper_than_the_limit_is_refused`
//!
//! and three more that follow: the two settings are **read from the
//! schema** (and not copied into the module), a **missing** macro is refused by
//! name, and a **`paused` marker** stops the playback with its reason.

use std::time::{Duration, Instant};

use emuterra_session::macros::{Gesture, GestureKind, Macro, MacroStore, Step};
use emuterra_session::Settings;
use emuterra_ui::macro_playback::{Effect, LoadError, Playback, PlaybackSettings};
use emuterra_ui::macro_recorder::{InputContext, Recorder};

// ── the fixture ─────────────────────────────────────────────────────────────

/// A store holding those macros, and the directory it holds them in.
///
/// The directory is a **temporary** one: a test that wrote into the
/// developer's own macro directory would be a test that changes the world.
fn store_with(macros: &[Macro]) -> (MacroStore, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path().join("macros"));
    for m in macros {
        store.save(m).expect("the macro is written");
    }
    (store, dir)
}

/// The settings the schema itself gives, with the two keys these tests read
/// left at their own defaults.
fn settings() -> Settings {
    Settings::default()
}

/// The settings with a **depth limit of that many calls**.
fn settings_with_depth(depth: &str) -> Settings {
    let mut s = Settings::default();
    s.set("macro.max_call_depth", depth)
        .expect("`macro.max_call_depth` is a key of the schema");
    s
}

/// The bytes a playback sends, from `now`, until it is done.
///
/// The screen text is empty: a playback that waits for a text would never be
/// done, and this helper is for the macros that do not wait.
fn bytes_sent(playback: &mut Playback, now: Instant) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..64 {
        match playback.next(now, "") {
            Effect::Send(bytes) => out.extend_from_slice(&bytes),
            Effect::Done => return out,
            Effect::Stopped(reason) => panic!("the playback stopped: {reason}"),
            other => panic!("the playback did not send bytes: {other:?}"),
        }
    }
    panic!("the playback did not finish in 64 steps");
}

#[test]
fn recorder_playback_preserves_a_scripted_terminal_input_stream() {
    let start = Instant::now();
    let mut recorder = Recorder::with_idle_threshold("script", false, 5, start);
    let script = [
        b"echo ".as_slice(),
        b"fast-typed".as_slice(),
        b"\r\x7f\t\x1b[A\x1bOA\x1b[B\x1bOC\x1bOD".as_slice(),
        b"\x03\x04\x1b\x1b[11~\x1b[24~".as_slice(),
        b"\x1b[200~pasted\ntext\x1b[201~".as_slice(),
        " IME: č漢🙂".as_bytes(),
        b"rrr".as_slice(),
    ];
    let mut expected = Vec::new();
    for (index, bytes) in script.iter().enumerate() {
        let now = start
            + Duration::from_millis(if index < 2 {
                index as u64
            } else {
                20 + index as u64
            });
        recorder.on_bytes(bytes, &InputContext::terminal("$"), now);
        expected.extend_from_slice(bytes);
    }
    let recorded = recorder.finish();
    let (store, _dir) = store_with(&[recorded]);
    let mut playback = Playback::load("script", &store, &settings()).expect("the recording loads");
    let mut now = start;
    let mut reached_fake_pty = Vec::new();
    for _ in 0..64 {
        match playback.next(now, "") {
            Effect::Send(bytes) => reached_fake_pty.extend_from_slice(&bytes),
            Effect::Wait(until) => now = until,
            Effect::Done => break,
            Effect::Stopped(reason) => panic!("the playback stopped: {reason}"),
            other => panic!("the playback answered unexpectedly: {other:?}"),
        }
    }
    assert_eq!(
        reached_fake_pty, expected,
        "record -> playback bytes differ"
    );
}

// ── 1. the order ────────────────────────────────────────────────────────────

#[test]
fn the_steps_come_out_in_order_and_folders_are_flattened() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "deploy",
        vec![
            Step::Keys(b"first".to_vec()),
            Step::Folder {
                name: "middle".to_string(),
                steps: vec![
                    Step::Keys(b"second".to_vec()),
                    Step::Folder {
                        name: "inner".to_string(),
                        steps: vec![Step::Keys(b"third".to_vec())],
                    },
                ],
            },
            Step::Keys(b"fourth".to_vec()),
        ],
    )]);

    let mut playback = Playback::load("deploy", &store, &settings()).expect("the macro loads");
    assert_eq!(
        bytes_sent(&mut playback, Instant::now()),
        b"firstsecondthirdfourth".to_vec(),
        "the steps must come out in the order they were written, and a folder must not \
         change that order"
    );
}

// ── 2. the sleep ────────────────────────────────────────────────────────────

#[test]
fn a_sleep_is_a_wait_until_and_burns_nothing() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "slow",
        vec![Step::Sleep(500), Step::Keys(b"go".to_vec())],
    )]);

    let mut playback = Playback::load("slow", &store, &settings()).expect("the macro loads");
    let now = Instant::now();

    let effect = playback.next(now, "");
    let Effect::Wait(until) = effect else {
        panic!("a sleep must answer a wait, and it answered {effect:?}");
    };
    assert_eq!(
        until,
        now + Duration::from_millis(500),
        "the wait must end when the sleep ends"
    );

    // **Burns nothing**: the engine does not sleep, and the step is not spent
    // before its time. A call before the moment asks again and gets the same
    // answer — the sleep is still pending.
    let early = playback.next(now + Duration::from_millis(499), "");
    assert_eq!(
        early,
        Effect::Wait(until),
        "a sleep that is not over must ask again for the same moment"
    );

    // And once the moment has come, the next step is the one after it.
    let effect = playback.next(now + Duration::from_millis(500), "");
    assert_eq!(
        effect,
        Effect::Send(b"go".to_vec()),
        "the step after the sleep must come when the sleep is over"
    );
}

// ── 3. and 4. the wait for a text ───────────────────────────────────────────

#[test]
fn a_wait_for_that_matches_continues() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "waiter",
        vec![
            Step::WaitFor {
                text: "ready".to_string(),
                timeout_ms: None,
            },
            Step::Keys(b"go".to_vec()),
        ],
    )]);

    let mut playback = Playback::load("waiter", &store, &settings()).expect("the macro loads");
    let now = Instant::now();

    // Nothing on the screen yet: the playback waits.
    let Effect::Wait(until) = playback.next(now, "") else {
        panic!("a wait for a text that is not there must answer a wait");
    };
    assert!(
        until > now,
        "the wait must be in the future, and it ended at {until:?}"
    );

    // The text is there: the playback continues with the next step.
    let effect = playback.next(now + Duration::from_millis(10), "the server is ready now");
    assert_eq!(
        effect,
        Effect::Send(b"go".to_vec()),
        "a wait for a text that has appeared must let the playback continue"
    );
}

#[test]
fn a_wait_for_that_never_matches_stops_and_says_why() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "waiter",
        vec![
            Step::WaitFor {
                text: "ready".to_string(),
                timeout_ms: Some(100),
            },
            Step::Keys(b"go".to_vec()),
        ],
    )]);

    let mut playback = Playback::load("waiter", &store, &settings()).expect("the macro loads");
    let now = Instant::now();

    assert!(matches!(playback.next(now, ""), Effect::Wait(_)));

    let effect = playback.next(now + Duration::from_millis(200), "still nothing");
    let Effect::Stopped(reason) = effect else {
        panic!("a wait that never matched must stop the playback, and it answered {effect:?}");
    };
    assert!(
        reason.contains("ready"),
        "the reason must name the text that did not appear, and it said {reason:?}"
    );
    assert!(
        reason.contains("100"),
        "the reason must name the timeout that ran out, and it said {reason:?}"
    );
}

// ── 5. the call ─────────────────────────────────────────────────────────────

#[test]
fn a_call_runs_the_named_macro() {
    let (store, _dir) = store_with(&[
        Macro::with_steps(
            "outer",
            vec![Step::Keys(b"1".to_vec()), Step::Call("inner".to_string())],
        ),
        Macro::with_steps(
            "inner",
            vec![Step::Keys(b"2".to_vec()), Step::Keys(b"3".to_vec())],
        ),
    ]);

    let mut playback = Playback::load("outer", &store, &settings()).expect("the macro loads");
    assert_eq!(
        bytes_sent(&mut playback, Instant::now()),
        b"123".to_vec(),
        "a call must run the named macro's steps, in the place the call stands"
    );
}

// ── 6. and 7. the cycle and the depth ───────────────────────────────────────

#[test]
fn a_call_cycle_is_refused_when_the_macro_is_loaded() {
    let (store, _dir) = store_with(&[
        Macro::with_steps("a", vec![Step::Call("b".to_string())]),
        Macro::with_steps("b", vec![Step::Call("a".to_string())]),
    ]);

    let error = match Playback::load("a", &store, &settings()) {
        Ok(_) => panic!("a macro that calls itself must be refused when it is loaded"),
        Err(e) => e,
    };
    let LoadError::Cycle { chain } = &error else {
        panic!("a cycle must be refused as a cycle, and it was refused as {error:?}");
    };
    assert_eq!(
        chain,
        &vec!["a".to_string(), "b".to_string(), "a".to_string()],
        "the chain must name the way round the cycle goes"
    );
}

#[test]
fn a_call_deeper_than_the_limit_is_refused() {
    let (store, _dir) = store_with(&[
        Macro::with_steps("a", vec![Step::Call("b".to_string())]),
        Macro::with_steps("b", vec![Step::Call("c".to_string())]),
        Macro::with_steps("c", vec![Step::Keys(b"deep".to_vec())]),
    ]);

    // A depth of **one** call: `a` may call `b`, and `b` may not call `c`.
    let error = match Playback::load("a", &store, &settings_with_depth("1")) {
        Ok(_) => panic!("a call deeper than the limit must be refused when it is loaded"),
        Err(e) => e,
    };
    let LoadError::TooDeep { chain, limit } = &error else {
        panic!("a call that is too deep must be refused as too deep, and it was {error:?}");
    };
    assert_eq!(
        *limit, 1,
        "the refusal must carry the limit that was in force"
    );
    assert_eq!(
        chain,
        &vec!["a".to_string(), "b".to_string(), "c".to_string()],
        "the chain must name the way the calls go"
    );

    // With a depth of **two** the same macro loads and runs.
    let mut playback = match Playback::load("a", &store, &settings_with_depth("2")) {
        Ok(p) => p,
        Err(e) => panic!("two calls are within a limit of two, and it was refused: {e:?}"),
    };
    assert_eq!(bytes_sent(&mut playback, Instant::now()), b"deep".to_vec());
}

// ── the three that follow ───────────────────────────────────────────────────

#[test]
fn a_missing_macro_is_refused_by_name() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "caller",
        vec![Step::Call("nowhere".to_string())],
    )]);

    let error = match Playback::load("caller", &store, &settings()) {
        Ok(_) => panic!("a call to a macro that is not there must be refused"),
        Err(e) => e,
    };
    let LoadError::Missing { name, called_from } = &error else {
        panic!("a missing macro must be refused as missing, and it was refused as {error:?}");
    };
    assert_eq!(
        name, "nowhere",
        "the refusal must name the macro that is not there"
    );
    assert_eq!(
        called_from, "caller",
        "the refusal must name the macro that called it"
    );
}

#[test]
fn a_paused_marker_stops_the_playback_with_its_reason() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "paused",
        vec![
            Step::Keys(b"before".to_vec()),
            Step::Paused("a password prompt".to_string()),
            Step::Keys(b"after".to_vec()),
        ],
    )]);

    let mut playback = Playback::load("paused", &store, &settings()).expect("the macro loads");
    let now = Instant::now();
    assert_eq!(playback.next(now, ""), Effect::Send(b"before".to_vec()));
    let effect = playback.next(now, "");
    assert_eq!(
        effect,
        Effect::Stopped("a password prompt".to_string()),
        "a marker says the recording paused there, and the playback must stop with that reason"
    );
}

#[test]
fn the_two_settings_are_read_from_the_schema() {
    // The schema's **own** numbers, so a change of a default is not a change of
    // this test.
    let wait_key = emuterra_session::defaults::spec_for("macro.wait_timeout_ms")
        .expect("`macro.wait_timeout_ms` is a key of the schema");
    let depth_key = emuterra_session::defaults::spec_for("macro.max_call_depth")
        .expect("`macro.max_call_depth` is a key of the schema");

    let read = PlaybackSettings::from_settings(&Settings::default());
    assert_eq!(
        read.wait_timeout_ms,
        wait_key.default.parse::<u64>().expect("a number"),
        "the wait's timeout must come from the schema's own default"
    );
    assert_eq!(
        read.max_call_depth,
        depth_key.default.parse::<usize>().expect("a number"),
        "the call depth must come from the schema's own default"
    );

    // And the values a person wrote are the values the engine uses.
    let mut s = Settings::default();
    s.set("macro.wait_timeout_ms", "1234")
        .expect("`macro.wait_timeout_ms` is a key of the schema");
    s.set("macro.max_call_depth", "3")
        .expect("`macro.max_call_depth` is a key of the schema");
    let read = PlaybackSettings::from_settings(&s);
    assert_eq!(
        read.wait_timeout_ms, 1234,
        "the value a person wrote must be read"
    );
    assert_eq!(
        read.max_call_depth, 3,
        "the value a person wrote must be read"
    );
}

#[test]
fn a_mouse_gesture_is_performed_where_the_macro_said() {
    let (store, _dir) = store_with(&[Macro::with_steps(
        "clicker",
        vec![Step::Mouse(Gesture::new(GestureKind::Click, 1, 4, 7))],
    )]);

    let mut playback = Playback::load("clicker", &store, &settings()).expect("the macro loads");
    assert_eq!(
        playback.next(Instant::now(), ""),
        Effect::Mouse(Gesture::new(GestureKind::Click, 1, 4, 7)),
        "the gesture must be performed at the cell the macro named"
    );
}
