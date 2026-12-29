//! The **macros in the window** — the claims about them, as tests.
//!
//! ## What is being claimed
//!
//! 1. `record_then_play_sends_the_same_bytes` — what was recorded is what
//!    is played: the macro holds the **bytes** the terminal would have
//!    received, and the playback sends them into the pane.
//! 2. `the_macros_tab_lists_the_macros_and_no_longer_says_not_built` — the
//!    *Macros* side tab lists the macros of the machine, and the window does
//!    not promise a panel that is not there.
//! 3. `a_password_typed_into_the_password_panel_is_not_in_the_macro` — the
//!    recorder's **secret guard** holds in the window: a panel's bytes are
//!    never recorded.
//! 4. `a_playback_into_an_ended_session_stops_with_the_reason` — a macro that
//!    plays into a session that ended stops, and says why.
//! 5. `a_recording_can_be_stopped_from_the_panel_the_menu_and_the_status_strip`
//!    — the three doors of the panel, the menu and the strip end a recording.
//! 6. `a_macro_plays_into_the_pane_it_was_recorded_in` — a macro is a macro
//!    **of its pane**, and not of whichever pane happens to be active.
//!
//! ## What is **not** claimed here
//!
//! The **model** (the files), the **playback engine** and the **recorder's
//! guard** are proved in `crates/emuterra-session/tests/macros.rs`,
//! `crates/emuterra-ui/tests/macro_playback.rs` and
//! `crates/emuterra-ui/tests/macro_recorder.rs`. This file is about the
//! **window**: that the doors are the ones the recorder expects, that the
//! panel lists what is on the disk, and that the playback is driven into the
//! pane a person is looking at.
//!
//! ## No host, no network
//!
//! Every session here is a **local shell** of the test's own machine, and
//! the macros live in a **temporary directory**. Nothing here opens a
//! connection to anything.

use std::time::{Duration, Instant};

use emuterra_session::macros::{Macro, MacroStore, Step};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit, MacroAction, SideTab};

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

/// The marker the macro types — a word that is not on any screen before.
const MARKER: &str = "macro-marker";

/// The **secret** the password panel is given — a word that is nowhere else.
const SECRET: &str = "correcthorse";

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "text",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// A key that types one character.
fn a_character(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Opens the **Macros** tab by **clicking** it — the same way a person opens
/// it, because a test that set the tab's field would not prove that the
/// strip opens the panel.
fn open_the_macros_tab(app: &mut TerminalApp) {
    let map = app.refresh_hits(SIZE);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Macros))
        .expect("the Macros tab is on screen")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    assert_eq!(app.side_tab(), SideTab::Macros, "the click opened the tab");
}

/// Pumps the frames until the answer is what the test is waiting for.
fn pump_until(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        app.refresh_hits(SIZE);
        app.tick();
        if what(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the window did not reach {wanted}");
}

// ---------------------------------------------------------------------------
// 1. record → play
// ---------------------------------------------------------------------------

/// What was recorded is what is played.
///
/// The macro holds the **bytes** the terminal would have received — and not
/// the keys — and the playback sends exactly those bytes into the pane.
#[test]
fn record_then_play_sends_the_same_bytes() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app().with_macro_dir(dir.path());

    crate::shell_ready::wait_for_shell_ready("the local macro playback shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });

    // The recording starts.
    assert!(app.start_recording("deploy"), "the recording started");
    assert!(app.is_recording(), "the window says it is recording");

    // The **terminal door**: the bytes the terminal would have received.
    let typed = format!("echo {MARKER}\r");
    app.apply(Action::Write(typed.clone().into_bytes()));

    // The recording stops, and the macro is written.
    assert!(app.stop_recording(), "the macro was saved: {}", app.note());
    assert!(!app.is_recording(), "the window says it is not recording");

    // The macro holds **the bytes**.
    let store = MacroStore::new(dir.path());
    let recorded = store.load("deploy").expect("the macro was written");
    assert_eq!(
        recorded.steps,
        vec![Step::Keys(typed.clone().into_bytes())],
        "the macro holds the bytes and not the keys"
    );

    // And the playback sends them into the pane.
    let mut player = an_app().with_macro_dir(dir.path());
    assert!(
        player.play_macro("deploy"),
        "the macro was loaded: {}",
        player.note()
    );
    assert_eq!(player.playing_macro(), Some("deploy"));
    pump_until(
        &mut player,
        |app| app.pane_contains(0, MARKER),
        "the macro's bytes in the pane",
    );
    assert!(
        player.pane_contains(0, MARKER),
        "the macro's bytes never reached the pane: {}",
        player.note()
    );
}

// ---------------------------------------------------------------------------
// 2. the tab lists the macros
// ---------------------------------------------------------------------------

/// The *Macros* tab **lists the macros** and **no longer says it is not
/// built**.
///
/// The panel is here: it lists the macros of the machine, and the window does
/// not promise a panel that is not there. A line saying "not built yet" above
/// a panel that draws rows is a promise the panel has already broken.
#[test]
fn the_macros_tab_lists_the_macros_and_no_longer_says_not_built() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // A macro on the disk — written by the **store**, so the panel reads the
    // same files the command line reads.
    MacroStore::new(dir.path())
        .save(&Macro::with_steps(
            "deploy",
            vec![Step::Keys(b"ls -la\r".to_vec())],
        ))
        .expect("the macro was written");

    let mut app = an_app().with_macro_dir(dir.path());
    assert_eq!(
        app.macro_names(),
        ["deploy".to_string()],
        "the window knows the macro"
    );

    // The tab is open, and the macro is a **row** of it.
    open_the_macros_tab(&mut app);
    let map = app.refresh_hits(SIZE);
    assert_eq!(map.macro_rows.len(), 1, "the tab has a row for the macro");
    assert_eq!(map.macro_rows[0].hit, Hit::MacroRow(0));
    assert_eq!(
        map.hit_test(
            map.macro_rows[0].band.x + 1.0,
            map.macro_rows[0].band.y + 1.0
        ),
        Hit::MacroRow(0),
        "a click on the row reaches the row"
    );

    // And the four actions are on screen, each its own target.
    let actions: Vec<Hit> = map.macro_actions.iter().map(|spot| spot.hit).collect();
    assert_eq!(
        actions,
        vec![
            Hit::MacroAction(MacroAction::Record),
            Hit::MacroAction(MacroAction::Stop),
            Hit::MacroAction(MacroAction::Play),
            Hit::MacroAction(MacroAction::Delete),
        ],
        "the panel has the four actions"
    );

    // The empty state does **not** promise a phase, and does not say the
    // panel is missing.
    let empty = emuterra_ui::chrome::sidebar_empty_state(SideTab::Macros, 3, 0, 0)
        .expect("the Macros tab has an empty state");
    assert!(
        empty.phase.is_none(),
        "the panel is built, so it does not promise a phase: {empty:?}"
    );
    assert!(
        !empty.sentence.contains("not built"),
        "the panel does not say it is not built: {empty:?}"
    );

    // And the menu's row is **built** — the window does not draw a working
    // row disabled.
    let menu = emuterra_ui::menu_bar::menu("Macros").expect("the Macros menu");
    let record = menu
        .entries
        .iter()
        .find(|entry| entry.label_key == "menu-macros.record-a-macro")
        .expect("the row is in the menu");
    assert!(
        record.disabled_reason().is_none(),
        "the row is drawn disabled: {:?}",
        record.disabled_reason()
    );
}

// ---------------------------------------------------------------------------
// 3. the secret guard
// ---------------------------------------------------------------------------

/// A password typed into the **password panel** is not in the macro.
///
/// Every password, passphrase and master-password field in the program is a
/// modal, and the recorder's first rule is that a panel's bytes are **never**
/// recorded. The window's doors honour it: the modal door is not fed at all.
#[test]
fn a_password_typed_into_the_password_panel_is_not_in_the_macro() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app().with_macro_dir(dir.path());
    assert!(
        app.start_recording("with-a-password"),
        "the recording started"
    );

    // The **password panel** is open — the panel the program asks a secret
    // in.
    let request = emuterra_ui::prompt::PromptRequest::Password {
        host: "web-1.example".to_string(),
        port: 22,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered: false,
        remember_default: false,
        stored_where: "the vault".to_string(),
        last_error: None,
        host_key_just_accepted: false,
    };
    let id = 1u64;
    let modal = emuterra_ui::prompt::prompt_modal(id, &request).expect("the panel is built");
    app.open_prompt_modal(id, modal);

    // The password is typed into it.
    for c in SECRET.chars() {
        app.press(a_character(c));
    }

    // The recording stops, and the macro is written.
    assert!(app.stop_recording(), "the macro was saved: {}", app.note());

    // The secret is **not** in the macro.
    let store = MacroStore::new(dir.path());
    let recorded = store
        .load("with-a-password")
        .expect("the macro was written");
    for step in &recorded.steps {
        if let Step::Keys(bytes) = step {
            assert!(
                !bytes
                    .windows(SECRET.len())
                    .any(|window| window == SECRET.as_bytes()),
                "the password is in the macro: {step:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 4. the playback stops
// ---------------------------------------------------------------------------

/// A playback into an **ended** session stops, and says why.
///
/// A macro that plays into a pane whose session ended must stop with the
/// reason — and not type into another pane: the pane's index is the only
/// thing that says which session the macro was meant for.
#[test]
fn a_playback_into_an_ended_session_stops_with_the_reason() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    // A macro that **waits**, so the playback is still running when the
    // session ends.
    MacroStore::new(dir.path())
        .save(&Macro::with_steps("slow", vec![Step::Sleep(60_000)]))
        .expect("the macro was written");

    let mut app = an_app().with_macro_dir(dir.path());
    assert!(
        app.play_macro("slow"),
        "the macro was loaded: {}",
        app.note()
    );
    app.tick();
    assert_eq!(app.playing_macro(), Some("slow"), "the macro is playing");

    // The session ends: the pane is closed.
    assert!(app.close_pane(0), "the pane was closed");

    // The playback stops, and says why.
    app.tick();
    assert!(
        app.playing_macro().is_none(),
        "the macro is still playing: {}",
        app.note()
    );
    let note = app.note();
    assert!(
        note.contains("the macro stopped"),
        "the strip does not say that the macro stopped: {note}"
    );
    assert!(
        note.contains("the session it played into is gone"),
        "the strip does not say why: {note}"
    );
}

// ---------------------------------------------------------------------------
// 6. the pane the macro was recorded in
// ---------------------------------------------------------------------------

/// A macro plays into the pane it was **recorded** in.
///
/// A macro is recorded in one pane, and it is a macro **of that pane**: a
/// person who recorded it in the SSH pane and then looked at the local pane
/// would have the macro type into the local shell otherwise. The pane that is
/// gone falls back to the active pane — a macro of a pane that is not there
/// is a macro of the pane the person is looking at.
#[test]
fn a_macro_plays_into_the_pane_it_was_recorded_in() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (mut app, first, second) = two_panes(dir.path());

    // The recording is made in the **second** pane: it is the active one.
    assert_eq!(app.active_index(), Some(1), "the second pane is active");
    assert!(app.start_recording("where"), "the recording started");
    app.record_bytes(b"into-the-second-pane\r");
    assert!(app.stop_recording(), "the macro was saved: {}", app.note());

    // The person looks at the **first** pane again — and plays the macro.
    assert!(app.focus_pane(0), "the first pane is active");
    assert_eq!(app.active_index(), Some(0), "the first pane is active");
    assert!(
        app.play_macro("where"),
        "the macro was loaded: {}",
        app.note()
    );
    app.tick();

    assert_eq!(
        second.lock().expect("the second pane's lock").as_slice(),
        b"into-the-second-pane\r",
        "the macro did not play into the pane it was recorded in"
    );
    assert!(
        first.lock().expect("the first pane's lock").is_empty(),
        "the macro typed into the pane that happens to be active"
    );
}

/// A pane number read from a file is another run's numbering: the macro plays
/// into the focused pane, whatever that number names now.
#[test]
fn a_pane_number_read_from_a_file_selects_no_pane() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (mut app, first, second) = two_panes(dir.path());
    let other = app.pane_id(1).expect("the second pane").0;
    MacroStore::new(dir.path())
        .save(&Macro::with_steps("saved", vec![Step::Keys(b"date\r".to_vec())]).in_pane(other))
        .expect("the macro is written");

    assert!(app.focus_pane(0), "the first pane is active");
    assert!(app.play_macro("saved"), "{}", app.note());
    app.tick();

    assert_eq!(first.lock().expect("the lock").as_slice(), b"date\r");
    assert!(
        second.lock().expect("the lock").is_empty(),
        "the macro typed into a pane it was not recorded in"
    );
}

/// A copy of a macro recorded here keeps its pane.
#[test]
fn a_copy_of_a_recorded_macro_plays_into_the_recorded_pane() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (mut app, first, second) = two_panes(dir.path());
    assert!(app.start_recording("where"), "the recording started");
    app.record_bytes(b"pwd\r");
    assert!(app.stop_recording(), "{}", app.note());
    app.refresh_macros();
    assert!(app.duplicate_macro(0), "{}", app.note());

    assert!(app.focus_pane(0), "the first pane is active");
    assert!(app.play_macro("where-copy"), "{}", app.note());
    app.tick();

    assert_eq!(second.lock().expect("the lock").as_slice(), b"pwd\r");
    assert!(first.lock().expect("the lock").is_empty());
}

/// The bytes a pane's program received.
type Written = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

/// A window with **two** panes, each with its own program that keeps every
/// byte it is given.
fn two_panes(dir: &std::path::Path) -> (TerminalApp, Written, Written) {
    let settings = emuterra_session::Settings::default();
    let first = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let second = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut app = TerminalApp::with_session(
        "text",
        emuterra_ui::session::Session::from_transport(
            Box::new(Sink {
                written: first.clone(),
            }),
            COLUMNS,
            ROWS,
        ),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_macro_dir(dir);
    app.add_pane(
        emuterra_ui::session::Session::from_transport(
            Box::new(Sink {
                written: second.clone(),
            }),
            COLUMNS,
            ROWS,
        ),
        "second".to_string(),
    );
    (app, first, second)
}

/// A program that keeps every byte the window writes to it and answers
/// nothing.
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
            .expect("the program's lock")
            .extend_from_slice(bytes);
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

// ---------------------------------------------------------------------------
// 5. A recording can be stopped
// ---------------------------------------------------------------------------

/// While a recording runs — with **no macro listed yet** — the panel shows
/// *Stop*, the Macros menu offers *Stop recording*, the status strip carries a
/// `● REC` cell, and each of the three ends the recording and lists the macro.
#[test]
fn a_recording_can_be_stopped_from_the_panel_the_menu_and_the_status_strip() {
    for door in ["panel", "menu", "status"] {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_app().with_macro_dir(dir.path());
        open_the_macros_tab(&mut app);
        assert!(app.start_recording("m1"), "the recording started");

        let map = app.refresh_hits(SIZE);
        let stop_in_panel = map
            .macro_actions
            .iter()
            .find(|spot| spot.hit == Hit::MacroAction(MacroAction::Stop))
            .expect("the panel has a Stop")
            .band;
        let strip = app.status_strip("");
        assert_eq!(strip.recording.as_deref(), Some("m1"), "the strip knows");
        match door {
            "panel" => {
                app.click_at(
                    stop_in_panel.x + stop_in_panel.w / 2.0,
                    stop_in_panel.y + stop_in_panel.h / 2.0,
                );
            }
            "menu" => {
                assert!(app.open_menu_bar("Macros"));
                let rows = app.open_menu_rows();
                let index = rows
                    .iter()
                    .position(|row| row.label.contains("Stop recording"))
                    .expect("the menu offers Stop while recording");
                assert!(app.choose_menu_bar_row(index));
            }
            _ => {
                let cell = map
                    .status_cells
                    .iter()
                    .find(|spot| spot.hit == Hit::StatusRecording)
                    .expect("the ● REC cell is a target")
                    .band;
                app.click_at(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
            }
        }
        assert!(!app.is_recording(), "{door}: the recording stopped");
        let store = MacroStore::new(dir.path());
        assert!(store.load("m1").is_ok(), "{door}: the macro is listed");
    }
}

/// The panel's four buttons say what they can **act on**.
///
/// `MacroAction::enabled` is the one answer the panel's painter draws from and the
/// window's handlers refuse by. It used to answer for *Play* alone and call the
/// rest pressable, so a *Stop* over no recording and a *Play*/*Delete* over a list
/// with nothing chosen were drawn live — and each then answered with a status note
/// saying it could not. A button that is drawn live and refuses when pressed is the
/// "it highlighted and then did nothing" defect the disabled look exists to remove.
#[test]
fn the_macros_panel_draws_live_only_the_buttons_it_can_act_on() {
    use emuterra_ui::chrome::MacroPaneView;
    let rows = vec!["deploy".to_string()];
    let view = |selected: Option<usize>, recording: bool| MacroPaneView {
        rows: rows.clone(),
        selected,
        recording,
        ..Default::default()
    };

    // Nothing chosen, no recording: the only live door is *Record*.
    let idle = view(None, false);
    assert!(
        MacroAction::Record.enabled(&idle),
        "*Record* opens the recorder"
    );
    assert!(
        !MacroAction::Stop.enabled(&idle),
        "*Stop* has no recording to stop"
    );
    assert!(
        !MacroAction::Play.enabled(&idle),
        "*Play* has no chosen macro to play"
    );
    assert!(
        !MacroAction::Delete.enabled(&idle),
        "*Delete* has no chosen macro to remove"
    );

    // A macro chosen: *Play* and *Delete* have their subject.
    let chosen = view(Some(0), false);
    assert!(
        MacroAction::Play.enabled(&chosen),
        "*Play* has the chosen macro"
    );
    assert!(
        MacroAction::Delete.enabled(&chosen),
        "*Delete* has the chosen macro"
    );
    assert!(
        !MacroAction::Stop.enabled(&chosen),
        "*Stop* still has no recording"
    );

    // A recording running: *Record* is closed and *Stop* is the door, and *Play*
    // waits for the recording to stop — a playback typed into the pane the
    // recorder is watching is a recording that holds its own playback (QA5C).
    let recording = view(Some(0), true);
    assert!(
        !MacroAction::Record.enabled(&recording),
        "*Record* is one at a time"
    );
    assert!(
        MacroAction::Stop.enabled(&recording),
        "*Stop* is the door while a recording runs"
    );
    assert!(
        !MacroAction::Play.enabled(&recording),
        "*Play* waits for *Stop*"
    );
    assert!(
        MacroAction::Delete.enabled(&recording),
        "*Delete* removes a file of the store and has nothing to do with the recorder"
    );
}

// ---------------------------------------------------------------------------
// CODE-A-3: a macro plays into the pane it was meant for, or not at all
// ---------------------------------------------------------------------------

/// The words the strip says when the pane a macro played into is gone.
const SESSION_GONE: &str = "the session it played into is gone";

/// A macro that **waits** and then types: the playback is still running when
/// the window is changed under it, and its bytes are due afterwards.
fn a_macro_that_waits_then_types(name: &str, marker: &str) -> Macro {
    Macro::with_steps(
        name,
        vec![
            Step::Sleep(200),
            Step::Keys(format!("{marker}\r").into_bytes()),
        ],
    )
}

/// Ticks the window for a while — long enough for the wait to run out.
fn tick_for(app: &mut TerminalApp, how_long: Duration) {
    let deadline = Instant::now() + how_long;
    while Instant::now() < deadline {
        app.refresh_hits(SIZE);
        app.tick();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A playback whose pane is **closed** while it waits stops, and the pane
/// that took its place is not typed into.
#[test]
fn macro_playback_stops_when_its_pane_is_closed() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    MacroStore::new(dir.path())
        .save(&a_macro_that_waits_then_types("slow", MARKER))
        .expect("the macro was written");
    let (mut app, _first, second) = two_panes(dir.path());

    // The macro plays into the **first** pane.
    assert!(app.focus_pane(0), "the first pane is active");
    assert!(
        app.play_macro("slow"),
        "the macro was loaded: {}",
        app.note()
    );
    app.tick();
    assert_eq!(app.playing_macro(), Some("slow"), "the macro is playing");

    // That pane closes while the macro waits: the second pane takes its index.
    assert!(app.close_pane(0), "the pane was closed");
    assert_eq!(app.pane_count(), 1);

    // The wait runs out, and the macro must not type into the survivor.
    tick_for(&mut app, Duration::from_millis(800));
    assert!(
        second.lock().expect("the second pane's lock").is_empty(),
        "the macro typed into the pane that took its place: {:?}",
        second.lock().expect("the second pane's lock")
    );
    assert!(
        app.playing_macro().is_none(),
        "the macro is still playing: {}",
        app.note()
    );
    assert!(
        app.note().contains(SESSION_GONE),
        "the strip does not say why: {}",
        app.note()
    );
}

/// The host source a bookmark with a **sealed** startup macro needs.
fn a_host_source_with_a_startup_macro(
    dir: &std::path::Path,
    name: &str,
    blob: &str,
    store: std::sync::Arc<dyn emuterra_secrets::SecretStore>,
) -> emuterra_ui::host_details_dialog::HostSource {
    use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
    let bookmarks = dir.join("bookmarks.toml");
    BookmarkStore::with_settings(bookmarks.clone(), dir.join("settings.toml"))
        .upsert(Bookmark {
            name: name.to_string(),
            hostname: "web-1.example".to_string(),
            port: 22,
            user: "root".to_string(),
            startup_macro: Some(blob.to_string()),
            ..Bookmark::default()
        })
        .expect("the bookmark is written");
    emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.join("ssh_config"),
        bookmarks,
        settings_path: Some(dir.join("settings.toml")),
        store,
        agent: None,
        reveal_s: 0,
        clipboard_clear_s: 0,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    }
}

/// A startup macro whose pane is **closed** while it waits stops, and the pane
/// that took its place is not typed into.
#[test]
fn startup_macro_stops_when_its_pane_is_closed() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let secrets = emuterra_secrets::MemoryStore::new();
    let blob = emuterra_core::macro_seal::seal(
        &a_macro_that_waits_then_types("startup", "startup-marker"),
        &secrets,
    )
    .expect("the macro is sealed");
    let source = a_host_source_with_a_startup_macro(
        dir.path(),
        "web-1",
        &blob,
        std::sync::Arc::new(secrets),
    );

    let (app, _first, _second) = two_panes(dir.path());
    let mut app = app.with_host_source(source);
    // The bookmark's session opens: the pane is added, and its startup macro
    // starts with it.
    let typed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    app.add_pane(
        emuterra_ui::session::Session::from_transport(
            Box::new(Sink {
                written: typed.clone(),
            }),
            COLUMNS,
            ROWS,
        ),
        "web-1".to_string(),
    );
    let macro_pane = app.pane_count() - 1;
    assert!(
        app.startup_macro().is_some(),
        "the sealed startup macro was not opened: {}",
        app.note()
    );
    // A pane **after** the macro's, so that closing a pane above it shifts
    // another pane into the index the macro remembers.
    let after = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    app.add_pane(
        emuterra_ui::session::Session::from_transport(
            Box::new(Sink {
                written: after.clone(),
            }),
            COLUMNS,
            ROWS,
        ),
        "after".to_string(),
    );
    app.tick();

    // The macro's **own** pane closes while it waits: the pane after it takes
    // the index the macro remembers.
    assert!(app.close_pane(macro_pane), "the macro's pane was closed");
    assert_eq!(app.pane_count(), 3);

    // The wait runs out, and the macro must not type into the pane that took
    // the remembered index.
    tick_for(&mut app, Duration::from_millis(800));
    for written in [&typed, &after] {
        assert!(
            written.lock().expect("the pane's lock").is_empty(),
            "the startup macro typed into a pane it was not meant for: {:?}",
            written.lock().expect("the pane's lock")
        );
    }
    assert!(
        app.startup_macro().is_none(),
        "the startup macro is still playing: {}",
        app.note()
    );
    assert!(
        app.note().contains(SESSION_GONE),
        "the strip does not say why: {}",
        app.note()
    );
}
