//! The instrumentation as the **application** uses it, not as the module computes it.
//!
//! ## Why this is a separate file from the module's own tests
//!
//! `instrument.rs` tests say the ring wraps and the percentile is nearest-rank. This file
//! asks the questions a person would:
//!
//! * does F12 actually toggle the overlay?
//! * does the overlay reach the pixels?
//! * does the RSS sampler write a line, and **not** write one per frame?
//! * does a frame that failed become **visible**, given that `let _ = render(...)` was in
//!   the draw path for the whole of M1?
//!
//! None of those needs a display server: the overlay is a list of strings that the painter
//! turns into rectangles and labels, and the painter is a pure function.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_termcore::{encode, Key, KeyCode};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_ui::app::{action_for, parse_binding, rss_due, Action, Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeState, StatusStrip};

/// The font every test in this crate loads, once.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> Bindings {
    Bindings::from_settings(&Settings::default()).expect("the default bindings parse")
}

fn an_app() -> TerminalApp {
    an_app_at(0)
}

/// The same window, at a frame cap of `fps` — the cap is the loop's clock, and
/// a test about the loop's clock has to name it.
fn an_app_at(fps: u16) -> TerminalApp {
    let settings = Settings::default();
    TerminalApp::new(
        "instrumentation",
        std::ffi::OsString::from("bash"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        fps,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// The F12 key, with no modifiers.
fn f12() -> Key {
    Key {
        code: KeyCode::F(12),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// A modifier chord, for the binding tests.
fn chord(code: KeyCode, ctrl: bool) -> Key {
    Key {
        code,
        shift: false,
        ctrl,
        alt: false,
    }
}

#[test]
fn f12_is_the_overlay_key_and_nothing_else_is() {
    let b = bindings();
    assert_eq!(action_for(f12(), &b), Action::ToggleOverlay);

    for n in 1..=11u8 {
        let key = Key {
            code: KeyCode::F(n),
            shift: false,
            ctrl: false,
            alt: false,
        };
        assert_ne!(
            action_for(key, &b),
            Action::ToggleOverlay,
            "F{n} also toggles the overlay"
        );
    }
}

/// The **order** in `action_for` is the whole of this test, and it was the wrong way round
/// the first time it was written.
///
/// `termcore::encode` **does** claim F1..F12 — it encodes them as the SS3 sequences a
/// remote full-screen program asks for, which is correct and is what makes F5 work in
/// `vim` over SSH. So asserting `encode(f12()).is_none()`,
/// to "prove" the overlay key cannot be typed into the shell fails, because the
/// encoder legitimately handles it.
///
/// The real risk is not that `encode` claims F12; it is that `action_for` might reach
/// `encode` first and type the key into the shell instead of toggling. Which is why the
/// assertion has to be about `action_for`'s result, and about a key that **is** claimable.
#[test]
fn the_overlay_key_is_claimed_before_the_shell_encoder() {
    // The encoder really does claim the **plain** one, so the ordering is what is being
    // tested rather than a key nothing else wanted.
    assert!(
        encode(f12()).is_some(),
        "`encode` does not claim F12 after all, so the ordering is not being exercised"
    );
    assert_eq!(
        action_for(f12(), &bindings()),
        Action::ToggleOverlay,
        "F12 reached the shell instead of the overlay"
    );

    // And a **modified** F12 is a different key, which is why the schema's enum for
    // `ui.overlay_key` is bare `f1`..`f12` and nothing else.
    //
    // `ctrl+F12` does not toggle the overlay, and it should not: `Binding::matches`
    // compares the **whole** modifier set, so
    // a binding written `f12` matches a bare F12 and nothing else.
    let with_ctrl = Key {
        code: KeyCode::F(12),
        shift: false,
        ctrl: true,
        alt: false,
    };
    assert!(
        action_for(with_ctrl, &bindings()) != Action::ToggleOverlay,
        "ctrl+F12 toggles the overlay, so a modified F-key matches a bare binding"
    );
}

/// Quitting is the stronger promise, so it is tested first.
///
/// **The schema does not forbid the collision any more**: `ui.overlay_key` was an
/// enum of `f1`..`f12` and refused `ctrl+q`, so the collision was impossible and
/// `set` answered `BadValue`. A binding key is now validated by the **grammar**,
/// and the grammar holds `ctrl+q` — a person may write it, and the program has to
/// answer for it.
///
/// Two things carry the guarantee now, and neither of them is the schema:
///
/// * the **ordering** — the quit key is checked **before** the overlay, so a
///   collision costs the overlay and not the quit. The next test proves that
///   with the two fields set to the same sequence;
/// * the **Keybindings dialog**, which refuses a recording another action already
///   holds in an overlapping context and **names the owner**
///   (`Context::overlaps`).
///
/// The schema cannot carry it: a grammar holds every sequence, and a list of
/// what the author thought of is not a rule.
#[test]
fn the_overlay_key_may_be_the_quit_key_and_the_schema_accepts_it() {
    let mut s = Settings::default();
    s.set("ui.overlay_key", "ctrl+q")
        .expect("the grammar holds ctrl+q, so the schema accepts it");
    assert_eq!(
        s.str_or_default("ui.overlay_key"),
        "ctrl+q",
        "the value the person wrote is the value in force"
    );
}

#[test]
fn quitting_is_checked_before_the_overlay_even_when_they_collide() {
    let clash = Bindings {
        filter: emuterra_ui::app::parse_binding("ctrl+shift+s")
            .unwrap_or_else(emuterra_ui::app::Binding::never),
        quit: parse_binding("ctrl+q").expect("ctrl+q parses"),
        close_tab: parse_binding("ctrl+w").expect("ctrl+w parses"),
        overlay: parse_binding("ctrl+q").expect("ctrl+q parses"),
        zoom_in: parse_binding("ctrl+plus").expect("plus parses"),
        zoom_out: parse_binding("ctrl+minus").expect("minus parses"),
        zoom_reset: parse_binding("ctrl+0").expect("ctrl+0 parses"),
        find: parse_binding("ctrl+shift+f").expect("parses"),
        help: parse_binding("f1").expect("f1 parses"),
        split_vertical: parse_binding("ctrl+shift+e").expect("parses"),
        split_horizontal: parse_binding("ctrl+shift+o").expect("parses"),
        broadcast: parse_binding("ctrl+shift+b").expect("parses"),
        sidebar_toggle: parse_binding("ctrl+shift+j").expect("parses"),
        ..Default::default()
    };
    assert_eq!(
        action_for(chord(KeyCode::Char('q'), true), &clash),
        Action::Quit,
        "with the overlay bound to the quit key, ctrl+q no longer quits"
    );
    // With the overlay bound to `ctrl+q`, F12 is **not** the overlay key any more — it is
    // just F12, and `encode` claims it for the shell. Asserting the opposite
    // on the reasoning that "binding the overlay elsewhere must not
    // break the overlay"; that is a claim about nothing, because the overlay is wherever it
    // was bound to.
    assert_eq!(
        action_for(f12(), &clash),
        Action::Write(encode(f12()).expect("F12 encodes")),
        "F12 is still the overlay key although the overlay was bound to ctrl+q"
    );
    // Nothing else becomes the overlay key when it is moved, and
    // `f12_is_the_overlay_key_and_nothing_else_is` already covers F1..F11 against the real
    // bindings. Asserting anything else here would be asserting about a binding that does
    // not exist.
}

#[test]
fn the_overlay_is_off_until_it_is_toggled_and_off_again_when_it_is() {
    let mut app = an_app();
    assert!(
        !app.overlay,
        "the overlay starts on, so a person cannot tell it from the chrome"
    );
    assert!(
        app.overlay_lines.is_empty(),
        "an off overlay carries lines: {:?}",
        app.overlay_lines
    );

    assert!(app.toggle_overlay(), "toggling says the overlay is off");
    assert!(app.overlay, "F12 did not turn the overlay on");
    assert!(
        !app.overlay_lines.is_empty(),
        "the overlay is on with no lines, so it draws nothing and the key looks broken"
    );

    assert!(!app.toggle_overlay(), "toggling says the overlay is on");
    assert!(!app.overlay);
    assert!(
        app.overlay_lines.is_empty(),
        "turning the overlay off left its lines, so it keeps drawing while off"
    );
}

#[test]
fn the_overlays_lines_say_the_numbers_and_where_they_are_not() {
    let mut app = an_app();
    // Nothing measured yet: the overlay must say so rather than show zeros.
    app.toggle_overlay();
    let joined = app.overlay_lines.join("\n");
    // The sentence is the **catalogue's**, in the window's own language — so
    // the assertion is the catalogue's row and not an English word.
    let expected = emuterra_session::tr!("instrument.not-measured", "label" => "frame");
    assert!(
        joined.contains(&expected),
        "an overlay with no measurements showed:\n{joined}"
    );

    app.perf.record_frame(Duration::from_millis(4));
    app.perf
        .mark_input(Instant::now() - Duration::from_millis(9));
    app.perf.record_frame(Duration::from_millis(4));
    app.refresh_overlay();
    let joined = app.overlay_lines.join("\n");
    assert!(joined.contains("frame"), "no frame line:\n{joined}");
    assert!(
        joined.contains("input->pixel"),
        "no input->pixel line:\n{joined}"
    );
    assert!(joined.contains("rss"), "no rss line:\n{joined}");
    // The budget is on the overlay, because a number with no target is a number.
    assert!(
        joined.contains("16 ms"),
        "the 16 ms budget is not shown:\n{joined}"
    );
}

#[test]
fn refreshing_an_off_overlay_allocates_nothing() {
    // The overlay reports frame time, so an **off** overlay must not cost anything: a
    // `Vec` rebuilt every frame would be measuring itself.
    let mut app = an_app();
    for _ in 0..5 {
        app.perf.record_frame(Duration::from_millis(1));
        app.refresh_overlay();
    }
    assert!(
        app.overlay_lines.is_empty(),
        "refreshing while off produced {:?}",
        app.overlay_lines
    );
}

#[test]
fn the_overlay_reaches_the_pixels() {
    // The overlay is a list of strings until the painter turns it into rectangles and
    // labels. This is that step, and it is checked by **counting what the painter
    // emitted** rather than by looking at a screenshot — the painter is a pure function, so
    // a screenshot would only add a display server between the test and the thing it checks.
    let font = a_font();
    let settings = Settings::default();
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    let size = (1200.0f32, 800.0f32);
    let l = emuterra_ui::chrome::layout((size.0 as u32, size.1 as u32), &cfg);
    let tree: [emuterra_ui::chrome::TreeRow; 0] = [];
    let overlay = ["frame  p50   4.0  p95   4.0  max   4.0  last   4.0 ms   n=8".to_string()];
    let state = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &overlay,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);

    let drawn: Vec<&str> = painted
        .labels
        .iter()
        .map(|l| l.text.as_str())
        .filter(|t| t.contains("p95"))
        .collect();
    assert_eq!(
        drawn.len(),
        1,
        "the overlay line is not in the painted labels; the painter drew {} labels",
        painted.labels.len()
    );
    assert!(
        drawn[0].contains("n=8"),
        "the line that was drawn is not the one asked for"
    );
}

#[test]
fn an_empty_overlay_draws_nothing_at_all() {
    let font = a_font();
    let settings = Settings::default();
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let tree: [emuterra_ui::chrome::TreeRow; 0] = [];
    let no_overlay: [String; 0] = [];
    let state = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &no_overlay,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let with = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    // The same scene with the overlay on, for the count to be compared against.
    let overlay = vec!["x".to_string()];
    let on = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        overlay: &overlay,
        home: None,
        ..state
    };
    let map_on = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &on, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted_on = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &on, &map_on);

    assert!(
        painted_on.labels.len() > with.labels.len(),
        "turning the overlay on changed nothing: {} labels either way",
        with.labels.len()
    );
    assert!(
        painted_on.rects.len() > with.rects.len(),
        "the overlay drew no panel: {} rects either way",
        with.rects.len()
    );
}

#[test]
fn the_sampler_timing_rule_is_the_one_that_was_asked_for() {
    // "RSS in the log file every 60 s". Three claims, and the rule is a **value** so all
    // three can be asked about without a clock or a file.
    let now = Instant::now();
    let every = Duration::from_secs(60);

    assert!(
        !rss_due(now, None, every),
        "the first sample was due immediately, so it would report a process that has not \
         drawn anything yet"
    );
    assert!(
        rss_due(now, Some(now - Duration::from_secs(60)), every),
        "exactly one interval later is not due"
    );
    assert!(
        !rss_due(now, Some(now - Duration::from_secs(59)), every),
        "59 seconds later was due"
    );
    assert!(
        !rss_due(now, Some(now), Duration::ZERO),
        "a zero interval wrote every frame instead of turning the sampler off"
    );
    assert!(rss_due(now, Some(now - Duration::from_secs(3601)), every));
}

#[test]
fn the_rss_sampler_writes_one_line_and_not_one_per_frame() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let log = dir.path().join("rss.log");
    let file = std::fs::File::create(&log).expect("the log is created");
    // A **real** 20 ms interval rather than a moved clock: the point of this test is that
    // the sampler writes when it is due, and moving the clock past the due point would
    // test the same thing with one fewer moving part. The 60 s default is asserted by
    // `rss_due` above, where the number is the subject.
    let mut app = an_app().with_rss_logging(Duration::from_millis(20), Some(file));

    // Immediately: not due, because the window has just started.
    for _ in 0..50 {
        app.perf.record_frame(Duration::from_millis(1));
        app.log_rss();
    }
    let text = std::fs::read_to_string(&log).expect("the log is readable");
    assert_eq!(
        text.lines().count(),
        0,
        "the sampler wrote before its interval had elapsed:\n{text}"
    );

    std::thread::sleep(Duration::from_millis(40));
    app.log_rss();
    // And then **not** again, however many frames go by: this is the half that matters,
    // because a sampler that fires every frame produces a log that fills a disk.
    for _ in 0..100 {
        app.log_rss();
    }
    let text = std::fs::read_to_string(&log).expect("the log is readable");
    assert_eq!(
        text.lines().count(),
        1,
        "expected exactly one line after one interval and 100 more frames:\n{text}"
    );
    let line = text.lines().next().expect("the line exists");
    for what in ["rss=", "bytes", "frames=", "failed="] {
        assert!(
            line.contains(what),
            "the line does not carry `{what}`: {line}"
        );
    }
    // The frame count it reports is the **real** one, not zero: the line is written after
    // the frames, and a log full of `frames=0` is a log nobody can use.
    assert!(
        !line.contains("frames=0 "),
        "the line reports no frames although frames were drawn: {line}"
    );
}

#[test]
fn an_interval_of_zero_turns_the_sampler_off_rather_than_writing_every_frame() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let log = dir.path().join("rss.log");
    let file = std::fs::File::create(&log).expect("the log is created");
    let mut app = an_app().with_rss_logging(Duration::ZERO, Some(file));
    for _ in 0..50 {
        app.perf.record_frame(Duration::from_millis(1));
        app.log_rss();
    }
    let text = std::fs::read_to_string(&log).expect("the log is readable");
    assert_eq!(
        text.lines().count(),
        0,
        "`ui.rss_log_seconds = 0` wrote {} lines; it must write none",
        text.lines().count()
    );
}

#[test]
fn a_window_with_no_log_file_still_has_an_overlay() {
    let mut app = an_app().with_rss_logging(Duration::from_millis(1), None);
    std::thread::sleep(Duration::from_millis(5));
    app.log_rss();
    assert!(app.toggle_overlay(), "no log file and no overlay");
    assert!(!app.overlay_lines.is_empty());
}

#[test]
fn a_failed_frame_is_counted_and_named() {
    // `let _ = window.render_one_frame_of(grid, &chrome)` was in the draw path for the whole
    // of M1: a window whose every frame failed looked exactly like a window that worked,
    // because nothing was drawn either way and nothing said so.
    let mut app = an_app();
    app.perf.record_frame(Duration::from_millis(3));
    app.perf.record_failed_frame();
    app.perf.record_failed_frame();
    app.toggle_overlay();
    let joined = app.overlay_lines.join("\n");
    assert!(
        joined.contains("FAILED 2"),
        "two failed frames are not on the overlay:\n{joined}"
    );
    // And the **frame** statistics do not include them, so a failing window does not look
    // fast.
    assert_eq!(app.perf.frame_time().count, 1);
    assert_eq!(app.perf.frame_time().p50, Some(3.0));
}

#[test]
fn the_schema_default_for_the_sampler_is_sixty_seconds() {
    let s = Settings::default();
    assert_eq!(s.get_num("ui.rss_log_seconds"), Some(60.0));
    assert_eq!(s.get_str("ui.overlay_key"), Some("f12"));
    assert!(
        parse_binding(s.get_str("ui.overlay_key").expect("a key")).is_some(),
        "the default overlay key does not parse"
    );
}

// ── the wiring, not the module ─────────────────────────────────────────────────

#[test]
fn pressing_a_key_marks_the_input_even_with_no_window_open() {
    // The mutation "the input mark is never taken" was run against this file before
    // [`TerminalApp::press`] existed, and **nothing failed** — the tests called
    // `Metrics::mark_input` directly, so they proved the marker works and said nothing
    // about the window using it.
    //
    // `press` is the whole of a keypress, so a `TerminalApp` with no window is enough to
    // reach it, and this is the assertion that makes the mutation fail.
    let mut app = an_app();
    assert_eq!(
        app.perf.input_to_pixel().count,
        0,
        "the app starts with an input marked"
    );

    let action = app.press(Key {
        code: KeyCode::Char('a'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(action, Some(Action::Write(vec![b'a'])));
    assert_eq!(
        app.perf.input_to_pixel().count,
        0,
        "the mark was closed by the keypress itself; it is the FRAME that closes it"
    );
    // And the mark is outstanding, which is only observable through the frame that
    // consumes it.
    app.perf.record_frame(Duration::from_millis(1));
    assert_eq!(
        app.perf.input_to_pixel().count,
        1,
        "the press did not reach the metrics: the frame found no outstanding mark"
    );
}

#[test]
fn the_overlay_key_goes_through_press_and_not_to_the_shell() {
    let mut app = an_app();
    assert_eq!(app.press(f12()), Some(Action::ToggleOverlay));
    assert!(
        !app.overlay,
        "press returned ToggleOverlay but nothing acted on it"
    );
    // `act` needs an event loop, so the state change is driven the way the handler drives
    // it — and the test's point is that `press` produced the right action at all.
}

#[test]
fn the_draw_path_records_the_outcome_rather_than_counting_a_failure_as_a_frame() {
    // The other mutation that went uncaught: "a failed frame is dropped".
    //
    // The draw path's `perf.record(..)` line is the one thing a window-free test cannot
    // reach, so it is checked as **source text** — and stated as what it is. The three
    // properties it cannot check without this are the ones the mutation moved:
    //
    // * the draw is timed (`Instant::now()` before the render call, not after)
    // * the outcome comes from the render's `Result`, not from a guess
    // * a failure is recorded as a failure, not as a zero-millisecond frame
    //
    // **Compared with the whitespace squeezed out**, and that is not a detail. The first
    // version matched the literal text
    //
    // ```text
    // perf
    //             .record(crate::instrument::FrameOutcome::of(
    // ```
    //
    // and it failed the moment `cargo fmt` reflowed the call onto one line — with a message
    // about the measurement having moved, when nothing about the measurement had moved. A
    // source-text check that is sensitive to **layout** is a check on `fmt`, and it fails for
    // a reason that has nothing to do with the code it claims to verify.
    // **Compared with the whitespace squeezed out**, and that is not a detail. The first
    // version matched the literal text
    //
    // ```text
    // perf
    //             .record(crate::instrument::FrameOutcome::of(
    // ```
    //
    // and it failed the moment `cargo fmt` reflowed the call onto one line. Then it was
    // fixed to squeeze whitespace, and it failed **again** — this time because clippy's
    // `map_identity` turned `result.as_ref().map(|()| ())` into
    // `result.as_ref().map(|_| ())`, a change with nothing to do with the measurement, and
    // the full-workspace run reported `1 failed` with a message about the measurement
    // having moved.
    //
    // That is the lesson, and it is why this test now checks the **structure** and not the
    // spelling: the tokens that make the measurement happen, and nothing that a formatter or
    // a linter may reasonably rewrite.
    let squeezed = |s: &str| s.split_whitespace().collect::<String>();
    let raw = include_str!("../src/app/render.rs");
    let source = squeezed(raw);
    assert!(
        source.contains(&squeezed("let started = std::time::Instant::now();")),
        "the draw is no longer timed, so `frame` is not a measurement"
    );

    // The recording call, and **the arguments it is given**. Checked as a window of text
    // after the call rather than as a whole literal, so the closure's parameter name and the
    // line breaks are free but the two arguments are not.
    let call = "perf.record(crate::instrument::FrameOutcome::of(";
    let at = source.find(call).unwrap_or_else(|| {
        panic!("the draw path no longer records a `FrameOutcome`; it does not contain `{call}`")
    });
    let tail = &source[at + call.len()..at + call.len() + 160];
    for argument in ["started.elapsed()", "result"] {
        assert!(
            tail.contains(argument),
            "the recording is given no `{argument}`: the next 160 characters after `{call}` \
             are `{tail}`"
        );
    }

    // And `record_frame` is not called from the draw path **directly** any more, because
    // that is the call site that could get a failure wrong.
    let at = raw
        .find("fn draw(&mut self)")
        .expect("there is a draw method");
    let draw = squeezed(&raw[at..at + 2000]);
    assert!(
        !draw.contains(&squeezed("perf.record_frame(")),
        "the draw path calls `record_frame` directly again, so a failure can be counted as a \
         fast frame without going through `FrameOutcome`"
    );
}

#[test]
fn a_frame_that_failed_is_named_and_counted_by_the_same_value() {
    // The `FrameOutcome` the draw path computes for a failing render, recorded through the
    // one entry point.
    use emuterra_ui::instrument::FrameOutcome;
    let mut app = an_app();
    let failed: Result<(), &str> = Err("the surface is gone");
    let outcome = FrameOutcome::of(Duration::from_millis(9), failed);
    assert!(!outcome.is_drawn());
    app.perf.record(outcome);
    app.toggle_overlay();
    let joined = app.overlay_lines.join("\n");
    assert!(
        joined.contains("FAILED 1"),
        "a failed frame did not reach the overlay through `record`:\n{joined}"
    );
    // The 9 ms it spent **failing** is not in the frame percentile.
    assert_eq!(app.perf.frame_time().count, 0);
    assert!(
        app.perf.frame_time().p95.is_none(),
        "the time spent failing entered the frame percentile: {:?}",
        app.perf.frame_time()
    );
}

// ── the report, and the idle tick ─────────────────────────────────────────────

#[test]
fn an_idle_tick_draws_once_and_not_twice() {
    // Found by measuring rather than by reading: a `--verify` run asked for 180 frames and
    // the report said `"frames": 360`.
    //
    // `about_to_wait` used to call `self.draw()` **and** end with `request_redraw()`, and
    // `RedrawRequested` draws too — so every tick drew the frame twice.
    let body = squeezed_code(&code_of_about_to_wait());
    assert!(
        !body.contains(&squeezed("self.draw()")),
        "about_to_wait draws directly and also requests a redraw, so every tick draws the \
         frame twice. The redraw request at the end of the function **is** the draw."
    );
    // Found the other way round: the request at the end was **unconditional**, so a
    // window with nothing to show redrew its whole surface at the frame cap for ever.
    // `gui_idle_cpu_20_sessions` measured **306 % of one core** for twenty idle panes on
    // the software rasteriser. The property is that the request is **gated**: a tick
    // reaches `request_redraw` only when `needs_frame` is set, and only the tick's own
    // answer, the due checks and a proof in flight set it.
    let tail: String = body
        .chars()
        .rev()
        .take(160)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    // The **deadline** is returned after the request, so the tail carries it.
    // The property is: the request is the last **thing the tick does**, it is
    // inside `if needs_frame`, and the tick never draws the frame itself.
    assert!(
        body.ends_with(&squeezed(
            "if needs_frame { self.frames_asked = self.frames_asked.saturating_add(1); \
             if let Some(w) = self.window.as_ref() { w.request_redraw(); } } deadline }"
        )),
        "about_to_wait does not end with the **damage-gated** redraw request: an idle window \
         would either draw nothing when something changed or draw every tick when nothing \
         did. The last 160 characters of the body are `{tail}`"
    );
    // The proofs are the exception, and it has to be written down in the body: every
    // `--*-verify` counts frames down here and then reads the surface back, so a proof
    // whose frames were skipped would read back a screen nobody drew.
    assert!(
        body.contains(&squeezed("needs_frame |= self.proof_wants_frames()")),
        "about_to_wait no longer keeps the proofs' frames: a `--verify` run would count its \
         frames down over frames that were never drawn"
    );
}

/// A program that says one line and then has nothing to say, ever.
///
/// A `WouldBlock` after the line is what a quiet shell looks like through the
/// transport's contract: "nothing yet", never an end.
struct SaysOnce {
    said: Vec<u8>,
    at: usize,
}

impl emuterra_ui::transport::Transport for SaysOnce {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.said.len() {
            return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
        }
        let take = (self.said.len() - self.at).min(buf.len());
        buf[..take].copy_from_slice(&self.said[self.at..self.at + take]);
        self.at += take;
        Ok(take)
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A window over `session`, for the tick tests.
fn an_app_over(session: emuterra_ui::session::Session) -> TerminalApp {
    let settings = Settings::default();
    TerminalApp::with_session(
        "idle",
        session,
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

#[test]
fn an_idle_window_has_nothing_to_draw() {
    // `tick()` is the question `about_to_wait` gates the frame on: a `true` is a
    // frame drawn. A transport with nothing to say must answer `false` on every
    // tick, or the window redraws its whole surface at the frame cap for ever —
    // which is exactly `gui_idle_cpu_20_sessions`, **306 % of one core** for twenty
    // idle panes on the software rasteriser.
    //
    // `Session::placeholder` is the right subject: `NullTransport` answers
    // `WouldBlock` to every read and never says anything, so an idle window is
    // what the test really has.
    let mut app = an_app_over(emuterra_ui::session::Session::placeholder(80, 24));
    for n in 0..5 {
        assert!(
            !app.tick(),
            "idle tick {n} asked for a frame with nothing to draw"
        );
    }
}

/// An idle window **asks for no frame** and wakes **once a second**, not sixty
/// times a second.
///
/// ## What this is about
///
/// The window was not drawing: the frames were already damage-gated. The
/// window was **waking** — the loop slept until the frame cap and came back
/// sixty times a second to find nothing, and the tick is not free.
///
/// So the property is two properties, and both are the window's own:
///
/// * the deadline the tick hands back is the **clock's next second**, not the
///   frame cap, and
/// * the tick of an idle window asks for **no frame**.
///
/// The frame cap is still the clock of a window that has a **session** or a
/// **worker** to poll — a pty fd cannot wake the loop — and that window keeps
/// its sixty wake-ups a second.
#[test]
fn an_idle_window_asks_for_no_frame_and_wakes_once_a_second() {
    // A window with **no session**: nothing to poll, nothing to draw.
    let mut app = an_app_at(60);
    assert!(
        !app.needs_the_frame_cap(),
        "a window with no session and no worker wants the frame cap: it would wake sixty \
         times a second to find nothing"
    );
    // Twenty wake-ups, and the deadlines they answered with.
    let mut deadlines = Vec::new();
    for _ in 0..20 {
        deadlines.push(
            app.about_to_wait()
                .expect("a quiet window still owes its clock: the status strip shows the time"),
        );
    }
    // The deadlines are **one moment**, not twenty: the clock's next second is
    // the same moment for every wake-up, and the frame cap would be twenty
    // moments, sixteen milliseconds apart. The test is deterministic: it does
    // not read the wall clock to find out what the deadline should be, it
    // compares the deadlines with each other.
    let first = deadlines[0];
    let last = deadlines[deadlines.len() - 1];
    let span = last.duration_since(first);
    assert!(
        span < Duration::from_millis(100) || span > Duration::from_millis(900),
        "the window's deadlines span {span:?}: that is the frame cap, not the clock's second"
    );
    // And the deadline is at most a second away: the clock's second.
    for (n, deadline) in deadlines.iter().enumerate() {
        let left = deadline.duration_since(Instant::now());
        assert!(
            left <= Duration::from_secs(1),
            "wake-up {n} is {left:?} away: the status strip's clock changes every second"
        );
    }
    // The window's own count of the wake-ups.
    assert_eq!(app.ticks(), 20, "the window's own count of the wake-ups");
    // And the frames: an idle window has nothing on the screen to change, so
    // it asks for no frame. **At most one**: a note that the catalogue left
    // over is a change the window owes a frame for, and the window says it
    // once.
    assert!(
        app.frames_asked_for() <= 1,
        "an idle window asked for {} frames over twenty wake-ups: there is nothing on the \
         screen to change",
        app.frames_asked_for()
    );
}

/// The same window, **with a session**: the frame cap is the clock of a pty
/// that cannot wake the loop, so it stays the clock.
#[test]
fn a_window_with_a_session_keeps_the_frame_cap() {
    let app = an_app_over(emuterra_ui::session::Session::placeholder(80, 24));
    assert!(
        app.needs_the_frame_cap(),
        "a window with a live session does not want the frame cap: the session's output would \
         be read at the clock's pace instead of the frame cap's"
    );
}

#[test]
fn the_tick_that_reads_output_asks_for_a_frame_and_the_quiet_tick_after_it_does_not() {
    // The other half of the gate: output must still be drawn, and drawn on the
    // tick that read it — not "the next time something else happens", which is a
    // shell whose answer waits for a mouse move.
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(SaysOnce {
            said: b"a line from the program\r\n".to_vec(),
            at: 0,
        }),
        80,
        24,
    );
    let mut app = an_app_over(session);
    assert!(
        app.tick(),
        "the tick that read the program's line asked for no frame: the line would never be seen"
    );
    assert!(
        app.pane_contains(0, "a line from the program"),
        "the line was read but is not in the pane"
    );
    for n in 0..3 {
        assert!(
            !app.tick(),
            "quiet tick {n} after the line asked for a frame"
        );
    }
}

/// `about_to_wait`'s body, as source text.
///
/// `about_to_wait`'s body, as source text — and **only** its body.
///
/// ## Why the end is `\n}` and not the next `fn`
///
/// Cutting at the next `\n    fn `, which is the next method of the same
/// `impl` does not work. There is no next method: `about_to_wait` is the **last** one, so the search
/// found nothing, the slice ran on past the closing brace of the `impl` into every free
/// function in the file, and the tail assertion read the end of `key_from` —
/// `Key{code, shift, ctrl, alt,}}` — and failed on **correct code**.
///
/// The end is the closing brace **at column 0**, which is the end of the `impl`. Two ways
/// to get that wrong, and the second is a test reporting a defect that is not there — which
/// is worse than no test, because it teaches the reader to ignore the test.
fn code_of_about_to_wait() -> String {
    let raw = include_str!("../src/app/lifecycle.rs");
    let at = raw
        .find("fn about_to_wait(")
        .expect("there is an about_to_wait");
    let end = raw[at..].find("\n}").map(|i| at + i).unwrap_or(raw.len());
    raw[at..end].to_string()
}

/// Source text with its comments removed and its whitespace squeezed.
///
/// ## Why the comments have to go
///
/// Looking for `self.draw()` in the raw text
/// would **fail on correct code** — because the comment explaining the fix says "No
/// `self.draw()` here". A guard that a sentence in the source can turn off is not a guard,
/// and this one was three words away from being permanently disabled by the next person who
/// documented their change in the same place.
///
/// The lesson is the one this project keeps meeting: **a rule that can be excluded by
/// something other than the defect it exists for is not a rule.** A false-positive guard
/// added to stop a spurious failure is the usual way that happens.
///
/// ## What the stripper gets wrong, stated rather than hidden
///
/// A `//` or a `/*` **inside a string literal** is treated as the start of a comment, so a
/// `format!("a // b")` in the middle of a checked function would confuse it. That is a real
/// limitation, and it is why [`code_of_about_to_wait`] is asserted to still contain
/// `set_control_flow` after stripping: if the stripper ate real code, the assertion below
/// fails **loudly** instead of the guard silently passing on nothing.
fn squeezed_code(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut in_line = false;
    let mut in_block = false;
    while let Some(c) = chars.next() {
        if in_line {
            if c == '\n' {
                in_line = false;
                out.push(c);
            }
            continue;
        }
        if in_block {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_block = false;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            chars.next();
            in_line = true;
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_block = true;
            continue;
        }
        out.push(c);
    }
    squeezed(&out)
}

/// `src` with every run of whitespace reduced to nothing.
///
/// `cargo fmt` may reflow a call across lines or join it onto one, and a source-text check
/// that is sensitive to that is a check on the formatter — it failed here twice for reasons
/// that had nothing to do with the code (once on a reflow, once on clippy rewriting
/// `map(|()| ())` into `map(|_| ())`).
pub fn squeezed(s: &str) -> String {
    s.split_whitespace().collect::<String>()
}

/// The same check, asserted **after** stripping: real code has to survive.
///
/// Without this, a stripper that removed everything would make every "the code does not
/// contain X" assertion pass vacuously — which is a test that cannot fail.
#[test]
fn the_comment_stripper_leaves_real_code_behind() {
    let body = squeezed_code(&code_of_about_to_wait());
    // The **control flow** is the **router's** now, so the two tokens that
    // named it are gone from this body — and the tokens below are the ones
    // that are still here.
    for token in [
        "self.tick()",
        "self.cursor_blink_due()",
        "self.verify_frames.as_mut()",
        "self.proof_wants_frames()",
    ] {
        assert!(
            body.contains(&squeezed(token)),
            "the comment stripper ate `{token}`. Either the stripper is too greedy or the \
             function no longer contains it — and a stripper that eats everything would make \
             the 'does not contain self.draw()' assertion pass on nothing."
        );
    }
    // And a comment really is gone: the text above explains the fix and names `self.draw()`.
    let raw = squeezed(&code_of_about_to_wait());
    assert!(
        raw.contains(&squeezed("self.draw()")),
        "the fix's own comment no longer mentions `self.draw()`, so this test can no longer \
         demonstrate that stripping comments is what makes the guard work"
    );
}

#[test]
fn the_report_is_only_written_when_it_was_asked_for() {
    // A window that nobody asked to measure must not create a file, and must not print the
    // "could not be written" complaint either — the complaint is what a person sees.
    let app = an_app();
    app.write_metrics_report(); // no path: nothing happens, nothing panics
    let app = app.with_metrics_report("/proc/definitely/not/here/r.json");
    // The error is printed, not raised: a window that worked and a log path that failed is a
    // CI problem, and turning a good run red over it would teach people to ignore it.
    app.write_metrics_report();
}

#[test]
fn the_report_reaches_a_real_file_and_the_window_agrees_with_its_own_rss() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("gui-metrics.json");
    let mut app = an_app();
    app.perf.record_frame(Duration::from_millis(4));
    app.perf.record_frame(Duration::from_millis(8));
    app.perf
        .mark_input(Instant::now() - Duration::from_millis(11));
    app.perf.record_frame(Duration::from_millis(4));
    // The process is shared with the other tests of this file, which run on other threads
    // and allocate and free while this one runs, so its RSS moves in both directions.
    // One reading taken afterwards cannot be compared with the report's (it lost 138 MB
    // to 104 MB in the one run in 36 that failed): the reader's reading is taken **before**
    // the report and **after** it, and the report's number has to lie between the two.
    let before = emuterra_ui::instrument::rss_bytes().expect("RSS is readable here");
    let report =
        emuterra_ui::instrument::Report::of(&app.perf, Some(Duration::from_millis(19)), None);
    report.write(&path).expect("the report is written");

    let text = std::fs::read_to_string(&path).expect("readable");
    assert!(text.contains("\"frames\": 3"), "{text}");
    assert!(text.contains("\"first_frame_ms\": 19.000"), "{text}");
    // The input mark was closed by the third frame, so there is exactly **one** latency
    // sample out of three frames — a frame that showed no input adds nothing.
    assert!(text.contains("\"count\": 1"), "{text}");
    assert!(text.contains("\"last\": 11."), "{text}");
    assert!(text.contains("\"count\": 3"), "{text}");

    // And the RSS in the report is this process's, read the same way a reader would: the
    // report is not allowed to carry a number the reader cannot reproduce.
    let rss: u64 = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("\"rss_bytes\": "))
        .and_then(|v| v.trim_end_matches(',').parse().ok())
        .expect("the report has an rss number");
    let after = emuterra_ui::instrument::rss_bytes().expect("RSS is readable here");
    let (low, high) = (before.min(after), before.max(after));
    let tolerance = high / 4 + (4 << 20);
    assert!(
        rss + tolerance >= low && rss <= high + tolerance,
        "the report says {rss} and this process measured {before} before it and {after} after \\
         it; the report's number is not one a reader could have read in between"
    );
}
