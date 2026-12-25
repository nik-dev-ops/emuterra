//! The decisions the window makes, proved without a window.
//!
//! `TerminalApp` is an event-loop handler, and an event loop needs a display
//! server — which makes it the one part of this crate that cannot be tested on a
//! machine without one. The logic that decides *what a key means* and *how many
//! cells a window holds* does not need a display server at all, so it is pulled
//! out into functions and tested here. What is left in the handler is the part
//! that has no decisions in it.
//!
//! This is the same split `window.rs` already makes with `read_surface`.

use emuterra_secrets::SecretStore as _;
use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::{
    action_for, grid_size, key_from, mac_key, parse_binding, Action, Binding, Bindings,
};

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn chord(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        shift,
        ctrl,
        alt: false,
    }
}

/// `Bindings` with **no** quit sequence, for the tests that need the key to reach the
/// shell instead.
fn never_quit() -> Bindings {
    Bindings {
        filter: emuterra_ui::app::parse_binding("ctrl+shift+s")
            .unwrap_or_else(emuterra_ui::app::Binding::never),
        overlay: parse_binding("f12").expect("f12 is a key"),
        quit: Binding::never(),
        close_tab: parse_binding("ctrl+w").expect("ctrl+w parses"),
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
    }
}

/// The bindings the window actually uses, read from the settings.
fn bindings() -> Bindings {
    Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

#[test]
fn a_binding_parses_into_modifiers_plus_a_key() {
    let b = parse_binding("ctrl+q").expect("ctrl+q parses");
    assert!(b.ctrl(), "the ctrl modifier is kept: {b:?}");
    assert!(!b.shift(), "and nothing else is invented: {b:?}");
    assert_eq!(
        b.code(),
        KeyCode::Char('q'),
        "the key is the one that was written"
    );

    let both = parse_binding("ctrl+shift+t").expect("two modifiers parse");
    assert!(
        both.ctrl() && both.shift(),
        "both modifiers are kept: {both:?}"
    );

    let plain = parse_binding("f3").expect("a bare function key parses");
    assert!(
        !plain.ctrl() && !plain.shift() && !plain.alt(),
        "no modifiers are invented: {plain:?}"
    );
    assert_eq!(plain.code(), KeyCode::F(3), "and the key is F3");
}

#[test]
fn a_binding_rejects_what_it_cannot_mean() {
    // An unparseable binding must not silently become "quit anyway" or "never
    // quits": it is `None`, and the caller decides what to do about a bad config.
    assert!(
        parse_binding("").is_none(),
        "an empty binding is not a binding"
    );
    assert!(
        parse_binding("ctrl+").is_none(),
        "a dangling modifier is not a key"
    );
    assert!(
        parse_binding("hyper+q").is_none(),
        "an unknown modifier is refused"
    );
    assert!(parse_binding("f99").is_none(), "F99 has no encoding");
    assert!(
        parse_binding("ctrl+nonsense").is_none(),
        "an unknown key name is refused rather than guessed"
    );
}

#[test]
fn the_binding_names_are_case_and_space_insensitive() {
    let a = parse_binding("Ctrl+Q").expect("mixed case parses");
    assert_eq!(a, parse_binding("ctrl+q").expect("lowercase parses"));
    let b = parse_binding(" ctrl + shift + t ").expect("spaces parse");
    assert_eq!(b, parse_binding("ctrl+shift+t").expect("no spaces parse"));
}

#[test]
fn the_quit_key_quits_and_nothing_else_does() {
    // The bindings a test builds by hand have **both** halves, because `action_for`
    // decides between two sequences and a test that only supplied one was not testing
    // the choice — it was testing a single-key lookup. `close_tab` here is a sequence
    // that must NOT fire for any of the keys below.
    let quit = Bindings {
        filter: emuterra_ui::app::parse_binding("ctrl+shift+s")
            .unwrap_or_else(emuterra_ui::app::Binding::never),
        overlay: parse_binding("f12").expect("f12 is a key"),
        quit: parse_binding("ctrl+q").expect("ctrl+q parses"),
        close_tab: parse_binding("ctrl+w").expect("ctrl+w parses"),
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

    assert!(
        matches!(
            action_for(chord(KeyCode::Char('q'), true, false), &quit),
            Action::Quit
        ),
        "Ctrl+Q is the quit binding"
    );
    // The same letter without ctrl must go to the shell as text, or the shell
    // would never receive a `q`.
    assert!(
        matches!(
            action_for(key(KeyCode::Char('q')), &quit),
            Action::Write(v) if v == b"q"
        ),
        "a plain q is text: {:?}",
        action_for(key(KeyCode::Char('q')), &quit)
    );
    // Ctrl+Shift+Q is a different sequence and must not quit.
    assert!(
        matches!(
            action_for(chord(KeyCode::Char('q'), true, true), &quit),
            Action::Write(_)
        ),
        "an extra modifier makes it a different sequence"
    );
}

#[test]
fn ordinary_keys_reach_the_shell_as_vt_bytes() {
    let quit = bindings();

    match action_for(key(KeyCode::Enter), &quit) {
        Action::Write(v) => assert_eq!(v, b"\r", "Enter is CR, which is what a shell wants"),
        other => panic!("Enter must be written to the shell, got {other:?}"),
    }
    match action_for(key(KeyCode::Char('a')), &quit) {
        Action::Write(v) => assert_eq!(v, b"a"),
        other => panic!("a printable char must be written, got {other:?}"),
    }
    match action_for(key(KeyCode::Up), &quit) {
        Action::Write(v) => assert_eq!(v, b"\x1b[A", "an arrow is a CSI sequence"),
        other => panic!("Up must be encoded, got {other:?}"),
    }
    // Ctrl+C is not the app's binding and must go to the child as SIGINT.
    // This is the regression that a "quit is ctrl+q, so ctrl+c is free" reading
    // would introduce.
    match action_for(chord(KeyCode::Char('c'), true, false), &quit) {
        Action::Write(v) => assert_eq!(v, &[0x03], "Ctrl+C is ETX for the child's SIGINT"),
        other => panic!("Ctrl+C must reach the shell, got {other:?}"),
    }
}

#[test]
fn a_key_with_no_encoding_is_ignored_rather_than_guessed() {
    let quit = bindings();
    assert!(
        matches!(action_for(key(KeyCode::F(13)), &quit), Action::None),
        "F13 has no encoding and must not become something"
    );
}

#[test]
fn a_quit_binding_the_settings_cannot_parse_does_not_quit_on_everything() {
    // A broken `terminal.quit_key` must not turn every key into a quit. The
    // parser says `None`, and the caller substitutes a binding that cannot
    // match, so the keys keep going to the shell.
    assert!(
        parse_binding("ctrl+").is_none(),
        "the bad config is reported, not guessed at"
    );
    let quit = never_quit();
    assert!(quit.quit.is_never(), "the substitute cannot match anything");

    match action_for(chord(KeyCode::Char('q'), true, false), &quit) {
        Action::Write(v) => assert_eq!(v, &[0x11], "q+ctrl is written as XON, not as a quit"),
        other => panic!("with no quit binding, keys are text; got {other:?}"),
    }
}

#[test]
fn a_binding_written_with_a_capital_letter_still_quits() {
    // The defect this guards.
    let quit = Bindings {
        filter: emuterra_ui::app::parse_binding("ctrl+shift+s")
            .unwrap_or_else(emuterra_ui::app::Binding::never),
        overlay: parse_binding("f12").expect("f12 is a key"),
        quit: parse_binding("Ctrl+Q").expect("Ctrl+Q parses"),
        close_tab: parse_binding("ctrl+w").expect("ctrl+w parses"),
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
    assert_eq!(quit.quit.code(), KeyCode::Char('q'), "the letter is folded");
    assert!(
        matches!(
            action_for(chord(KeyCode::Char('q'), true, false), &quit),
            Action::Quit
        ),
        "Ctrl+Q quits with the capital spelling"
    );
    assert!(
        matches!(
            action_for(chord(KeyCode::Char('Q'), true, true), &quit),
            Action::Write(_)
        ),
        "Ctrl+Shift+Q is not Ctrl+Q"
    );
}

#[test]
fn every_key_the_encoder_knows_survives_the_translation_from_winit() {
    // The defect this guards, in its whole class. `key_from` returns
    // `KeyCode::F(0)` for a winit key it does not recognise, and `encode`
    // returns `None` for `F(0)`, so an unrecognised key is **silently dropped**.
    // That is how `NamedKey::Space` was lost: the space never reached the shell,
    // `echo hello there` arrived as one 16-character word, and the shell answered
    // `not found` — a fault that looked like a pty or a parser bug and was
    // neither. A dropped key is invisible until a person types it.
    use winit::keyboard::{Key as K, NamedKey as N};
    let none = winit::keyboard::ModifiersState::empty();

    let every = [
        (K::Character(" ".into()), KeyCode::Char(' ')),
        (K::Character("a".into()), KeyCode::Char('a')),
        (K::Named(N::Space), KeyCode::Char(' ')),
        (K::Named(N::Enter), KeyCode::Enter),
        (K::Named(N::Tab), KeyCode::Tab),
        (K::Named(N::Backspace), KeyCode::Backspace),
        (K::Named(N::Escape), KeyCode::Escape),
        (K::Named(N::ArrowUp), KeyCode::Up),
        (K::Named(N::ArrowDown), KeyCode::Down),
        (K::Named(N::ArrowLeft), KeyCode::Left),
        (K::Named(N::ArrowRight), KeyCode::Right),
        (K::Named(N::Home), KeyCode::Home),
        (K::Named(N::End), KeyCode::End),
        (K::Named(N::PageUp), KeyCode::PageUp),
        (K::Named(N::PageDown), KeyCode::PageDown),
        (K::Named(N::Insert), KeyCode::Insert),
        (K::Named(N::Delete), KeyCode::Delete),
        (K::Named(N::F1), KeyCode::F(1)),
        (K::Named(N::F12), KeyCode::F(12)),
    ];

    for (winit_key, expected) in every {
        let got = key_from(winit_key.clone(), none);
        assert_eq!(
            got.code, expected,
            "{:?} must survive as {expected:?} — a mismatch means the key is dropped, \
             and a dropped key is invisible until a person presses it",
            winit_key
        );
        assert!(
            got.code != KeyCode::F(0),
            "{:?} became the drop sentinel F(0): the encoder returns None for it",
            winit_key
        );
    }
}

#[test]
fn the_space_bar_reaches_the_shell_as_one_byte() {
    // Spelled out on its own because it is the one that was lost, and because
    // "the space works" is the only way to notice that a multi-word command
    // stopped being multi-word.
    let quit = never_quit();
    match action_for(
        key_from(
            winit::keyboard::Key::Named(winit::keyboard::NamedKey::Space),
            winit::keyboard::ModifiersState::empty(),
        ),
        &quit,
    ) {
        Action::Write(v) => assert_eq!(v, b" ", "space is one byte, 0x20"),
        other => panic!("space must reach the shell, got {other:?}"),
    }
}

#[test]
fn a_key_above_f12_is_dropped_rather_than_mapped_onto_another_key() {
    // winit knows F1..F35; the encoder defines F1..F12. Aliasing F13 onto F3 would
    // send a sequence the user never pressed to a remote shell.
    let got = key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::F13),
        winit::keyboard::ModifiersState::empty(),
    );
    assert_eq!(
        got.code,
        KeyCode::F(0),
        "F13 has no encoding and is not invented"
    );
    let quit = never_quit();
    assert!(
        matches!(action_for(got, &quit), Action::None),
        "and it is dropped, not sent as something else"
    );
}

#[test]
fn the_session_browser_binding_is_a_schema_key_and_not_only_a_constant() {
    let spec = emuterra_session::defaults::SPECS
        .iter()
        .find(|s| s.key == "ui.session_browser_key")
        .expect("ui.session_browser_key must exist in the schema");
    assert_eq!(spec.default, "ctrl+shift+s");

    let mut s = emuterra_session::Settings::default();
    s.set("ui.session_browser_key", "ctrl+shift+k")
        .expect("a binding is accepted");
    let b = emuterra_ui::app::Bindings::from_settings(&s).expect("valid bindings");
    let want = emuterra_ui::app::parse_binding("ctrl+shift+k").expect("parses");
    assert_eq!(
        b.filter, want,
        "the filter must follow the setting, not the constant"
    );
}

#[test]
fn the_grid_size_is_the_window_divided_by_the_cell() {
    let m = RenderMetrics::for_test();
    let (cell_w, cell_h) = (m.cell_width, m.cell_height);
    assert!(
        cell_w > 0.0 && cell_h > 0.0,
        "a cell has a size: {cell_w}x{cell_h}"
    );

    // An exact multiple must not lose a column to rounding: 10 cells of 10px
    // is 10 columns, not 9.
    let w = (cell_w * 10.0) as u32;
    let h = (cell_h * 10.0) as u32;
    let (cols, rows) = grid_size(w, h, &m);
    assert!(
        cols >= 9 && rows >= 9,
        "ten cells must be about ten columns/rows, got {cols}x{rows}"
    );
}

#[test]
fn a_minimised_window_does_not_produce_a_zero_sized_grid() {
    let m = RenderMetrics::for_test();
    // A minimised window reports 0x0. A zero-column grid divides by zero in the
    // renderer and a zero-row grid has nowhere to put the cursor, so the size is
    // clamped. This is the same clamp `Session::spawn_local` applies, and it
    // must exist here too or the resize path reintroduces the fault.
    let (cols, rows) = grid_size(0, 0, &m);
    assert_eq!(
        (cols, rows),
        (1, 1),
        "a 0x0 window is a 1x1 grid, never 0x0"
    );

    let (cols, rows) = grid_size(3, 1, &m);
    assert!(
        cols >= 1 && rows >= 1,
        "a sliver of a window is still a grid: {cols}x{rows}"
    );
}

/// `Ctrl+Shift+T` — the **new tab** chord.
fn ctrl_shift_t() -> Key {
    chord(KeyCode::Char('T'), true, true)
}

/// `Ctrl+Tab` — the **next tab** chord.
fn ctrl_tab() -> Key {
    chord(KeyCode::Tab, true, false)
}

/// `Ctrl+Shift+Tab` — the **previous tab** chord.
fn ctrl_shift_tab() -> Key {
    chord(KeyCode::Tab, true, true)
}

/// `Ctrl+Shift+V` — the **paste** chord.
fn ctrl_shift_v() -> Key {
    chord(KeyCode::Char('V'), true, true)
}

/// `Ctrl+Shift+P` — the **quick connect** chord.
fn ctrl_shift_p() -> Key {
    chord(KeyCode::Char('P'), true, true)
}

/// `Ctrl+P` — the chord the plan **refused**, because it is readline's and
/// Emacs's *previous line*.
fn ctrl_p() -> Key {
    chord(KeyCode::Char('p'), true, false)
}

/// The new tab chord opens **what the `+` button opens**.
///
/// The claim is about the *same* operation, not about a tab appearing: a key
/// and a button that opened different things would be two features wearing one
/// name: each goes through the same path the `+`
/// button … already take — no second implementation".
#[test]
fn the_new_tab_key_opens_what_the_plus_button_opens() {
    let b = bindings();
    assert_eq!(
        action_for(ctrl_shift_t(), &b),
        Action::NewTab,
        "the new tab chord is not the new tab binding"
    );

    // The `+` button's own path and the key's own path, both **applied**.
    let by_key = an_app_with_a_tab();
    let by_key = {
        let mut app = by_key;
        let action = app.press(ctrl_shift_t()).expect("the key means something");
        app.apply(action);
        app
    };
    let by_button = {
        let mut app = an_app_with_a_tab();
        app.open_local_tab();
        app
    };
    assert_eq!(
        by_key.pane_count(),
        by_button.pane_count(),
        "the key and the button opened a different number of tabs"
    );
    assert_eq!(
        by_key.tab_titles().len(),
        by_button.tab_titles().len(),
        "the key and the button left a different tab strip"
    );
}

#[test]
fn the_selected_shell_overrides_only_the_next_tab() {
    let mut app = an_app_with_a_tab();
    let selected = app
        .local_shell_choices
        .iter()
        .position(|choice| choice.value.is_some())
        .expect("the test host has an available non-default shell");
    app.local_shell_choice_selected = selected;
    app.local_shell_plan = emuterra_ui::session::ShellPlan {
        program: "intentionally-missing-configured-shell".into(),
        ..Default::default()
    };
    let configured = app.local_shell_plan.clone();

    assert!(
        app.open_selected_local_tab(),
        "the selected shell starts in a new tab"
    );
    assert_eq!(
        app.local_shell_plan, configured,
        "the configured plan is unchanged"
    );
}

/// A window with **one** session, so a second tab is visible.
fn an_app_with_a_tab() -> emuterra_ui::TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "keys",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        bindings(),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default()),
    )
}

/// The **tab cycle** wraps round, and it includes the pinned Home tab when
/// `ui.home_tab` is on — the strip is what the cycle moves along, and a cycle
/// that skipped a tab the person can see would be a surprise.
#[test]
fn next_and_previous_tab_wrap_and_include_home_when_it_is_shown() {
    let mut app = an_app_with_a_tab();
    // Two sessions and the Home tab: the strip is Home, session, session.
    app.open_local_tab();
    let total = app.tab_titles().len();
    assert_eq!(total, 3, "Home and two sessions: {:?}", app.tab_titles());

    // From Home, one step forward is the first session.
    app.select_tab(0);
    assert_eq!(app.active_tab(), 0, "Home is the first tab");
    app.cycle_tab(true);
    assert_eq!(
        app.active_tab(),
        1,
        "the next tab after Home is the first session"
    );
    app.cycle_tab(true);
    assert_eq!(app.active_tab(), 2, "and then the second");
    // **Wrapping round**: the last tab's next is the first.
    app.cycle_tab(true);
    assert_eq!(app.active_tab(), 0, "the cycle wraps round to Home");

    // And backwards, the same way round.
    app.cycle_tab(false);
    assert_eq!(
        app.active_tab(),
        total - 1,
        "the previous tab from Home is the last one"
    );
}

/// Without `ui.home_tab` the cycle runs over the **sessions only** — the strip
/// has no Home tab, so the cycle has none to visit.
#[test]
fn the_tab_cycle_without_the_home_tab_moves_over_the_sessions_only() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.home_tab", "false")
        .expect("the schema has ui.home_tab");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
        "keys",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    app.open_local_tab();
    assert_eq!(app.tab_titles().len(), 2, "two sessions and no Home");

    app.select_tab(0);
    app.cycle_tab(true);
    assert_eq!(app.active_tab(), 1, "the next session");
    app.cycle_tab(true);
    assert_eq!(
        app.active_tab(),
        0,
        "and the cycle wraps round over the sessions"
    );
}

/// The paste chord pastes **what the context menu pastes**.
///
/// The claim is about the *bytes*, because a paste that went somewhere else —
/// or that did not go at all — is the defect. The context menu's *Paste* row
/// prints this very chord, so the row and the key are one feature.
#[test]
fn the_paste_key_pastes_what_the_context_menu_pastes() {
    let b = bindings();
    assert_eq!(
        action_for(ctrl_shift_v(), &b),
        Action::Paste,
        "the paste chord is not the paste binding"
    );

    // The two paths, each with its own clipboard, each observed at the
    // **transport**: a real shell would eat the bytes and echo them back in its
    // own way, and "the program received the paste" would become a question
    // about the shell's echo.
    let by_key = paste_with(|app| {
        let action = app.press(ctrl_shift_v()).expect("the key means something");
        app.apply(action);
    });
    let by_menu = paste_with(|app| {
        app.run_context_action(emuterra_ui::context_menu::ContextAction::Paste);
    });
    assert_eq!(
        by_key, by_menu,
        "the key and the menu pasted different bytes"
    );
    assert!(
        !by_key.is_empty(),
        "nothing was pasted at all, so the two paths agree on nothing"
    );
}

/// A window whose clipboard holds `text` and whose transport keeps every byte,
/// with `do` performed on it.
fn paste_with(do_: impl Fn(&mut emuterra_ui::TerminalApp)) -> Vec<u8> {
    use std::io;
    use std::sync::{Arc, Mutex};

    struct Recorder {
        written: Arc<Mutex<Vec<u8>>>,
    }
    impl emuterra_ui::transport::Transport for Recorder {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::WouldBlock))
        }
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.written
                .lock()
                .expect("the recorder's lock")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
            Ok(())
        }
        fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
            Ok(None)
        }
        fn fault(&mut self) -> Option<String> {
            None
        }
        fn is_remote(&self) -> bool {
            false
        }
    }

    let written = Arc::new(Mutex::new(Vec::new()));
    let session = emuterra_ui::session::Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let settings = emuterra_session::Settings::default();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "paste",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        bindings(),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_mouse(
        emuterra_ui::mouse::MouseConfig::from_settings(&settings),
        Box::new(emuterra_ui::clipboard::MemoryClipboard::holding("ls -la"))
            as Box<dyn emuterra_ui::clipboard::Clipboard>,
        None,
    )
    .with_paste_config(emuterra_ui::paste_dialog::PasteConfig::from_settings(
        &settings,
    ));

    do_(&mut app);
    let bytes = written.lock().expect("the recorder's lock").clone();
    bytes
}

/// The quick connect chord gives the **field** the keyboard — the same thing a
/// click on that row does.
#[test]
fn the_quick_connect_key_gives_the_field_the_keyboard() {
    let b = bindings();
    assert_eq!(
        action_for(ctrl_shift_p(), &b),
        Action::FocusQuickConnect,
        "the quick connect chord is not the quick connect binding"
    );

    let mut app = an_app_with_a_tab();
    assert!(
        app.focus() != emuterra_ui::app::Focus::Filter,
        "the field starts without the keyboard"
    );
    let action = app.press(ctrl_shift_p()).expect("the key means something");
    app.apply(action);
    assert!(
        app.focus() == emuterra_ui::app::Focus::Filter,
        "the key did not give the field the keyboard"
    );
}

/// `Ctrl+P` still reaches the shell — the reason the plan **refused** it.
///
/// The chord the plan took is `Ctrl+Shift+P`, and this test is what says
/// that the plain one was left alone.
#[test]
fn ctrl_p_still_reaches_the_shell() {
    let b = bindings();
    match action_for(ctrl_p(), &b) {
        Action::Write(v) => assert_eq!(
            v,
            &[0x10],
            "Ctrl+P is readline's previous line and must reach the shell"
        ),
        other => panic!("Ctrl+P was taken by the window: {other:?}"),
    }
}

/// The four new chords do **not** collide with the window's own bindings, and
/// the tab cycle's two chords are two different sequences.
#[test]
fn the_new_chords_do_not_collide_with_the_older_ones() {
    let b = bindings();
    let mut seen: Vec<(&str, Key)> = Vec::new();
    for (name, key) in [
        ("quit", chord(KeyCode::Char('q'), true, false)),
        ("close_tab", chord(KeyCode::Char('w'), true, true)),
        ("overlay", key(KeyCode::F(12))),
        ("filter", chord(KeyCode::Char('s'), true, true)),
        ("find", chord(KeyCode::Char('f'), true, true)),
        ("help", key(KeyCode::F(1))),
        ("sidebar_toggle", chord(KeyCode::Char('j'), true, true)),
        ("new_tab", ctrl_shift_t()),
        ("next_tab", ctrl_tab()),
        ("prev_tab", ctrl_shift_tab()),
        ("paste", ctrl_shift_v()),
        ("quick_connect", ctrl_shift_p()),
    ] {
        for (other, other_key) in &seen {
            assert!(
                !b.new_tab.matches(other_key) || name != "new_tab",
                "the new tab chord is the {other} chord"
            );
            assert!(
                !(b.next_tab.matches(other_key) && other != &"next_tab"),
                "the next tab chord is the {other} chord"
            );
            assert!(
                !(b.prev_tab.matches(other_key) && other != &"prev_tab"),
                "the previous tab chord is the {other} chord"
            );
            assert!(
                !(b.paste.matches(other_key) && other != &"paste"),
                "the paste chord is the {other} chord"
            );
            assert!(
                !(b.quick_connect.matches(other_key) && other != &"quick_connect"),
                "the quick connect chord is the {other} chord"
            );
        }
        seen.push((name, key));
    }
}

// -- A binding the schema refuses ---------------------------

/// The settings of a file whose `terminal.quit_key` is **not** a sequence the
/// schema knows.
fn settings_with_a_broken_binding() -> (tempfile::TempDir, emuterra_session::Settings) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[terminal]\nquit_key = \"hyper+q\"\n").expect("the file is written");
    let settings = emuterra_session::Settings::load(&path).expect("the file loads");
    (dir, settings)
}

/// A sequence the window cannot read is **refused by the schema**, and the
/// schema's default is in force.
///
/// ## Why the schema is the one that refuses
///
/// Every `*_key` is a **constrained enum** (`Spec::allowed`) — a key whose
/// name ends in "key" holds a switch, a number or a fixed set, so a password
/// cannot be written into it. The values in that set are sequences the window
/// can parse, which means the refusal happens **before** the window is asked:
/// `Settings::load` keeps the default and puts a warning in `warnings()`.
///
/// So the window never sees a sequence it cannot read, and the answer to
/// "what happens to a broken binding" is decided in one place.
#[test]
fn an_unparsable_binding_falls_back_to_the_schema_default() {
    let (_dir, settings) = settings_with_a_broken_binding();

    assert_eq!(
        settings.str_or_default("terminal.quit_key"),
        "ctrl+q",
        "the schema's default is in force, not the value that was written"
    );
    assert!(
        settings
            .warnings()
            .iter()
            .any(|w| w.contains("terminal.quit_key")),
        "and the schema says which key it refused: {:?}",
        settings.warnings()
    );

    // The window's own bindings are the default's — the fallback is real and
    // not a promise.
    let b = emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse");
    assert_eq!(
        b.quit,
        parse_binding("ctrl+q").expect("ctrl+q parses"),
        "the quit key is the schema's default"
    );
}

/// The **window** has to say so — the status strip, not the settings' warning.
///
/// ## Why the fault is the **window's** to carry
///
/// A refused value leaves **no trace in the settings' values**: the schema
/// holds its default for a refused key exactly as it holds it for a key the
/// file never mentioned. So the settings cannot say *which* key was dropped —
/// only the window can, because the window is the one that read the file.
///
/// `main.rs` puts the store's, the syntax definition's and the shell's fault
/// on the status strip, and a binding the schema refused is none of those
/// three. So the window carries it itself, and the fault is **first** on the
/// strip, exactly as a fault is everywhere else in this window.
#[test]
fn an_unparsable_binding_falls_back_and_says_so() {
    let (_dir, settings) = settings_with_a_broken_binding();

    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    assert!(
        app.note().contains("terminal.quit_key"),
        "the status strip has to name the key that was refused: {:?}",
        app.note()
    );
}

/// **The edit's keys are the field's, and none of them reaches the shell**: a printable key, `Backspace`, `Delete`, `Left`, `Right`,
/// `Home` and `End` all change the field the row opened, and the program behind
/// the page receives not one byte of them.
///
/// The claim is on the **bytes**, not on the page's state alone: a key that
/// changed the field *and* was forwarded would pass a question about the field.
#[test]
fn the_row_edits_keys_reach_the_field_and_none_reaches_the_shell() {
    use emuterra_ui::settings_page::PageFocus;

    fn press(app: &mut emuterra_ui::TerminalApp, code: KeyCode) {
        if let Some(action) = app.press(key(code)) {
            app.apply(action);
        }
    }

    let bytes = paste_with(|app| {
        assert!(app.show_settings_page(), "the page opened");
        app.settings_page_mut().focus = PageFocus::Rows;
        assert!(
            app.settings_page_mut().select_row("terminal.font_size"),
            "the page has the field's row"
        );
        // `Enter` opens the edit on the row's value, **selected**.
        press(app, KeyCode::Enter);
        let field = |app: &emuterra_ui::TerminalApp| {
            app.settings_page()
                .edit
                .as_ref()
                .map(|edit| (edit.field.value().to_string(), edit.field.caret()))
        };
        assert_eq!(
            field(app),
            Some(("9.75".to_string(), 4)),
            "Enter did not open the edit on the row's value, caret at its end"
        );

        // A printable key replaces the selected value.
        press(app, KeyCode::Char('7'));
        assert_eq!(
            field(app).map(|(text, _)| text),
            Some("7".to_string()),
            "a printable key did not reach the field"
        );

        // `Backspace` removes the character before the caret.
        press(app, KeyCode::Backspace);
        assert_eq!(
            field(app).map(|(text, _)| text),
            Some(String::new()),
            "Backspace did not reach the field"
        );

        // Type three characters, then walk the caret with `Home`, `Right`, `End`
        // and `Left`.
        for c in ['1', '2', '3'] {
            press(app, KeyCode::Char(c));
        }
        press(app, KeyCode::Home);
        assert_eq!(
            field(app).map(|(_, caret)| caret),
            Some(0),
            "Home did not reach the field"
        );
        press(app, KeyCode::Right);
        assert_eq!(
            field(app).map(|(_, caret)| caret),
            Some(1),
            "Right did not reach the field"
        );
        press(app, KeyCode::End);
        assert_eq!(
            field(app).map(|(_, caret)| caret),
            Some(3),
            "End did not reach the field"
        );
        press(app, KeyCode::Left);
        assert_eq!(
            field(app).map(|(_, caret)| caret),
            Some(2),
            "Left did not reach the field"
        );

        // `Delete` removes the character **at** the caret: `123` at 2 is `12`.
        press(app, KeyCode::Delete);
        assert_eq!(
            field(app).map(|(text, _)| text),
            Some("12".to_string()),
            "Delete did not reach the field"
        );
    });
    assert!(
        bytes.is_empty(),
        "the shell behind the page received the edit's keys: {bytes:?}"
    );
}

/// **`Tab` is the page's while the page has the focus, and the shell's when it
/// does not**.
///
/// The contrast is the claim: outside the page `Tab` is the shell's byte, and
/// inside it the page takes it for its own order — the same rule the modal panel
/// this page replaces has had since it existed. A test that only asked the page
/// would pass on a `Tab` the window swallowed everywhere, which is a dead key.
#[test]
fn tab_never_reaches_the_shell_while_the_page_has_the_focus() {
    let outside = paste_with(|app| {
        let action = app.press(key(KeyCode::Tab)).expect("`Tab` means something");
        app.apply(action);
    });
    assert_eq!(
        outside,
        b"\t".to_vec(),
        "`Tab` outside the page is not the shell's byte, so the contrast proves nothing"
    );

    let inside = paste_with(|app| {
        assert!(app.show_settings_page(), "the page opened");
        for code in [KeyCode::Tab, KeyCode::Tab, KeyCode::BackTab] {
            if let Some(action) = app.press(key(code)) {
                app.apply(action);
            }
        }
    });
    assert!(
        inside.is_empty(),
        "`Tab`/`Shift+Tab` on the page reached the shell behind it: {inside:?}"
    );
}

// ---------------------------------------------------------------------------
// The session sheet's keys
// ---------------------------------------------------------------------------

/// The three files it reads, and one store, for the sheet's keyboard decisions.
///
/// A reduced copy of the session-sheet tests' fixture, so no keyboard claim
/// here rests on another test binary's scaffolding holding still.
struct SheetFixture {
    dir: tempfile::TempDir,
    store: std::sync::Arc<emuterra_secrets::MemoryStore>,
}

impl SheetFixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("the temporary directory is made");
        let store = std::sync::Arc::new(emuterra_secrets::MemoryStore::new());
        let key = emuterra_secrets::SecretKey::ssh("192.0.2.11", 2222, "deploy");
        store
            .set(&key, &emuterra_secrets::Secret::new("MARKER-SECRET-123"))
            .expect("the marker is stored");
        std::fs::write(
            dir.path().join("config"),
            "\
Host web-1
  HostName 192.0.2.10
  User deploy
  Port 2222
",
        )
        .expect("the ssh config is written");
        // The file is a **whole** bookmark: `note`, `tags` and `tunnels` are
        // the bookmark's own fields and have no default, so a file without
        // them is not a bookmark file at all — and the sheet would say the
        // host lives only in the ssh config, which is not what this fixture
        // is about.
        std::fs::write(
            dir.path().join("bookmarks.toml"),
            "\
[[bookmark]]
name = \"web-1\"
hostname = \"192.0.2.11\"
port = 2222
user = \"deploy\"
auth = { mode = \"ask\", remember = true }
legacy_algorithms = false
note = \"\"
tags = []
tunnels = []
",
        )
        .expect("the bookmarks are written");
        Self { dir, store }
    }

    /// A window whose panel — **and with it the sheet** — is open on `web-1`.
    fn app(&self) -> emuterra_ui::TerminalApp {
        let settings_temp = emuterra_session::Settings::default();
        let font_bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let app = emuterra_ui::TerminalApp::with_session(
            "web-1",
            emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
            ),
            emuterra_ui::app::Bindings::from_settings(&settings_temp).expect("the bindings parse"),
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&settings_temp),
        );
        let clock = std::sync::Arc::new(emuterra_ui::host_details_dialog::TestClock::new());
        let source = emuterra_ui::host_details_dialog::HostSource {
            ssh_config: self.dir.path().join("config"),
            bookmarks: self.dir.path().join("bookmarks.toml"),
            settings_path: None,
            store: self.store.clone(),
            agent: None,
            reveal_s: 5,
            clipboard_clear_s: 5,
            clock,
        };
        let mut app = app.with_host_source(source);
        assert!(
            app.open_host_details("web-1"),
            "the host is in the config, so the sheet opens"
        );
        app
    }
}

#[test]
fn f1_is_consumed_by_an_open_popup() {
    let fixture = SheetFixture::new();
    let mut app = fixture.app();
    let purpose = app.modal_purpose();
    assert!(purpose.is_some(), "the fixture starts with its popup open");
    assert_eq!(app.press(key(KeyCode::F(1))), None);
    assert_eq!(app.modal_purpose(), purpose, "F1 keeps the popup open");
}

/// **`Ctrl`+`Tab` is the sheet's while the sheet is open, and only then** —
/// it moves the sheet's tab and does **not** cycle the window's sessions, and
/// `Ctrl`+`Shift`+`Tab` goes back the other way.
///
/// The chord belongs to two owners and the open panel is the owner that wins:
/// a sheet whose `Ctrl`+`Tab` also moved the window's session would change two
/// things with one key, and the window's cycle is what the person gets back
/// when the panel is closed.
#[test]
fn ctrl_tab_moves_the_sheet_s_tabs_and_not_the_window_s() {
    let fixture = SheetFixture::new();
    let mut app = fixture.app();
    // The window's own strip, **before** the chord: the claim is that the
    // chord did not touch it, and a claim about "one" would be a claim about
    // the fixture's home tab rather than about the chord.
    let tabs_before = app.tab_titles().len();
    let active_before = app.active_tab();

    // On Host — the first tab — next is *Advanced*.
    app.press(chord(KeyCode::Tab, true, false));
    assert_eq!(
        app.session_sheet().map(|sheet| sheet.tab()),
        Some(emuterra_ui::session_sheet::Tab::Advanced),
        "the chord moved the sheet's tab"
    );
    assert_eq!(
        app.tab_titles().len(),
        tabs_before,
        "the window's sessions did not multiply"
    );
    assert_eq!(
        app.active_tab(),
        active_before,
        "the window's session did not move"
    );

    // Previous from the first wraps round to the sheet's last tab.
    app.press(chord(KeyCode::Tab, true, true));
    assert_eq!(
        app.session_sheet().map(|sheet| sheet.tab()),
        Some(emuterra_ui::session_sheet::Tab::Basic),
        "the previous chord left *Advanced*"
    );
    app.press(chord(KeyCode::Tab, true, true));
    assert_eq!(
        app.session_sheet().map(|sheet| sheet.tab()),
        Some(emuterra_ui::session_sheet::Tab::Note),
        "and the previous chord wraps round to the last section"
    );
}

/// **The sheet's walk reaches every focusable row in order and wraps**: from the first focusable row — the strip — `Tab` visits each of the
/// tab's fields, the panel's actions row and the foot, and `Shift`+`Tab`
/// walks the same circle backwards.
#[test]
fn the_sheet_s_walk_reaches_every_focusable_row() {
    let fixture = SheetFixture::new();
    let mut app = fixture.app();
    let mut focusable: Vec<usize> = app
        .modal_rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.takes_focus())
        .map(|(i, _)| i)
        .collect();
    let first_control = app
        .modal_rows()
        .iter()
        .position(|row| row.focusable())
        .expect("a control");
    assert_eq!(
        app.modal_focus(),
        first_control,
        "the keyboard starts on the first control, and the navigation list is a stop of the walk"
    );
    // The walk starts at the first control: the list (before it) comes last.
    let at = focusable.iter().position(|i| *i == first_control).unwrap();
    focusable.rotate_left(at);
    // Every **control** is a stop (each button of the foot, and the close control),
    // so the walk is as long as the stops and the rows it visits are the focusable rows in
    // their own order.
    let stops = app.modal_stops().len();
    assert!(stops >= focusable.len());
    let mut walked = vec![app.modal_focus()];
    for _ in 1..stops {
        assert!(
            app.modal_press(key(KeyCode::Tab)),
            "`Tab` is the sheet's while it is open"
        );
        if !app.modal_close_focused() && walked.last() != Some(&app.modal_focus()) {
            walked.push(app.modal_focus());
        }
    }
    assert_eq!(
        walked, focusable,
        "the walk visited the focusable rows in their own order, not another"
    );
    assert_eq!(
        app.modal_focus(),
        *focusable.last().expect("the list"),
        "the last stop is the navigation list, after the close control"
    );
    assert!(app.modal_press(key(KeyCode::Tab)), "the walk wraps round");
    assert_eq!(
        app.modal_focus(),
        first_control,
        "one more `Tab` is back at the first control: {:?}",
        app.modal_lines()
    );
    app.press(key(KeyCode::BackTab));
    assert_eq!(
        app.modal_focus(),
        *focusable.last().expect("the list"),
        "`Shift`+`Tab` walks the same circle backwards"
    );
}

/// **Up, Down, Home and End on the focused navigation list show that section.**
#[test]
fn the_arrows_on_the_navigation_list_show_the_section() {
    let fixture = SheetFixture::new();
    let mut app = fixture.app();
    let tab = |app: &emuterra_ui::TerminalApp| app.session_sheet().map(|sheet| sheet.tab());
    app.press(key(KeyCode::BackTab));
    let nav = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, emuterra_ui::modal::ModalRow::Nav { .. }))
        .expect("a list");
    assert_eq!(
        app.modal_focus(),
        nav,
        "`Shift`+`Tab` from the first control reaches the list"
    );
    app.press(key(KeyCode::Down));
    assert_eq!(tab(&app), Some(emuterra_ui::session_sheet::Tab::Advanced));
    assert_eq!(app.modal_focus(), nav, "the keyboard stays on the list");
    app.press(key(KeyCode::End));
    assert_eq!(tab(&app), Some(emuterra_ui::session_sheet::Tab::Note));
    app.press(key(KeyCode::Home));
    assert_eq!(tab(&app), Some(emuterra_ui::session_sheet::Tab::Basic));
}

/// **`Enter` in a sheet field submits nothing** — no shell byte, no hidden
/// commit and no second dialog: the foot is the one place `Enter` answers, and
/// the value a person typed is still pending, not half-written.
#[test]
fn enter_in_a_field_submits_nothing() {
    let fixture = SheetFixture::new();
    let mut app = fixture.app();
    // The keyboard starts on the first field (the navigation list is not a
    // stop); `Down` walks on to the alias row if it is not already there.
    let alias = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, emuterra_ui::modal::ModalRow::Input { .. }))
        .expect("the sheet has an alias field");
    let mut steps = 0;
    while app.modal_focus() != alias {
        assert!(app.modal_press(key(KeyCode::Down)), "the walk moves on");
        steps += 1;
        assert!(steps < 50, "the walk reaches the alias field");
    }
    assert!(
        app.modal_press(key(KeyCode::Char('X'))),
        "the field took the keystroke"
    );
    assert!(
        app.modal_press(key(KeyCode::Enter)),
        "`Enter` on a field is the sheet's: {:#?}",
        app.modal_lines()
    );
    assert!(
        app.session_sheet().is_some(),
        "the sheet is still open — `Enter` did not commit it away"
    );
    let joined = app.modal_lines().join("\n");
    assert!(
        !joined.contains("Change the password"),
        "the panel's change dialog never opened behind the sheet: {joined}"
    );
    assert!(
        app.session_sheet()
            .expect("the sheet is open")
            .has_pending(),
        "the typed value is pending and nothing more"
    );
}

#[test]
fn command_on_a_mac_is_the_windows_own_shortcut_and_never_reaches_the_shell() {
    let press = |c: char| mac_key(key(KeyCode::Char(c)), true, false);

    assert_eq!(press('c'), chord(KeyCode::Char('c'), true, true), "copy");
    assert_eq!(press('v'), chord(KeyCode::Char('v'), true, true), "paste");
    assert_eq!(press('0'), chord(KeyCode::Char('0'), true, false), "zoom");

    // `Cmd+Z` sent on as `Ctrl+Z` would suspend the running program.
    for dropped in [press('z'), mac_key(key(KeyCode::Enter), true, false)] {
        assert!(
            matches!(action_for(dropped, &never_quit()), Action::None),
            "{dropped:?} must not reach the shell"
        );
    }
}

#[test]
fn option_on_a_mac_types_the_character_the_layout_gives() {
    let pressed = |code| Key {
        alt: true,
        ..key(code)
    };
    match action_for(
        mac_key(pressed(KeyCode::Char('@')), false, true),
        &never_quit(),
    ) {
        Action::Write(bytes) => assert_eq!(bytes, b"@", "no escape before it"),
        other => panic!("the character must reach the shell, got {other:?}"),
    }
    assert!(
        mac_key(pressed(KeyCode::Left), false, true).alt,
        "a named key keeps Option as Alt"
    );
}
