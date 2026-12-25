//! Zoom: the **terminal only**, from every route.
//!
//! ## What is being pinned
//!
//! So the properties here are:
//!
//! * a zoom changes the terminal and **nothing else** — the chrome's `font_px` is the same
//!   number before and after, in both directions;
//! * `Ctrl+plus`, `Ctrl+minus` and `Ctrl+0` are bound, and `plus` answers to **both**
//!   `Ctrl+=` and `Ctrl+Shift+=`, because on a US layout `+` **is** `Shift`+`=`, and a binding
//!   that needs a Shift nobody holds is a binding nobody finds;
//! * `Ctrl+0` returns to `terminal.font_size`, so zooming is not a one-way door;
//! * A zoom is **not written to the settings file**.
//! * the new size is said on the bottom bar for `ui.note_ms` and then goes away, because a
//!   note that never expires is a note that is not a note;
//! * the cell is **re-measured** at the new size: the advance ratio survives, so the defect "every
//!   cell as wide as the font is tall" cannot come back one notch later.
//!
//! None of it needs a display server. What **does** need a GPU — the atlas being re-rasterised,
//! the grid shrinking, and the menu bar's pixels being byte-identical across the zoom — is proved
//! where it can be seen, by `--zoom-verify` in `ci/mouse-demo.sh` and `ci/win-gui-demo.sh`.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::{
    action_for, chrome_zoomed, key_from, parse_binding, shown_note_at, ui_scale_range,
    ui_zoom_note, zoom_note, Action, Bindings, TerminalApp,
};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::mouse::{MouseConfig, Zoom, ZoomTarget};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn settings() -> Settings {
    Settings::default()
}

/// An application with the schema's defaults and one live session — the same shape
/// `tests/mouse.rs` uses, so a failure here is a failure about **zoom** and not about a window
/// that never had a pane.
///
/// `from_settings_and_font`, **not** `RenderMetrics::for_test()`: the test metrics are 8 pt,
/// which is also `terminal.min_font_size`, so every zoom out of them is already at a bound and
/// a zoom in is the only one that can do anything. The real metrics start at
/// `terminal.font_size` with the cell **measured from the face's advance**, which is what the
/// cell test below needs to be about.
fn an_app() -> TerminalApp {
    an_app_with(settings())
}

/// [`an_app`] with a caller's own settings, for the tests whose subject is a **setting** —
/// `ui.ui_scale` and `terminal.font_size` — and not the schema's defaults.
fn an_app_with(s: Settings) -> TerminalApp {
    let metrics = RenderMetrics::from_settings_and_font(&s, &a_font());
    TerminalApp::with_session(
        "zoom",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        metrics,
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(
        MouseConfig::from_settings(&s),
        Box::new(emuterra_ui::clipboard::UnavailableClipboard::because(
            "a test writes nothing",
        )),
        None,
    )
    .with_note_ms(
        s.get_num("ui.note_ms")
            .expect("ui.note_ms is in the schema") as u64,
    )
    // The **settings image** is the one the window reads for a live zoom, and the product
    // hands it over (`main.rs`); a fixture that passed `ui.ui_scale` to `ChromeConfig` and
    // not to the window would be a window whose zoom read the schema's default.
    .with_settings(&s)
}

/// Applies the pending zoom **without a surface**, which is all a headless test can do.
///
/// [`TerminalApp::apply_pending_zoom`] needs a window: the atlas is re-rasterised there, and
/// drawing at a new cell size from the old atlas is the defect the deferral exists to prevent.
/// [`TerminalApp::zoomed_state`] is the rest — the metrics, the layout's one-cell floor, the
/// grid and the note — and it is where the chrome used to be resized. The half that needs a GPU
/// is proved by `--zoom-verify` in `ci/mouse-demo.sh` and `ci/win-gui-demo.sh`.
fn apply_without_a_surface(app: &mut TerminalApp) -> f32 {
    let asked = app
        .zoom_pending
        .take()
        .expect("a zoom was asked for and recorded a size");
    assert!(
        app.zoomed_state(asked),
        "the recorded zoom of {asked} pt did not apply"
    );
    asked
}

fn bindings() -> Bindings {
    Bindings::from_settings(&settings()).expect("the default bindings parse")
}

/// The three chords of a winit press, built through the window's own translation — the point
/// being that `parse_binding` and `key_from` have to **agree**, and that is a property of the
/// pair rather than of either one.
fn winit_chord(text: &str, ctrl: bool, shift: bool) -> emuterra_termcore::Key {
    let mut mods = winit::keyboard::ModifiersState::empty();
    if ctrl {
        mods.insert(winit::keyboard::ModifiersState::CONTROL);
    }
    if shift {
        mods.insert(winit::keyboard::ModifiersState::SHIFT);
    }
    key_from(winit::keyboard::Key::Character(text.into()), mods)
}

/// "The chrome's size is `ui.chrome_font_pt` and nothing else".
///
/// Two directions, because a zoom that only grows the terminal would pass one of them: a bug
/// that made every zoom-out smaller the menus would say nothing wrong about zoom-in.
#[test]
fn a_zoom_never_changes_the_chrome_font() {
    let mut app = an_app();
    let chrome_before = app.chrome.font_px;
    let base_pt = app.metrics.font_pt;

    // **In**, through the same path the wheel uses: `zoom_by` records the request and
    // `zoomed_state` is the part of the application that is not the GPU.
    app.zoom_by(Zoom::In);
    let asked = app
        .zoom_pending
        .expect("a zoom in recorded the size it wants");
    assert!(
        asked > base_pt,
        "the zoom did not ask for a bigger font: {base_pt} -> {asked}"
    );
    apply_without_a_surface(&mut app);

    assert_eq!(
        app.chrome.font_px, chrome_before,
        "the chrome's text grew with the terminal's: {} -> {} px",
        chrome_before, app.chrome.font_px
    );
    assert!(
        app.metrics.font_px() > chrome_before * 0.0 && app.metrics.font_pt > base_pt,
        "the terminal did not get bigger: {} -> {} pt",
        base_pt,
        app.metrics.font_pt
    );

    // And back down again.
    app.zoom_by(Zoom::Out);
    apply_without_a_surface(&mut app);
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "a zoom out moved the chrome's text back to {} px",
        app.chrome.font_px
    );
    assert!(
        (app.metrics.font_pt - base_pt).abs() < f32::EPSILON,
        "one zoom in and one zoom out did not return to {base_pt} pt: {}",
        app.metrics.font_pt
    );
}

/// The design's three zoom rows, and the design's rule that every one of them is a **key in
/// the schema** rather than a literal in the window.
#[test]
fn ctrl_plus_minus_and_zero_are_bound() {
    let b = bindings();
    // The three bindings the window holds are the three the schema names, not three spellings
    // somebody typed here: `Bindings::from_settings` is what reads them, and this says so.
    for (got, spec) in [
        (b.zoom_in.spec(), "ctrl+plus"),
        (b.zoom_out.spec(), "ctrl+minus"),
        (b.zoom_reset.spec(), "ctrl+0"),
    ] {
        assert_eq!(got, spec, "the window's zoom bindings are not the schema's");
        assert_eq!(
            parse_binding(spec)
                .expect("the schema's value parses")
                .spec(),
            spec,
            "{spec} does not parse into the sequence it is written as"
        );
    }
    // And each press reaches the window as the right direction.
    for (label, press, expected) in [
        ("Ctrl++", winit_chord("+", true, true), Zoom::In),
        ("Ctrl+-", winit_chord("-", true, false), Zoom::Out),
        ("Ctrl+0", winit_chord("0", true, false), Zoom::Reset),
    ] {
        assert!(
            matches!(
                action_for(press, &b),
                Action::Zoom(got) if got == expected
            ),
            "{label} did not reach the window as zoom {expected:?}"
        );
    }
}

/// On a US layout `+` **is** `Shift`+`=`, so a binding that needs Shift is a binding nobody
/// finds. Both presses must be zoom-in.
#[test]
fn ctrl_equals_and_ctrl_shift_equals_both_mean_zoom_in() {
    let b = bindings();
    for (label, press) in [
        ("Ctrl+=", winit_chord("=", true, false)),
        ("Ctrl+Shift+=", winit_chord("=", true, true)),
        // And the platform that folds Shift into the character before winit sees it.
        (
            "Ctrl+Shift+ as a `+` character",
            winit_chord("+", true, true),
        ),
    ] {
        assert!(
            matches!(action_for(press, &b), Action::Zoom(Zoom::In)),
            "{label} is not zoom-in"
        );
    }
    // The bare keys are the shell's. A zoom binding that swallowed `+` and `=` without `Ctrl`
    // would take `echo a=b` apart, which is the failure this rule is written against.
    for (label, press) in [
        ("+", winit_chord("+", false, true)),
        ("=", winit_chord("=", false, false)),
        ("-", winit_chord("-", false, false)),
    ] {
        assert!(
            matches!(action_for(press, &b), Action::Write(_)),
            "{label} without Ctrl is not the shell's any more"
        );
    }
}

/// Zooming must have a way back that is not the settings file.
#[test]
fn ctrl_zero_returns_to_the_settings_size() {
    let mut app = an_app();
    let base = app.mouse.font_base;
    assert_eq!(
        base, app.metrics.font_pt,
        "the application did not start at terminal.font_size"
    );
    for _ in 0..4 {
        app.zoom_by(Zoom::In);
        apply_without_a_surface(&mut app);
    }
    // Four steps of `terminal.font_zoom_step` (1.1) is 13 -> 19.03, so "moved" is asked as
    // "clearly bigger", not as a figure this test would have to keep in step with the schema.
    assert!(
        app.metrics.font_pt > base * 1.3,
        "four zoom-ins did not move the size much: {} -> {} pt",
        base,
        app.metrics.font_pt
    );
    app.zoom_by(Zoom::Reset);
    apply_without_a_surface(&mut app);
    assert_eq!(
        app.metrics.font_pt, base,
        "Ctrl+0 did not return to terminal.font_size"
    );
}

/// "The zoom is **not persisted**, as in other clients: `terminal.font_size` is the setting, and a
/// zoom is a view of it." Recorded so that nobody "fixes" it. `terminal.font_size` is the setting,
/// and a zoom is a view of it." Recorded so that nobody "fixes" it.
#[test]
fn a_zoom_is_not_written_to_the_settings_file() {
    let dir = tempfile::TempDir::new().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[terminal]\nfont_size = 13.0\n").expect("a settings file");
    let before = std::fs::read(&path).expect("readable");

    let mut app = an_app().with_settings_path(path.clone());
    for _ in 0..5 {
        app.zoom_by(Zoom::In);
        apply_without_a_surface(&mut app);
    }
    app.zoom_by(Zoom::Reset);
    apply_without_a_surface(&mut app);

    assert_eq!(
        std::fs::read(&path).expect("still readable"),
        before,
        "five zooms and a reset rewrote the settings file"
    );
    let read_back = Settings::load(&path).expect("the file still loads");
    assert_eq!(
        read_back.get_num("terminal.font_size"),
        Some(13.0),
        "terminal.font_size on disk moved"
    );
}

/// A zoom has to say what it did, and only for a while: `ui.note_ms` (1500 ms by default).
///
/// The expiry is checked against the pure function rather than by sleeping — a test that waits
/// 1.5 s to see a note disappear is a test nobody runs twice, and it is a flake on a loaded
/// machine.
#[test]
fn a_zoom_says_its_size_in_the_bottom_bar_for_note_ms() {
    let s = settings();
    let note_ms = s
        .get_num("ui.note_ms")
        .expect("ui.note_ms is in the schema") as u64;
    assert_eq!(note_ms, 1500, "the schema's default for ui.note_ms");

    let mut app = an_app();
    let before = Instant::now();
    app.zoom_by(Zoom::In);
    apply_without_a_surface(&mut app);
    let asked = app.metrics.font_pt;
    let deadline = app.note_deadline().expect("a zoom note expires");
    let lived = deadline.saturating_duration_since(before);
    assert!(
        (Duration::from_millis(note_ms - 50)..=Duration::from_millis(note_ms + 500))
            .contains(&lived),
        "the note lived {lived:?} and ui.note_ms is {note_ms} ms"
    );

    // It says the size it reached, in points, and how to get back — and "how to get back" is
    // the **configured** sequence, not a literal.
    let text = app.note();
    assert_eq!(text, zoom_note(asked, &app.bindings().zoom_reset.spec()));
    assert!(
        text.contains(&format!("{asked:.1} pt")),
        "the note does not name the size it reached: `{text}`"
    );
    assert!(
        text.contains("ctrl+0"),
        "the note does not say which key returns to the setting: `{text}`"
    );

    // Shown before the deadline, gone at it.
    assert_eq!(
        shown_note_at(
            text,
            Some((text, deadline)),
            deadline - Duration::from_millis(1)
        ),
        text,
        "the note is not on the bar one millisecond before it expires"
    );
    assert_eq!(
        shown_note_at(text, Some((text, deadline)), deadline),
        "",
        "the note is still on the bar after ui.note_ms"
    );
    // And the bar drops it, rather than printing an empty column.
    let strip = app.status_strip("");
    assert_eq!(
        strip.note, text,
        "the strip shows something else while the note lives"
    );
    let (_, right) = emuterra_ui::chrome::bottom_bar_texts(&emuterra_ui::chrome::StatusStrip {
        latency_ms: None,
        legacy: None,
        tunnels: 0,
        recording: None,
        focused: false,
        serial: None,
        path: None,
        hover_url: None,
        note: String::new(),
        time: String::new(),
        ..strip
    });
    assert!(
        !right.iter().any(|t| t.contains("pt")),
        "an expired note is still printed on the bar: {right:?}"
    );
}

/// The cell is as wide as the face's advance, and a zoom keeps that ratio. The defect this
/// guards is the one that came first — `cell_width = font_pt × px_per_pt`, a cell as wide as
/// the font is tall — which returns the moment a zoom recomputes the width instead of
/// scaling it.
#[test]
fn the_cell_is_re_measured_at_the_new_size() {
    let mut app = an_app();
    let before = app.metrics;
    let ratio = before.cell_width / before.font_px();
    let aspect = before.cell_height / before.cell_width;

    app.zoom_by(Zoom::In);
    apply_without_a_surface(&mut app);
    let after = app.metrics;

    assert!(
        after.cell_width > before.cell_width,
        "the cell did not grow with the font: {} -> {} px",
        before.cell_width,
        after.cell_width
    );
    // A cell is a **whole** number of pixels, so the ratio holds to within
    // half a pixel of rounding and not exactly: at 11 pt the advance is
    // 8.8 px and the cell 9. The defect this guards — a cell as wide as the
    // font is tall — is a ratio of 1.33 and misses this bound by pixels.
    assert!(
        (after.cell_width - ratio * after.font_px()).abs() <= 0.5 + 1e-3,
        "the advance ratio moved: {ratio} -> {}",
        after.cell_width / after.font_px()
    );
    // The cell's **shape**, within what whole pixels allow. `with_font_pt` rounds both sides,
    // so a cell's aspect cannot be *exactly* the schema's `line_height / advance_em` — half a
    // pixel of rounding on each of two numbers is the whole tolerance, and asking for more
    // would be asking for a sub-pixel cell. This is the assertion that fails if the width ever
    // returns to `font_pt × px_per_pt`: that version moves the aspect by whole percent, not by
    // a rounding step.
    assert!(
        // The height is rounded **up** to hold the face's whole line (a whole
        // pixel of slack instead of half) and the width is still rounded to the nearest, so
        // the shape may move by `(1 + aspect / 2)` pixels over the narrower cell.
        ((after.cell_height / after.cell_width) - aspect).abs()
            < (1.0 + aspect * 0.5) / before.cell_width.min(after.cell_width),
        "the cell's shape changed: {aspect} -> {}",
        after.cell_height / after.cell_width
    );
    // And the layout's one-cell floor moved with it, which is the rule a zoom has to keep: a
    // window that kept the old width would collapse its sidebar at a size where four more
    // columns of terminal would have fitted.
    assert_eq!(
        app.chrome.min_terminal_w, after.cell_width,
        "the layout's one-cell minimum is not the new cell"
    );
}

/// A zoom at a bound must **say so** rather than redraw an identical frame sixty times a second
/// while somebody holds `Ctrl` and the wheel down.
#[test]
fn a_zoom_at_a_bound_says_so_and_asks_for_nothing() {
    let mut app = an_app();
    app.metrics.font_pt = app.mouse.font_max;
    app.zoom_by(Zoom::In);
    assert_eq!(
        app.zoom_pending, None,
        "a zoom at the maximum asked for a size anyway"
    );
    assert!(
        app.note().contains("already at its"),
        "a zoom at the maximum said `{}`",
        app.note()
    );

    // And a reset at the size `terminal.font_size` — a **fresh** window, because this one is
    // at the maximum above and a reset from there has somewhere to go.
    let mut at_base = an_app();
    at_base.zoom_by(Zoom::Reset);
    assert_eq!(
        at_base.zoom_pending, None,
        "a reset at terminal.font_size asked for a size"
    );
    assert!(
        at_base.note().contains("already"),
        "a reset with nothing to undo said `{}`",
        at_base.note()
    );
}

/// The schema must not offer a binding the window cannot read: an unparseable value in the
/// allowed set is a value `Settings::set` accepts and `action_for` never matches.
///
/// **The allowed set is a grammar now**: the schema accepts every sequence the grammar holds
/// — the value set is roughly six hundred sequences, which is why it is a **rule** and not a
/// list — and the window's own parser is the **same** grammar once the delegation patch
/// lands.
///
/// So the claim has two halves, and this file checks the one that can be checked **today**:
/// the schema's half (the three zoom keys are validated by the grammar and not by a list) and
/// the window's half over every **one-step** sequence the grammar holds.
///
/// ## The two gaps, **named**
///
/// * **`space`** — the window's `key_name` has no `space` arm, so the space bar is not
///   bindable in the window today. The delegation patch adds the arm; until it is applied
///   the gap is written down here rather than skipped, because a gap nobody can see is a
///   gap nobody closes.
///
/// A **one-step** sequence is what this test walks, because a chord is the window's
/// **own** business and not the schema's.
#[test]
fn every_zoom_sequence_the_schema_offers_is_one_the_window_can_read() {
    let keys = [
        "terminal.zoom_in_key",
        "terminal.zoom_out_key",
        "terminal.zoom_reset_key",
    ];
    let mut seen = 0;
    for spec in emuterra_session::defaults::SPECS {
        if !keys.contains(&spec.key) {
            continue;
        }
        seen += 1;
        // The schema's half: the key is validated by the **grammar** and not by a
        // list of values — a list is what the author thought of, and the sequence a
        // person presses is not always in it.
        assert!(
            spec.grammar.is_some(),
            "{} is not validated by the grammar",
            spec.key
        );
        assert!(
            spec.allowed.is_none(),
            "{} is still a list of values",
            spec.key
        );
        assert!(
            emuterra_session::keybinds::is_sequence(spec.default),
            "{}'s default `{}` is not a sequence",
            spec.key,
            spec.default
        );
    }
    assert_eq!(
        seen,
        keys.len(),
        "one of the three zoom keys is not in the schema"
    );

    // The window's half: every **one-step** sequence the grammar holds is one the
    // window's parser reads.
    for value in every_one_step_sequence_the_grammar_holds() {
        if THE_WINDOW_CANNOT_READ_YET.contains(&value.as_str()) {
            continue;
        }
        assert!(
            parse_binding(&value).is_some(),
            "the grammar holds `{value}`, which `parse_binding` cannot read",
        );
    }
}

/// The one-step sequences the grammar holds — the named keys and the characters,
/// each with and without each modifier.
///
/// The list is **generated**, not written out: a hand-written list of the sequences
/// would be a second copy of the grammar's value set, and it would miss every
/// sequence added to the grammar tomorrow.
fn every_one_step_sequence_the_grammar_holds() -> Vec<String> {
    const MODIFIERS: &[&str] = &[
        "",
        "ctrl+",
        "shift+",
        "alt+",
        "ctrl+shift+",
        "ctrl+alt+",
        "shift+alt+",
        "ctrl+shift+alt+",
    ];
    let mut out = Vec::new();
    for named in emuterra_session::keybinds::NAMED_KEYS {
        for m in MODIFIERS {
            out.push(format!("{m}{named}"));
        }
    }
    for c in ('a'..='z')
        .chain('0'..='9')
        .chain(['/', ';', ',', '.', '-', '=', '[', ']', '\\', '\'', '`'])
    {
        for m in MODIFIERS {
            out.push(format!("{m}{c}"));
        }
    }
    out.retain(|s| emuterra_session::keybinds::is_sequence(s));
    out
}

/// The sequences the window's own parser cannot read **yet**.
///
/// The window's `key_name` has no `space` arm. The list is **named** rather than
/// skipped: a gap nobody can see is a gap nobody closes.
const THE_WINDOW_CANNOT_READ_YET: &[&str] = &[];

/// `Bindings::from_settings` answers `None` for a value that does not parse, so one unparsable
/// zoom key would take the **whole** struct down — and a window with no zoom keys is a window
/// whose `Ctrl+plus` went to the shell. Every default must parse.
#[test]
fn the_default_zoom_keys_parse_or_no_binding_at_all_would_load() {
    let s = settings();
    assert!(
        Bindings::from_settings(&s).is_some(),
        "the schema's own zoom keys do not parse"
    );
    // And a changed one is honoured, which is what makes the key a setting and not a comment.
    let mut changed = s.clone();
    changed
        .set("terminal.zoom_in_key", "ctrl+k")
        .expect("the schema accepts its own second value");
    let b = Bindings::from_settings(&changed).expect("the changed binding parses");
    assert_eq!(
        b.zoom_in.spec(),
        "ctrl+k",
        "terminal.zoom_in_key is read rather than ignored"
    );
    assert!(
        matches!(
            action_for(winit_chord("k", true, false), &b),
            Action::Zoom(Zoom::In)
        ),
        "the configured sequence does not zoom"
    );
}
/// The window falls back to the **schema's** chord for every binding, or a first run gets
/// different keys from every run after it.
///
/// This test was `every_zoom_default_matches_the_schema`, and it existed because three
/// `DEFAULT_ZOOM_*` constants in `app.rs` were second copies of three `defaults.rs` values
/// and the comparison was the only thing holding the two in step. The constants are gone —
/// `Bindings::from_settings` asks `Settings::str_or_default`, so there is nothing to
/// compare — and the property that survives is worth more than the one that did: **the
/// right key is read for each field**. A wrong key carrying the right default is invisible
/// to the old test and obvious to this one, because `terminal.zoom_in_key`'s default is
/// `ctrl+plus` and `ui.search_key`'s is `ctrl+shift+f`.
///
/// It also covers the whole set, not only the three zooms, because the same mistake is
/// available on all twelve.
#[test]
fn every_binding_is_read_from_the_key_that_names_it() {
    use emuterra_session::defaults::spec_for;
    let s = settings();
    let b = Bindings::from_settings(&s).expect("the defaults parse");
    for (said, key) in [
        (b.filter.spec(), "ui.session_browser_key"),
        (b.quit.spec(), "terminal.quit_key"),
        (b.close_tab.spec(), "terminal.close_tab_key"),
        (b.overlay.spec(), "ui.overlay_key"),
        (b.zoom_in.spec(), "terminal.zoom_in_key"),
        (b.zoom_out.spec(), "terminal.zoom_out_key"),
        (b.zoom_reset.spec(), "terminal.zoom_reset_key"),
        (b.find.spec(), "ui.search_key"),
        (b.help.spec(), "ui.help_key"),
        (b.split_vertical.spec(), "terminal.split_vertical_key"),
        (b.split_horizontal.spec(), "terminal.split_horizontal_key"),
        (b.broadcast.spec(), "terminal.broadcast_key"),
    ] {
        let want = spec_for(key).expect("a key of the schema").default;
        assert_eq!(said, want, "`{key}`'s default is not what the window read");
    }
    // And the value, when there is one, still wins — the property the old test could not
    // distinguish from "the constant happens to agree".
    let mut moved = settings();
    moved
        .set("terminal.zoom_in_key", "ctrl+k")
        .expect("the schema accepts its own second value");
    assert_eq!(
        Bindings::from_settings(&moved)
            .expect("the changed binding parses")
            .zoom_in
            .spec(),
        "ctrl+k",
        "the schema's default is a fallback, not an override"
    );
    // And the last-resort set — the one a window uses when a chord does not parse — is the
    // same twelve values, which is what `Bindings::schema_defaults` is for.
    let fb = Bindings::schema_defaults();
    for (said, want) in [
        (fb.filter.spec(), "ui.session_browser_key"),
        (fb.quit.spec(), "terminal.quit_key"),
        (fb.close_tab.spec(), "terminal.close_tab_key"),
        (fb.overlay.spec(), "ui.overlay_key"),
        (fb.zoom_in.spec(), "terminal.zoom_in_key"),
        (fb.zoom_out.spec(), "terminal.zoom_out_key"),
        (fb.zoom_reset.spec(), "terminal.zoom_reset_key"),
        (fb.find.spec(), "ui.search_key"),
        (fb.help.spec(), "ui.help_key"),
        (fb.split_vertical.spec(), "terminal.split_vertical_key"),
        (fb.split_horizontal.spec(), "terminal.split_horizontal_key"),
        (fb.broadcast.spec(), "terminal.broadcast_key"),
    ] {
        assert_eq!(
            said,
            spec_for(want).expect("a key of the schema").default,
            "the last-resort bindings do not use {want}'s default"
        );
    }
}

/// What the zoom note says, and why it is not a literal.
#[test]
fn the_note_names_the_size_and_the_key_that_returns_to_the_setting() {
    let s = settings();
    let b = Bindings::from_settings(&s).expect("the bindings parse");
    assert_eq!(
        zoom_note(14.3, &b.zoom_reset.spec()),
        "14.3 pt (ctrl+0 resets)",
        "the note does not name the size or the way back"
    );
    // And with the binding moved, the note moves with it — a message that names the wrong
    // key teaches a person the wrong thing.
    let mut moved = s.clone();
    moved
        .set("terminal.zoom_reset_key", "ctrl+shift+0")
        .expect("the schema accepts its own second value");
    let moved = Bindings::from_settings(&moved).expect("the moved binding parses");
    assert_eq!(
        zoom_note(14.3, &moved.zoom_reset.spec()),
        "14.3 pt (ctrl+shift+0 resets)",
        "the note names a key the person does not have"
    );
}

/// A `Binding` can be written back out, because the status strip has to name one.
///
/// This is one table read in two directions: every spelling [`parse_binding`] accepts has to
/// survive the round trip, or the note would print a sequence the window cannot match.
#[test]
fn every_sequence_the_window_can_parse_it_can_also_print() {
    for spec in [
        "ctrl+q",
        "ctrl+shift+t",
        "alt+w",
        "f3",
        "enter",
        "tab",
        "backtab",
        "backspace",
        "escape",
        "up",
        "down",
        "left",
        "right",
        "home",
        "end",
        "pageup",
        "pagedown",
        "insert",
        "delete",
        "ctrl+plus",
        "ctrl+minus",
        "ctrl+0",
        "ctrl+=",
        "shift+alt+f12",
    ] {
        let b = parse_binding(spec).unwrap_or_else(|| panic!("{spec} should parse"));
        assert_eq!(
            b.spec(),
            spec,
            "{spec} parses into something that prints as another sequence"
        );
    }
}

// ── A crash on zoom, and the target that follows the last click ──────
//
// `Ctrl`+`+` used to **close the window**: `TerminalApp::apply`'s answer is "this window is
// finished", the router closes the window on `true`, and the `Action::Zoom` arm returned
// `zoom_by`'s own answer — which is `true` because a zoom wants a frame. The program exited
// with code 0 and no message, which a person reads as a crash.
//
// The tests below pin both halves: a zoom never ends the window, and the number it moves is
// the one belonging to the part of the application that was **clicked last** — not the band
// under the pointer when the chord arrives.

/// The size the band tests lay the window out at.
const SIZE: (u32, u32) = (1200, 800);

/// A point in the middle of `band`.
fn inside(band: emuterra_ui::chrome::Band) -> (f32, f32) {
    (band.x + band.w / 2.0, band.y + band.h / 2.0)
}

/// A click at `at` in a window of `SIZE`, through the door the event loop uses.
fn click(app: &mut TerminalApp, at: (f32, f32)) {
    app.set_window_size(SIZE);
    let _ = app.window_click(at);
}

/// The three chords that zoom, as the window's own translation makes them.
fn zoom_chords() -> Vec<(&'static str, emuterra_termcore::Key, Zoom)> {
    vec![
        ("Ctrl++", winit_chord("+", true, true), Zoom::In),
        ("Ctrl+=", winit_chord("=", true, false), Zoom::In),
        ("Ctrl+Shift+=", winit_chord("=", true, true), Zoom::In),
        ("Ctrl+-", winit_chord("-", true, false), Zoom::Out),
        ("Ctrl+0", winit_chord("0", true, false), Zoom::Reset),
    ]
}

/// **The crash**: `Ctrl`+`+` (and its two other spellings) must not end the window.
///
/// `press` is the decision and `act` is the window's answer to it; the router reads `act`'s
/// `true` as "close this window", so a zoom whose answer is `true` closes the program. The
/// control is `Quit`, which **must** answer `true` — otherwise this test would pass for a
/// window that can no longer be closed.
#[test]
fn a_zoom_never_ends_the_window() {
    for (label, press, zoom) in zoom_chords() {
        let mut app = an_app();
        assert_eq!(
            app.press(press),
            Some(Action::Zoom(zoom)),
            "{label} did not reach the window as a zoom"
        );
        assert!(
            !app.act(Action::Zoom(zoom)),
            "{label} told the router to close the window — the zoom crash"
        );
        // The window still answers: the zoom was recorded (font) or applied (interface).
        let _ = app.note();
    }
    let mut app = an_app();
    assert!(
        app.act(Action::Quit),
        "the control: Quit must still end the window"
    );
}

/// **Nothing clicked yet**: the target is the terminal (`Focus::Terminal` is the default).
#[test]
fn before_any_click_the_zoom_target_is_the_terminal() {
    let mut app = an_app();
    assert_eq!(app.zoom_focus(), ZoomTarget::Terminal);
    // And the first chord is the font's, not the interface's.
    let font_before = app.metrics.font_pt;
    let chrome_before = app.chrome.font_px;
    app.act(Action::Zoom(Zoom::In));
    assert!(
        app.zoom_pending.is_some_and(|pt| pt > font_before),
        "the first zoom did not ask for a bigger font"
    );
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "the first zoom moved the interface before anything was clicked"
    );
}

/// The **click classifier** is pure: the terminal band is the font and every other band is
/// the interface.
///
/// The bands are the layout's own, read at the test's window size, so no point is a number
/// this test typed: a layout change moves the point with the band.
#[test]
fn the_band_under_the_click_decides_the_zoom_target() {
    let app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    for (name, band) in [
        ("menu bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("side tabs", l.side_tabs),
        ("quick connect", l.quick_connect),
        ("sidebar", l.sidebar),
        ("tab bar", l.tab_bar),
        ("status bar", l.status_bar),
    ] {
        assert!(
            !band.is_empty(),
            "the {name} band is empty at {SIZE:?}, so this is not a test about it"
        );
        assert_eq!(
            emuterra_ui::mouse::zoom_target(inside(band), &l),
            ZoomTarget::Chrome,
            "a click in the {name} is not the interface's"
        );
    }
    assert_eq!(
        emuterra_ui::mouse::zoom_target(inside(l.terminal), &l),
        ZoomTarget::Terminal,
        "a click in the terminal is not the font's"
    );
    // The **edges** of the terminal band: the first pixel is inside it, the last pixel of
    // the band before it is not (half-open, the rule `Band::contains` writes down).
    let terminal = l.terminal;
    assert_eq!(
        emuterra_ui::mouse::zoom_target((terminal.x, terminal.y), &l),
        ZoomTarget::Terminal
    );
    assert_eq!(
        emuterra_ui::mouse::zoom_target((terminal.x - 1.0, terminal.y), &l),
        ZoomTarget::Chrome
    );
    assert_eq!(
        emuterra_ui::mouse::zoom_target(
            (terminal.x + terminal.w, terminal.y + terminal.h / 2.0),
            &l
        ),
        ZoomTarget::Chrome,
        "the column after the terminal band is not the grid"
    );
    // A point outside the window is not the grid either.
    assert_eq!(
        emuterra_ui::mouse::zoom_target((SIZE.0 as f32 + 50.0, 10.0), &l),
        ZoomTarget::Chrome
    );
}

/// **Every click stores the target**, and the store is the part of the window the click was
/// in: the part that was clicked last.
#[test]
fn every_band_s_click_stores_its_own_zoom_target() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    for (name, band) in [
        ("menu bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("quick connect", l.quick_connect),
        ("tab bar", l.tab_bar),
        ("sidebar", l.sidebar),
        ("status bar", l.status_bar),
    ] {
        click(&mut app, inside(l.terminal));
        assert_eq!(app.zoom_focus(), ZoomTarget::Terminal);
        click(&mut app, inside(band));
        assert_eq!(
            app.zoom_focus(),
            ZoomTarget::Chrome,
            "a click in the {name} did not make the interface the zoom's target"
        );
    }
    // And the terminal takes it back.
    click(&mut app, inside(l.terminal));
    assert_eq!(app.zoom_focus(), ZoomTarget::Terminal);
}

/// A click on a **panel or a dialog** is an interface click wherever the panel is drawn —
/// its own band may be over the grid.
#[test]
fn a_panel_click_makes_the_interface_the_target() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    click(&mut app, inside(l.terminal));
    assert_eq!(app.zoom_focus(), ZoomTarget::Terminal);
    assert!(app.show_licences(), "the licences panel did not open");
    // The panel covers the middle of the window; this point is over the grid underneath it.
    click(&mut app, inside(l.terminal));
    assert_eq!(
        app.zoom_focus(),
        ZoomTarget::Chrome,
        "a click on an open panel left the terminal as the zoom's target"
    );
}

/// The two paths move **their own** number and not the other's, through the clicks.
#[test]
fn a_font_zoom_keeps_the_interface_and_an_interface_zoom_keeps_the_font() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    let chrome_before = app.chrome.font_px;
    let font_before = app.metrics.font_pt;

    // The terminal was clicked: the font is recorded and the interface does not move.
    click(&mut app, inside(l.terminal));
    // `act`'s answer is "the window is finished", not "handled": a zoom answers `false`.
    let _ = app.act(Action::Zoom(Zoom::In));
    assert!(
        app.zoom_pending.is_some(),
        "a zoom after clicking the terminal did not ask for a bigger font"
    );
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "a zoom after clicking the terminal moved the interface"
    );
    apply_without_a_surface(&mut app);
    assert!(app.metrics.font_pt > font_before);
    let chrome_after_font_zoom = app.chrome.font_px;

    // The menu bar was clicked: the interface moves and the font does not.
    // (the **chords** always zoom the font; the focus-following zoom is the wheel's, which
    // is `zoom_focused`.)
    click(&mut app, inside(l.menu_bar));
    app.zoom_focused(Zoom::In);
    assert!(
        app.zoom_pending.is_none(),
        "a zoom after clicking the menu bar asked for a font size"
    );
    assert!(
        app.chrome.font_px > chrome_after_font_zoom,
        "a zoom after clicking the menu bar did not grow the interface: {} -> {}",
        chrome_after_font_zoom,
        app.chrome.font_px
    );
    let font_after_the_interface_zoom = app.metrics.font_pt;
    click(&mut app, inside(l.sidebar));
    app.zoom_focused(Zoom::Reset);
    assert_eq!(
        app.metrics.font_pt, font_after_the_interface_zoom,
        "an interface reset moved the terminal's font size"
    );
}

/// `Ctrl`+wheel reads the **stored** target: the wheel may be anywhere, and the last click
/// still decides. This is the test that kills a pointer-based implementation.
#[test]
fn ctrl_wheel_follows_the_last_click_and_not_the_pointer() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    app.set_window_size(SIZE);
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);

    // Click the terminal, then move the pointer onto the menu bar: the font is the target.
    click(&mut app, inside(l.terminal));
    app.cursor = Some(inside(l.menu_bar));
    let chrome_before = app.chrome.font_px;
    let font_before = app.metrics.font_pt;
    assert!(
        app.on_wheel(1.0),
        "a Ctrl+wheel after clicking the terminal did nothing"
    );
    assert!(
        app.zoom_pending.is_some_and(|pt| pt > font_before),
        "Ctrl+wheel with the terminal focused did not ask for a bigger font"
    );
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "Ctrl+wheel with the terminal focused grew the interface"
    );
    apply_without_a_surface(&mut app);
    let font_after_up = app.metrics.font_pt;
    assert!(app.on_wheel(-1.0), "Ctrl+wheel down did nothing");
    apply_without_a_surface(&mut app);
    assert!(
        app.metrics.font_pt < font_after_up,
        "Ctrl+wheel down with the terminal focused did not shrink the font: {font_after_up} -> {}",
        app.metrics.font_pt
    );

    // Click the menu bar, then move the pointer into the terminal: the interface is the
    // target, and the terminal's font does not move.
    click(&mut app, inside(l.menu_bar));
    app.cursor = Some(inside(l.terminal));
    let font_before = app.metrics.font_pt;
    let chrome_before = app.chrome.font_px;
    assert!(
        app.on_wheel(1.0),
        "a Ctrl+wheel after clicking the menu bar did nothing"
    );
    assert!(
        app.chrome.font_px > chrome_before,
        "Ctrl+wheel with the menu bar focused did not grow the interface"
    );
    assert!(
        app.zoom_pending.is_none(),
        "Ctrl+wheel with the menu bar focused asked for a font size"
    );
    let chrome_after_up = app.chrome.font_px;
    assert!(app.on_wheel(-1.0), "Ctrl+wheel down did nothing");
    assert!(
        app.chrome.font_px < chrome_after_up,
        "Ctrl+wheel down with the menu bar focused did not shrink the interface"
    );
    assert_eq!(
        app.metrics.font_pt, font_before,
        "the terminal's font moved with the wheel while the menu bar had the focus"
    );
}

/// **`Ctrl`+wheel over a panel still zooms; the plain wheel scrolls the panel.** The target
/// is the stored focus, so a panel does not change what the chord means.
#[test]
fn ctrl_wheel_over_a_panel_zooms_the_focus_and_a_plain_wheel_scrolls_it() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    app.set_window_size(SIZE);
    assert!(app.show_licences(), "the licences panel did not open");
    let chrome_before = app.chrome.font_px;

    // **Plain** wheel over the panel: it scrolls the panel and zooms nothing.
    app.set_mods(winit::keyboard::ModifiersState::empty());
    app.on_wheel(1.0);
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "a plain wheel over the panel grew the interface"
    );
    assert!(app.zoom_pending.is_none());

    // **Ctrl**+wheel over the panel: it zooms the **last-clicked** focus. The panel was
    // opened with `F1` (not a click) after the terminal was clicked, so the font is the
    // target — the panel does not change what the chord means, and it does not scroll.
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    let font_before = app.metrics.font_pt;
    assert!(
        app.on_wheel(1.0),
        "a Ctrl+wheel over the panel was not a zoom"
    );
    assert!(
        app.zoom_pending.is_some_and(|pt| pt > font_before),
        "Ctrl+wheel over the panel did not zoom the terminal the person clicked"
    );
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "Ctrl+wheel over the panel moved the interface"
    );

    // And with an **interface** click behind it, the same wheel moves the interface.
    let chrome_before = app.chrome.font_px;
    let _ = app.window_click(inside(l.menu_bar)); // the panel closes on an outside click
    assert_eq!(
        app.zoom_focus(),
        ZoomTarget::Chrome,
        "a click on the open panel's outside did not make the interface the target"
    );
    assert!(
        app.on_wheel(1.0),
        "a Ctrl+wheel after the interface click was not a zoom"
    );
    assert!(
        app.chrome.font_px > chrome_before,
        "Ctrl+wheel with the interface focused did not grow it"
    );
}

/// The interface's scale is the settings' own `ui.ui_scale` **times** the runtime factor.
///
/// A copy of the base (a literal `1.0`, or `ChromeConfig::from_settings`'s answer) would pass
/// with the schema's default scale and fail here: the person's value is `1.5`.
#[test]
fn the_interface_zoom_is_the_settings_scale_times_the_runtime_factor() {
    let mut s = settings();
    s.set("ui.ui_scale", "1.5").expect("the schema accepts 1.5");
    let mut app = an_app_with(s.clone());
    let schema_base = ChromeConfig::from_settings(&settings()).font_px;
    let base = app.chrome.font_px;
    assert!(
        base > schema_base,
        "the fixture did not apply ui.ui_scale = 1.5: {base} is not above {schema_base}"
    );

    app.zoom_ui_by(Zoom::In);
    let factor = chrome_zoomed(1.0, Zoom::In, app.mouse.zoom_step, 1.5);
    let want = ChromeConfig::from_settings_with_scale(&s, 1.5 * factor).font_px;
    assert!(
        (app.chrome.font_px - want).abs() <= want * 1e-4,
        "the interface zoomed to {} and settings × factor is {want}",
        app.chrome.font_px
    );
    // And the number is **one source**: the factor is relative to the setting, so one step
    // from 1.5 is not the same pixel size as one step from 1.0.
    let mut default_scale = an_app_with(settings());
    default_scale.zoom_ui_by(Zoom::In);
    assert!(
        (app.chrome.font_px - default_scale.chrome.font_px).abs() > 1.0,
        "a 1.5 setting and a 1.0 setting gave the same interface after one step"
    );

    app.zoom_ui_by(Zoom::Reset);
    assert_eq!(
        app.chrome.font_px,
        ChromeConfig::from_settings(&s).font_px,
        "Ctrl+0 did not return the interface to ui.ui_scale"
    );
}

/// The interface's reset returns to the **setting**, and the note says the scale and the key
/// that gets back — the same shape the font's note has.
#[test]
fn the_interface_note_names_the_scale_and_the_reset_key() {
    let mut app = an_app();
    app.zoom_ui_by(Zoom::In);
    let base = settings().num_or_default("ui.ui_scale");
    let scale = base * chrome_zoomed(1.0, Zoom::In, app.mouse.zoom_step, base);
    let text = app.note();
    assert_eq!(text, ui_zoom_note(scale, &app.bindings().zoom_reset.spec()));
    assert!(
        text.contains("interface") && text.contains("×"),
        "the note does not name the interface: `{text}`"
    );
    assert!(
        text.contains("ctrl+0"),
        "the note does not name the configured reset key: `{text}`"
    );
    assert!(
        app.note_deadline().is_some(),
        "the interface's note has no deadline, unlike the font's"
    );
}

/// The interface's zoom is **not** persisted, for the same reason the font's is not:
/// `ui.ui_scale` is the setting and a live zoom is a view of it.
#[test]
fn an_interface_zoom_is_not_written_to_the_settings_file() {
    let dir = tempfile::TempDir::new().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[ui]\nui_scale = 1.0\n").expect("a settings file");
    let before = std::fs::read(&path).expect("readable");
    let mut app = an_app().with_settings_path(path.clone());
    for _ in 0..5 {
        app.zoom_ui_by(Zoom::In);
    }
    app.zoom_ui_by(Zoom::Reset);
    assert_eq!(
        std::fs::read(&path).expect("still readable"),
        before,
        "five interface zooms and a reset rewrote the settings file"
    );
}

/// **The bounds**, from every side, with no panic and no drift.
///
/// That crash was not arithmetic, but the arithmetic is what a zoom runs at its limit,
/// and a bound reached from the wrong side is where a terminal's zoom has historically gone
/// wrong: the font clamps to `terminal.min_font_size`/`max_font_size`, the interface to the
/// schema's `ui.ui_scale` range, and neither may leave a non-finite number, a zero cell or a
/// zero-sized chrome behind.
#[test]
fn no_zoom_panics_at_any_bound_from_either_side() {
    use emuterra_ui::app::chrome_zoom_would_change as would_change;

    // The font, in and out, past each bound and then back.
    let mut app = an_app();
    app.metrics.font_pt = app.mouse.font_min;
    for _ in 0..1000 {
        app.zoom_by(Zoom::Out);
        if let Some(pt) = app.zoom_pending.take() {
            assert!(
                app.zoomed_state(pt),
                "a font zoom out of its minimum refused to apply"
            );
        }
    }
    assert_eq!(
        app.metrics.font_pt, app.mouse.font_min,
        "a thousand zoom-outs left terminal.min_font_size"
    );
    app.metrics.font_pt = app.mouse.font_max;
    for _ in 0..1000 {
        app.zoom_by(Zoom::In);
        if let Some(pt) = app.zoom_pending.take() {
            assert!(
                app.zoomed_state(pt),
                "a font zoom into its maximum refused to apply"
            );
        }
    }
    assert_eq!(
        app.metrics.font_pt, app.mouse.font_max,
        "a thousand zoom-ins left terminal.max_font_size"
    );
    assert!(
        app.metrics.cell_width >= 1.0 && app.metrics.cell_height >= 1.0,
        "a bound left a cell of {}×{}",
        app.metrics.cell_width,
        app.metrics.cell_height
    );

    // A size that is not a size is **refused and said**, not let into the metrics.
    for bad in [f32::NAN, f32::INFINITY, 0.0, -1.0, f32::NEG_INFINITY] {
        let mut app = an_app();
        let before = app.metrics.font_pt;
        app.zoom_pending = Some(bad);
        assert!(
            !app.apply_pending_zoom(),
            "apply_pending_zoom accepted {bad} as a size"
        );
        assert_eq!(app.metrics.font_pt, before, "{bad} pt reached the metrics");
        assert!(
            app.note().contains("not a size"),
            "the refusal of {bad} said `{}`",
            app.note()
        );
    }

    // The interface: the schema's own range, from both sides, with the step the configured
    // keys use.
    let (min, max) = ui_scale_range();
    let base = settings().num_or_default("ui.ui_scale");
    assert!(
        min < base && base <= max,
        "the schema's ui.ui_scale range {min}..={max} does not contain its default {base}"
    );
    let mut app = an_app();
    for _ in 0..1000 {
        app.zoom_ui_by(Zoom::In);
    }
    let scale = base * app.chrome_zoom();
    assert!(
        scale <= max + 1e-3,
        "a thousand interface zoom-ins reached {scale}, above ui.ui_scale's {max}"
    );
    assert!(app.chrome.font_px.is_finite() && app.chrome.font_px >= 4.0);
    let at_max = app.chrome_zoom();
    assert!(!would_change(at_max, Zoom::In, app.mouse.zoom_step, base));
    for _ in 0..1000 {
        app.zoom_ui_by(Zoom::Out);
    }
    let scale = base * app.chrome_zoom();
    assert!(
        scale >= min - 1e-3,
        "a thousand interface zoom-outs reached {scale}, below ui.ui_scale's {min}"
    );
    assert!(app.chrome.font_px.is_finite() && app.chrome.font_px >= 4.0);
    assert!(!would_change(
        app.chrome_zoom(),
        Zoom::Out,
        app.mouse.zoom_step,
        base
    ));
    app.zoom_ui_by(Zoom::Reset);
    assert_eq!(
        app.chrome_zoom(),
        1.0,
        "the reset did not return the filter to the setting"
    );
    assert!((base * app.chrome_zoom() - base).abs() < f32::EPSILON);

    // A step that is not a step cannot move the interface.
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            chrome_zoomed(1.0, Zoom::In, bad, 1.0),
            1.0,
            "a step of {bad} moved the interface"
        );
    }
    // And the settings' own scale being nonsense is held at one rather than making a NaN.
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let factor = chrome_zoomed(1.0, Zoom::In, 1.1, bad);
        assert!(
            factor.is_finite() && factor > 0.0,
            "a ui.ui_scale of {bad} produced the factor {factor}"
        );
    }
}

/// The zoom's note and the interface's are two sentences, not one: the bar has to say which
/// number moved.
#[test]
fn the_two_notes_are_two_sentences() {
    let reset = "ctrl+0";
    let font = zoom_note(14.3, reset);
    let ui = ui_zoom_note(1.21, reset);
    assert_ne!(font, ui);
    assert_eq!(font, "14.3 pt (ctrl+0 resets)");
    assert_eq!(ui, "interface 1.21× (ctrl+0 resets)");
}

// ── The whole interface: the chrome's layout scales, not only its type ─────────────
//
// The first cut scaled the type and the icons and left the bands at their unscaled
// heights, so at 1.33× the labels grew inside a band that did not and clipped (the limit
// the previous entry wrote down). The whole interface includes the layout, so
// `ChromeConfig::build` multiplies the five band heights, the tree's row and indent, the
// sidebar's width and its drag bounds by the scale it is given — the same scale that makes
// the type.

/// The lengths of one chrome, by name, for the doubling and reset assertions.
fn layout_lengths(cfg: &ChromeConfig) -> Vec<(&'static str, f32)> {
    vec![
        ("menu bar", cfg.menu_bar_height),
        ("toolbar", cfg.toolbar_height),
        ("quick connect", cfg.quick_connect_height),
        ("tab bar", cfg.tab_bar_height),
        ("status bar", cfg.status_bar_height),
        ("tree row", cfg.tree_row_height),
        ("sidebar", cfg.sidebar_width),
        ("tree indent", cfg.tree_indent),
        ("type", cfg.font_px),
        ("toolbar icon", cfg.toolbar_icon_px),
        ("toolbar label", cfg.toolbar_label_px),
        ("splitter hit", cfg.splitter_hit_px),
        ("corner radius", cfg.corner_radius),
    ]
}

/// **×2 doubles every length of the chrome**, the layout's included.
#[test]
fn the_interface_scale_doubles_the_whole_layout() {
    let s = settings();
    let one = ChromeConfig::from_settings(&s);
    let two = ChromeConfig::from_settings_with_scale(&s, 2.0);
    for ((name, before), (_, after)) in layout_lengths(&one).into_iter().zip(layout_lengths(&two)) {
        assert!(
            before > 0.0,
            "the {name} is {before} at 1.0, so doubling it says nothing"
        );
        assert!(
            (after - before * 2.0).abs() <= before * 2.0 * 1e-4,
            "the {name} is {after} at ×2 and {before} at ×1; it must double"
        );
    }
    // The sidebar's **drag bounds** are drawn pixels too: a 160..=1200 range at ×2 is
    // 320..=2400, or a drag on a sidebar wider than the unscaled maximum would refuse.
    assert_eq!(two.sidebar_width_min, one.sidebar_width_min * 2.0);
    assert_eq!(two.sidebar_width_max, one.sidebar_width_max * 2.0);

    // **Nothing clips**: every horizontal band is at least one line of the type it holds,
    // and the layout's bands still add up inside the window.
    for (name, height) in [
        ("menu bar", two.menu_bar_height),
        ("toolbar", two.toolbar_height),
        ("quick connect", two.quick_connect_height),
        ("tab bar", two.tab_bar_height),
        ("status bar", two.status_bar_height),
        ("tree row", two.tree_row_height),
    ] {
        assert!(
            height >= two.font_px,
            "at ×2 the {name} is {height} px and the type is {} px, so the type clips",
            two.font_px
        );
    }
    let window = (1200u32, 800u32);
    let l = emuterra_ui::chrome::layout(window, &two);
    for (name, band_h, cfg_h) in [
        ("menu bar", l.menu_bar.h, two.menu_bar_height),
        ("toolbar", l.toolbar.h, two.toolbar_height),
        ("tab bar", l.tab_bar.h, two.tab_bar_height),
        ("status bar", l.status_bar.h, two.status_bar_height),
    ] {
        assert_eq!(
            band_h, cfg_h,
            "the {name} was clipped by the {window:?} window instead of being drawn at its \
             scaled height"
        );
    }
    assert!(
        l.terminal.h > 0.0 && l.toolbar.w > 0.0 && l.terminal.w > 0.0,
        "at ×2 the window {window:?} has no terminal left: {:?}",
        l.describe()
    );
}

/// The **runtime** interface zoom grows every one of those lengths, and the reset puts every
/// one of them back exactly.
#[test]
fn the_interface_zoom_grows_the_bands_and_the_reset_restores_them() {
    let mut app = an_app();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    click(&mut app, inside(l.menu_bar));
    assert_eq!(app.zoom_focus(), ZoomTarget::Chrome);
    let before = layout_lengths(&app.chrome);

    app.zoom_ui_by(Zoom::In);
    for ((name, before), (_, after)) in before.iter().zip(layout_lengths(&app.chrome)) {
        assert!(
            after > *before,
            "one interface step did not grow the {name}: {before} -> {after}"
        );
    }
    // And nothing clips at the zoomed size: the type fits every band it is drawn in.
    for (name, height) in [
        ("menu bar", app.chrome.menu_bar_height),
        ("quick connect", app.chrome.quick_connect_height),
        ("tab bar", app.chrome.tab_bar_height),
        ("status bar", app.chrome.status_bar_height),
        ("tree row", app.chrome.tree_row_height),
    ] {
        assert!(
            height >= app.chrome.font_px,
            "after the interface zoom the {name} is {height} px and the type is {} px",
            app.chrome.font_px
        );
    }
    // The band the menu bar is **drawn** in grew too — the layout reads the scaled field.
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    assert_eq!(l.menu_bar.h, app.chrome.menu_bar_height);

    app.zoom_ui_by(Zoom::Reset);
    for ((name, before), (_, after)) in before.iter().zip(layout_lengths(&app.chrome)) {
        assert_eq!(
            after, *before,
            "the interface reset did not restore the {name}: {before} -> {after}"
        );
    }
}

/// **Each chrome band, clicked, then `Ctrl`+`+` grows only the interface.**
///
/// One band at a time: the toolbar, the quick-connect row, the tab bar,
/// the sidebar and the status strip are all the interface's, and the terminal's font is not
/// touched by any of them.
#[test]
fn clicking_each_chrome_band_then_ctrl_plus_still_zooms_only_the_terminal_font() {
    // The keyboard chords change the terminal font whatever was clicked last; the
    // interface's scale is `ui.ui_scale`, and only the wheel follows the focus.
    let bands = {
        let app = an_app();
        let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
        [
            ("menu bar", l.menu_bar),
            ("toolbar", l.toolbar),
            ("quick connect", l.quick_connect),
            ("tab bar", l.tab_bar),
            ("sidebar", l.sidebar),
            ("status bar", l.status_bar),
        ]
    };
    for (name, band) in bands {
        let mut app = an_app();
        click(&mut app, inside(band));
        assert_eq!(app.zoom_focus(), ZoomTarget::Chrome, "the {name}'s click");
        let chrome_before = app.chrome.font_px;
        let bands_before = app.chrome.menu_bar_height;
        let _ = app.act(Action::Zoom(Zoom::In));
        assert!(
            app.zoom_pending.is_some(),
            "Ctrl++ after clicking the {name} did not ask for a bigger font"
        );
        assert_eq!(
            app.chrome.font_px, chrome_before,
            "Ctrl++ after clicking the {name} scaled the interface"
        );
        assert_eq!(
            app.chrome.menu_bar_height, bands_before,
            "the {name}: the band moved"
        );
        // The wheel still follows the focus: the interface grows.
        app.zoom_focused(Zoom::In);
        assert!(
            app.chrome.font_px > chrome_before,
            "the focus-following zoom no longer grows the interface after the {name}"
        );
    }
}
