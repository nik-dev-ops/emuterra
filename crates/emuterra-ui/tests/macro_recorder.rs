//! The **macro recorder** and its **secret guard**, as tests.
//!
//! The claims, one test each:
//!
//! * `the_recorder_stores_bytes_and_not_keys`.
//! * `the_recorder_stores_a_gesture_at_a_cell` — a gesture is a cell, not a
//!   pixel, so a resize does not move it.
//! * `input_to_a_panel_is_never_recorded` — the mutation.
//! * `recording_pauses_at_a_password_prompt`.
//! * `recording_resumes_on_the_next_row`.
//! * `record_mouse_off_records_keys_only`.
//! * `a_recorded_macro_holds_no_marker` — the marker is in neither the steps
//!   nor the saved file's bytes.
//!
//! And the four claims:
//!
//! * `a_recording_under_a_name_that_is_taken_is_refused_and_the_old_file_stays`
//!   — a recording never overwrites a macro nobody asked it to destroy.
//! * `a_macro_that_appears_while_the_recording_runs_is_not_overwritten` —
//!   the same door, with the macro that took the name **while** the recording
//!   ran: the old file stays and the recording is kept.
//! * `the_name_panel_stays_open_when_the_name_is_taken` — the person can
//!   correct the name and press *Record* again.
//! * `the_close_saves_the_recording_under_a_free_name_when_the_name_is_taken`
//!   — quitting saves the recording even when its name was taken.
//! * `a_password_prompt_at_the_live_bottom_is_guarded_while_the_view_is_scrolled_back`
//!   — the secret guard reads the **live** row, and not the row the scrolled
//!   view happens to show.

use std::time::{Duration, Instant};

use emuterra_session::macros::{Gesture, GestureKind, MacroStore, Step};
use emuterra_session::Settings;
use emuterra_ui::macro_recorder::{InputContext, Recorder, PAUSE_REASON};

/// The marker that must not be in a macro. The same marker the repository's
/// own secret tests use.
const MARKER: &str = "MARKER-SECRET-123";

fn at(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

#[test]
fn the_recorder_stores_bytes_and_not_keys() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    // The bytes are what the terminal would have received — and not a list of
    // key names: a layout change must not change the playback.
    r.on_bytes(
        b"systemctl restart nginx\r",
        &InputContext::terminal("user@web-1:~$"),
        at(start, 10),
    );
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![Step::Keys(b"systemctl restart nginx\r".to_vec())]
    );
    assert_eq!(m.name, "deploy");
}

#[test]
fn the_recorder_stores_a_gesture_at_a_cell() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_gesture(
        Gesture::new(GestureKind::Click, 1, 7, 12),
        &InputContext::terminal("user@web-1:~$"),
        at(start, 10),
    );
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![Step::Mouse(Gesture::new(GestureKind::Click, 1, 7, 12))]
    );
}

#[test]
fn input_to_a_panel_is_never_recorded() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(
        b"ls -l\r",
        &InputContext::terminal("user@web-1:~$"),
        at(start, 10),
    );
    // The bytes that go into a **panel** are not the terminal's, and they are
    // not in the macro.
    r.on_bytes(MARKER.as_bytes(), &InputContext::panel(), at(start, 20));
    let m = r.finish();
    assert_eq!(m.steps, vec![Step::Keys(b"ls -l\r".to_vec())]);
    assert!(!format!("{:?}", m.steps).contains(MARKER));
}

#[test]
fn recording_pauses_at_a_password_prompt() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(b"ssh web-1\r", &InputContext::terminal("$"), at(start, 10));
    // The row now looks like a password prompt: the bytes are **not**
    // recorded, and the macro says why it paused.
    r.on_bytes(
        MARKER.as_bytes(),
        &InputContext::terminal("Password:"),
        at(start, 20),
    );
    assert!(r.is_paused(), "the recording did not pause at the prompt");
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![
            Step::Keys(b"ssh web-1\r".to_vec()),
            Step::Paused(PAUSE_REASON.to_string())
        ]
    );
    assert!(!format!("{:?}", m.steps).contains(MARKER));
}

#[test]
fn recording_resumes_on_the_next_row() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(
        MARKER.as_bytes(),
        &InputContext::terminal("Password:"),
        at(start, 10),
    );
    assert!(r.is_paused());
    // The row changed: the recording resumes and the bytes are recorded
    // again.
    r.on_bytes(
        b"ls -l\r",
        &InputContext::terminal("user@web-1:~$"),
        at(start, 20),
    );
    assert!(
        !r.is_paused(),
        "the recording did not resume on the next row"
    );
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![
            Step::Paused(PAUSE_REASON.to_string()),
            Step::Keys(b"ls -l\r".to_vec())
        ]
    );
}

#[test]
fn record_mouse_off_records_keys_only() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", false, start);
    r.on_bytes(b"ls\r", &InputContext::terminal("$"), at(start, 10));
    r.on_gesture(
        Gesture::new(GestureKind::Click, 1, 3, 4),
        &InputContext::terminal("$"),
        at(start, 20),
    );
    assert!(!r.records_mouse());
    let m = r.finish();
    assert_eq!(m.steps, vec![Step::Keys(b"ls\r".to_vec())]);
}

#[test]
fn a_recorded_macro_holds_no_marker() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(b"ssh web-1\r", &InputContext::terminal("$"), at(start, 10));
    r.on_bytes(
        MARKER.as_bytes(),
        &InputContext::terminal("Password:"),
        at(start, 20),
    );
    r.on_bytes(b"\r", &InputContext::terminal("Password:"), at(start, 30));
    let m = r.finish();

    // Neither the steps ...
    assert!(!format!("{:?}", m.steps).contains(MARKER));
    // ... nor the file the macro is written to.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let store = MacroStore::new(dir.path());
    store.save(&m).expect("the macro is written");
    let path = store.path_for("deploy").expect("the macro's file");
    let bytes = std::fs::read(&path).expect("the macro's bytes");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains(MARKER),
        "the marker is in the saved file: {text}"
    );
}

#[test]
fn a_paste_at_a_password_prompt_is_not_recorded() {
    // A paste arrives at the same door as a keystroke — as bytes — so the
    // two rules of the guard are the two rules for it as well.
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(
        MARKER.as_bytes(),
        &InputContext::terminal("Password:"),
        at(start, 10),
    );
    let m = r.finish();
    assert!(!format!("{:?}", m.steps).contains(MARKER));
}

#[test]
fn an_idle_gap_is_recorded_as_a_sleep() {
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

/// The time **before** the first event is not recorded as a wait.
///
/// The recording starts when the person pressed *Record*; the first key
/// comes later, and the time in between is the window's own work and the
/// person's hesitation — not an idle time between two inputs. A macro that
/// carried it would be a different macro on a busy machine than on a quiet
/// one, and the same recording has to be the same every time.
#[test]
fn the_time_before_the_first_event_is_not_recorded_as_a_wait() {
    let start = Instant::now();
    let mut r = Recorder::with_idle_threshold("deploy", true, 100, start);
    r.on_bytes(b"ls\r", &InputContext::terminal("$"), at(start, 5_000));
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![Step::Keys(b"ls\r".to_vec())],
        "the gap before the first event is not a gap between two events"
    );
}

#[test]
fn a_gesture_closes_the_key_run() {
    let start = Instant::now();
    let mut r = Recorder::new("deploy", true, start);
    r.on_bytes(b"ls", &InputContext::terminal("$"), at(start, 10));
    r.on_gesture(
        Gesture::new(GestureKind::Click, 1, 0, 0),
        &InputContext::terminal("$"),
        at(start, 20),
    );
    r.on_bytes(b"\r", &InputContext::terminal("$"), at(start, 30));
    let m = r.finish();
    assert_eq!(
        m.steps,
        vec![
            Step::Keys(b"ls".to_vec()),
            Step::Mouse(Gesture::new(GestureKind::Click, 1, 0, 0)),
            Step::Keys(b"\r".to_vec())
        ]
    );
}

#[test]
fn the_mouse_setting_is_read_from_the_schema() {
    // `macro.record_mouse` is the key's **first product reader**: the value
    // the person wrote is the one the recorder uses, and the schema's own
    // default is the one it falls back to.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "[macro]\nrecord_mouse = false\n").expect("the settings are written");
    let settings = Settings::load(&path).expect("the settings are read");
    let start = Instant::now();
    let mut r = Recorder::from_settings("deploy", &settings, start);
    assert!(!r.records_mouse());
    r.on_gesture(
        Gesture::new(GestureKind::Click, 1, 0, 0),
        &InputContext::terminal("$"),
        at(start, 10),
    );
    assert!(r.finish().steps.is_empty());

    // A file that says nothing: the schema's default is used.
    let empty = dir.path().join("empty.toml");
    std::fs::write(&empty, "").expect("the settings are written");
    let settings = Settings::load(&empty).expect("the settings are read");
    let r = Recorder::from_settings("deploy", &settings, start);
    assert!(r.records_mouse());
}

// ---------------------------------------------------------------------------
// The window's pointer path while recording (drag, wheel, modifiers)
// ---------------------------------------------------------------------------

mod window {
    use emuterra_session::macros::{Gesture, GestureKind, Macro, MacroStore, Step, MOD_CTRL};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::chrome::ChromeConfig;
    use winit::keyboard::ModifiersState;

    const SIZE: (u32, u32) = (1200, 800);

    fn an_app(dir: &std::path::Path) -> TerminalApp {
        let settings = emuterra_session::Settings::default();
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
        let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
        let mut app = TerminalApp::with_session(
            "text",
            session,
            emuterra_termgpu::RenderMetrics::from_settings(&settings),
            emuterra_termgpu::Faces::single(font),
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
            60,
            ChromeConfig::from_settings(&settings),
        )
        .with_macro_dir(dir);
        app.refresh_hits(SIZE);
        app
    }

    /// A window whose **program** is a sink: it keeps every byte the window
    /// writes and answers nothing.
    ///
    /// A test that needs a **screen** with a known text does not need a shell
    /// — it needs a grid it can write into, and this is one.
    struct Sink {
        written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    }

    impl emuterra_ui::transport::Transport for Sink {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
        }
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.written
                .lock()
                .expect("the sink's lock")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
            Ok(())
        }
        fn child_status(
            &mut self,
        ) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
            Ok(None)
        }
        fn fault(&mut self) -> Option<String> {
            None
        }
        fn is_remote(&self) -> bool {
            false
        }
    }

    /// A window with **one** pane whose program is a sink.
    fn an_offline_app(dir: &std::path::Path) -> TerminalApp {
        let settings = emuterra_session::Settings::default();
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
        let session = emuterra_ui::session::Session::from_transport(
            Box::new(Sink {
                written: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
            80,
            24,
        );
        let mut app = TerminalApp::with_session(
            "text",
            session,
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(font),
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
            0,
            ChromeConfig::from_settings(&settings),
        )
        .with_macro_dir(dir);
        app.refresh_hits(SIZE);
        app
    }

    /// A key that types one character.
    fn typed(character: char) -> emuterra_termcore::Key {
        emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(character),
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// Presses a key through the window's own door and carries out what it
    /// means.
    fn press(app: &mut TerminalApp, key: emuterra_termcore::Key) {
        if let Some(action) = app.press(key) {
            app.apply(action);
        }
    }

    /// The pixel at the centre of the cell (row, col) of the first pane.
    fn cell_px(app: &TerminalApp, row: u32, col: u32) -> (f32, f32) {
        let (ox, oy) = app.grid_origin();
        let (cw, ch) = app.cell_size();
        (ox + (col as f32 + 0.5) * cw, oy + (row as f32 + 0.5) * ch)
    }

    fn gestures(app: &mut TerminalApp, dir: &std::path::Path) -> Vec<Gesture> {
        assert!(app.stop_recording(), "saved: {}", app.note());
        emuterra_session::macros::MacroStore::new(dir)
            .load("m")
            .expect("the macro was written")
            .steps
            .into_iter()
            .filter_map(|s| match s {
                Step::Mouse(g) => Some(g),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_press_move_release_is_recorded_as_one_drag_with_both_cells() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = an_app(dir.path());
        assert!(app.start_recording("m"));
        let (x0, y0) = cell_px(&app, 2, 3);
        let (x1, y1) = cell_px(&app, 5, 20);
        app.on_pointer_moved(x0, y0);
        app.press_in_terminal((x0, y0));
        app.on_pointer_moved(x1, y1);
        app.on_button_released();
        let g = gestures(&mut app, dir.path());
        assert_eq!(g.len(), 1, "{g:?}");
        assert_eq!(g[0].kind, GestureKind::Drag);
        assert_eq!((g[0].row, g[0].col), (2, 3));
        assert_eq!((g[0].end_row, g[0].end_col), (5, 20));
    }

    #[test]
    fn two_wheel_turns_down_are_two_gestures_of_minus_one_notch() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = an_app(dir.path());
        assert!(app.start_recording("m"));
        let (x, y) = cell_px(&app, 4, 10);
        app.on_pointer_moved(x, y);
        // One notch is `lines_per_notch` lines; the wheel's down is negative.
        for _ in 0..2 {
            app.on_wheel_delta(emuterra_ui::mouse::WheelDelta::Lines(-3.0));
        }
        let g = gestures(&mut app, dir.path());
        assert_eq!(g.len(), 2, "{g:?}");
        for w in &g {
            assert_eq!(w.kind, GestureKind::Wheel);
            assert_eq!((w.row, w.col), (4, 10));
            assert_eq!(w.notches, -1);
        }
    }

    #[test]
    fn ctrl_held_during_a_click_is_in_the_gesture() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = an_app(dir.path());
        assert!(app.start_recording("m"));
        let (x, y) = cell_px(&app, 1, 1);
        app.on_pointer_moved(x, y);
        app.set_mods(ModifiersState::CONTROL);
        app.press_in_terminal((x, y));
        app.on_button_released();
        let g = gestures(&mut app, dir.path());
        assert_eq!(g.len(), 1, "{g:?}");
        assert_eq!(g[0].kind, GestureKind::Click);
        assert_eq!(g[0].mods & MOD_CTRL, MOD_CTRL);
    }

    // -----------------------------------------------------------------------
    // The name that is taken
    // -----------------------------------------------------------------------

    /// A recording under a name that is **taken** is refused, and the macro
    /// that is there stays **byte for byte** the one that was there.
    ///
    /// The write is atomic and it renames over the old file: a recording
    /// that was allowed to write would throw a macro away with no way back,
    /// and the person who lost it would have no idea where it went.
    #[test]
    fn a_recording_under_a_name_that_is_taken_is_refused_and_the_old_file_stays() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = MacroStore::new(dir.path());
        store
            .save(&Macro::with_steps(
                "taken",
                vec![Step::Keys(b"the old macro\r".to_vec())],
            ))
            .expect("the macro is written");
        let path = store.path_for("taken").expect("the macro's file");
        let before = std::fs::read(&path).expect("the macro's bytes");

        let mut app = an_offline_app(dir.path());
        assert!(
            !app.start_recording("taken"),
            "the recording under a taken name was allowed"
        );
        assert_eq!(
            app.note(),
            emuterra_session::tr!("status.macro-name-taken", "name" => &"taken"),
            "the strip says which name is taken: {}",
            app.note()
        );
        assert!(!app.is_recording(), "nothing is being recorded");

        let after = std::fs::read(&path).expect("the macro's bytes");
        assert_eq!(
            after, before,
            "the macro that was there is not the one that is there now"
        );
    }

    /// A macro that **appears** while the recording runs is not overwritten
    /// either — and the recording is **kept**, so the steps are not lost.
    #[test]
    fn a_macro_that_appears_while_the_recording_runs_is_not_overwritten() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_offline_app(dir.path());
        assert!(app.start_recording("late"), "the recording started");
        app.record_bytes(b"what the person typed\r");

        // The name is taken **now** — by another writer, the command line or
        // another window.
        let store = MacroStore::new(dir.path());
        store
            .save(&Macro::with_steps(
                "late",
                vec![Step::Keys(b"the old macro\r".to_vec())],
            ))
            .expect("the macro is written");
        let path = store.path_for("late").expect("the macro's file");
        let before = std::fs::read(&path).expect("the macro's bytes");

        assert!(
            !app.stop_recording(),
            "the recording overwrote a macro nobody asked it to destroy"
        );
        assert!(
            app.note().contains("already a macro called late"),
            "the strip says which name is taken: {}",
            app.note()
        );
        assert!(
            app.is_recording(),
            "the recording was thrown away instead of kept"
        );
        let after = std::fs::read(&path).expect("the macro's bytes");
        assert_eq!(
            after, before,
            "the macro that was there is not the one that is there now"
        );
    }

    /// The name panel **stays open** when the name is taken.
    ///
    /// The panel stays open for the reason every other form stays open: the
    /// person can correct the name and press *Record* again. Nothing is
    /// recorded under a name that is already there.
    #[test]
    fn the_name_panel_stays_open_when_the_name_is_taken() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let store = MacroStore::new(dir.path());
        store
            .save(&Macro::with_steps(
                "taken",
                vec![Step::Keys(b"the old macro\r".to_vec())],
            ))
            .expect("the macro is written");

        let mut app = an_offline_app(dir.path());
        app.open_macro_name_dialog();
        assert!(app.modal_is_open(), "the name is asked for");
        app.focus_modal_row(0);
        for character in "taken".chars() {
            press(&mut app, typed(character));
        }
        let record = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, key)| key == "record")
            .expect("the Record button is on the panel")
            .0;
        app.modal_button_press(record);

        assert!(
            app.modal_is_open(),
            "the panel closed on a name that is taken"
        );
        assert!(
            !app.is_recording(),
            "the recording started under a name that is taken"
        );
        assert!(
            app.note().contains("already a macro called taken"),
            "the strip says which name is taken: {}",
            app.note()
        );
    }

    /// The window's **close** saves the recording — and a name that was taken
    /// in the meantime is not a reason to throw the steps away.
    ///
    /// The close question promises that quitting **saves** the recording, and
    /// there is nobody left to free a name when the window is closing: the
    /// macro is written under the first free name, and the macro that was
    /// there is left alone.
    #[test]
    fn the_close_saves_the_recording_under_a_free_name_when_the_name_is_taken() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_offline_app(dir.path());
        assert!(app.start_recording("late"), "the recording started");
        app.record_bytes(b"what the person typed\r");

        let store = MacroStore::new(dir.path());
        store
            .save(&Macro::with_steps(
                "late",
                vec![Step::Keys(b"the old macro\r".to_vec())],
            ))
            .expect("the macro is written");
        let path = store.path_for("late").expect("the macro's file");
        let before = std::fs::read(&path).expect("the macro's bytes");

        assert!(app.save_recording(), "the recording was saved");
        assert!(!app.is_recording(), "the recording is over");
        let after = std::fs::read(&path).expect("the macro's bytes");
        assert_eq!(
            after, before,
            "the macro that was there is not the one that is there now"
        );

        // The recording is under the first **free** name.
        let saved = store
            .load("late-2")
            .expect("the recording was written under a free name");
        assert_eq!(
            saved.steps,
            vec![Step::Keys(b"what the person typed\r".to_vec())],
            "the recording did not keep its steps"
        );
        assert!(
            app.note().contains("late-2"),
            "the strip says which name the macro got: {}",
            app.note()
        );
    }

    // -----------------------------------------------------------------------
    // The secret guard and the scrolled-back view
    // -----------------------------------------------------------------------
    /// A password prompt at the **live bottom** is still a password prompt
    /// when the view is **scrolled back**.
    ///
    /// The guard asks what the program is asking for, and the program asks at
    /// the bottom: the bytes go to the cursor, and the cursor is in the live
    /// screen. A view that is scrolled back shows the history, and the row
    /// under the cursor **on the screen** is a row of the past — a guard that
    /// read that row would answer for the past and record the secret.
    #[test]
    fn a_password_prompt_at_the_live_bottom_is_guarded_while_the_view_is_scrolled_back() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_offline_app(dir.path());

        // The program printed a lot and then asked for a secret.
        {
            let session = app.active_session_mut().expect("a session");
            let terminal = session.terminal_mut();
            terminal.advance(b"line\r\n".repeat(30).as_slice());
            terminal.advance(b"Password: ");
        }
        // The person scrolled back into the history.
        {
            let session = app.active_session_mut().expect("a session");
            let grid = session.terminal_mut().grid_mut();
            assert!(grid.scroll_by(3), "the view scrolled back");
        }

        assert!(app.start_recording("m"), "the recording started");
        app.record_bytes(b"the-secret");
        assert!(
            app.recording_is_paused(),
            "the recording did not pause at the password prompt"
        );

        // And the secret is in neither the steps nor the file.
        assert!(app.stop_recording(), "the recording was saved");
        let recorded = MacroStore::new(dir.path())
            .load("m")
            .expect("the macro was written");
        assert!(
            !format!("{:?}", recorded.steps).contains("the-secret"),
            "the secret is in the macro: {:?}",
            recorded.steps
        );
    }
}
