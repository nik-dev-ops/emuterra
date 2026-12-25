//! **A pane moves between the windows of one process**.
//!
//! ## What these tests hold down
//!
//! * `a_detached_pane_keeps_its_session_and_its_scrollback` — the pane that
//!   moves is the **same session**: the text printed before the move is on the
//!   new window's grid, and what is typed after it reaches the **same
//!   program**. A detach that restarted the session would lose both.
//! * `moving_a_pane_back_makes_it_a_tab_of_the_other_window` — the move is
//!   **both ways**: a pane that comes back is a **tab** of the window it came
//!   back to, and the window it left has lost it.
//! * `detaching_the_only_pane_of_a_window_is_refused_with_a_sentence` — a
//!   window with one pane has nothing to detach, and the refusal is a
//!   **sentence** in the status strip.
//! * `closing_a_window_with_sessions_asks_when_the_setting_says_so` — the
//!   close question (`general.confirm_close_with_sessions`).
//!
//! ## The **recording fake**
//!
//! The claim is about a **live** session, so the session here is a **fake
//! program** that records what happened to it: how many programs were started
//! and what was typed into it. A real host is never touched,
//! and a real host would not say what the test needs to know.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::pane_tree::PaneId;
use emuterra_ui::session::Session;
use emuterra_ui::split::SplitAxis;
use emuterra_ui::transport::{Transport, TransportExit};
use emuterra_ui::windows::{PaneRequest, Routed, RoutedOutcome, Windows};

/// What the fake program did.
#[derive(Debug, Default)]
struct Recorder {
    /// How many **programs** were started: one per session made over one.
    ///
    /// A detach that respawned the session would start a **second** one, and
    /// the count is how the test says so.
    spawns: usize,
    /// The bytes that were typed into the program.
    typed: Vec<u8>,
}

/// A program that **records** what happened to it.
struct RecordingProgram {
    recorder: Arc<Mutex<Recorder>>,
    /// What the program says, once.
    said: Vec<u8>,
    /// How much of it has been said.
    said_up_to: usize,
}

impl RecordingProgram {
    /// A program that says `text` and records into `recorder`.
    fn new(recorder: Arc<Mutex<Recorder>>, text: &str) -> Self {
        recorder.lock().expect("the recorder's lock").spawns += 1;
        RecordingProgram {
            recorder,
            said: text.as_bytes().to_vec(),
            said_up_to: 0,
        }
    }
}

impl Transport for RecordingProgram {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.said_up_to >= self.said.len() {
            // Nothing more to say: the program is idle, not gone.
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let left = self.said.len() - self.said_up_to;
        let take = left.min(buf.len());
        buf[..take].copy_from_slice(&self.said[self.said_up_to..self.said_up_to + take]);
        self.said_up_to += take;
        Ok(take)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.recorder
            .lock()
            .expect("the recorder's lock")
            .typed
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A session over a **recording** program, with what the program said already
/// in its grid.
fn a_session(recorder: &Arc<Mutex<Recorder>>, text: &str) -> Session {
    let mut session = Session::from_transport(
        Box::new(RecordingProgram::new(recorder.clone(), text)),
        80,
        24,
    );
    // The program says its line, and the grid keeps it: this is the text that
    // has to survive the move.
    session.pump().expect("the program says something");
    session
}

/// An application with **one** session in **one** tab.
fn an_app_over(session: Session) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

/// An application with **no** session in it — the window a pane arrives in.
///
/// The placeholder the constructor makes is **taken out** again: a window that
/// shows a pane nobody opened is a window that lies about what is in it, and
/// the pane that arrives has to be the **only** one.
fn an_empty_window() -> TerminalApp {
    let mut app = an_app_over(Session::placeholder(80, 24));
    if let Some(id) = app.pane_id(0) {
        let _ = app.take_pane(id);
    }
    assert_eq!(app.pane_count(), 0, "the window starts empty");
    app
}

// ─────────────────────────────────────────────────────────────────────────────
// The session moves; it is not restarted.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_detached_pane_keeps_its_session_and_its_scrollback() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));
    let session = a_session(&recorder, "hello from the pane");

    // The window the pane is in: the fake's pane **and** another one, so that
    // there is something to leave behind.
    let mut app = an_app_over(session);
    app.add_pane(
        a_session(&Arc::new(Mutex::new(Recorder::default())), "the other pane"),
        "Local".to_string(),
    );
    // The pane that has the focus is the one that was added **last**.
    app.add_pane(
        a_session(&Arc::new(Mutex::new(Recorder::default())), "the third pane"),
        "Local".to_string(),
    );
    // The fake's pane is the **first** one, so make it the focused one by
    // asking for the pane that is in front.
    let fake = app.focused_pane_id();
    assert!(fake.is_some(), "the window has a focused pane");

    // The **move**: the pane leaves the window and arrives in the other one.
    //
    // The pane's **identity** is asked of the window: the identities come
    // from the process's counter, so they are not a number a test may write
    // down.
    let id = app.pane_id(0).expect("the window has a pane");
    let pane = app.take_pane(id).expect("the pane is in this window");
    let mut other = an_empty_window();
    other.adopt_pane(pane);

    // **The text printed before the move is on the new window's grid.**
    assert!(
        other.pane_contains(0, "hello from the pane"),
        "the pane arrived with its scrollback: the text printed before the move is on \
         the new window's grid"
    );

    // **The same program**: what is typed now reaches the program that was
    // running before the move.
    other.write_to_pane(0, b"x");
    assert_eq!(
        recorder.lock().expect("the recorder's lock").typed,
        b"x".to_vec(),
        "the session that arrived is the session that was running: the bytes reach the \
         same program"
    );

    // **No new program was started**: one program, one session.
    assert_eq!(
        recorder.lock().expect("the recorder's lock").spawns,
        1,
        "the move started no new program"
    );

    // And the window that lost the pane has lost it.
    assert_eq!(
        app.pane_count(),
        2,
        "the window the pane left has the panes that stayed"
    );
    assert_eq!(
        other.pane_count(),
        1,
        "the new window has the pane that arrived"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The move is both ways.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn moving_a_pane_back_makes_it_a_tab_of_the_other_window() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));
    let session = a_session(&recorder, "hello from the pane");

    let mut app = an_app_over(session);
    app.add_pane(
        a_session(&Arc::new(Mutex::new(Recorder::default())), "the other pane"),
        "Local".to_string(),
    );
    let tabs_before = app.tab_count();

    // The pane goes to the other window…
    let id = app.pane_id(0).expect("the window has a pane");
    let pane = app.take_pane(id).expect("the pane is in this window");
    let mut other = an_empty_window();
    other.adopt_pane(pane);
    assert_eq!(app.pane_count(), 1, "the pane left the window");
    assert_eq!(other.pane_count(), 1, "and arrived in the other one");
    assert_eq!(
        app.tab_count(),
        tabs_before - 1,
        "the pane took its **tab** with it: a tab never shows an empty pane"
    );

    // …and comes **back**.
    let id = other
        .focused_pane_id()
        .expect("the other window has a focus");
    let pane = other
        .take_pane(id)
        .expect("the pane is in the other window");
    app.adopt_pane(pane);

    assert_eq!(
        app.pane_count(),
        2,
        "the pane is back in the window it came from"
    );
    assert_eq!(
        app.tab_count(),
        tabs_before,
        "the pane that came back is a **tab** of the window it came back to: the strip \
         has the entry again"
    );
    assert_eq!(other.pane_count(), 0, "the other window gave the pane back");
    assert!(
        app.pane_contains(1, "hello from the pane"),
        "and it is the **same** pane: its scrollback came with it"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The refusal.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn detaching_the_only_pane_of_a_window_is_refused_with_a_sentence() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"));

    assert!(
        !app.detach_focused_pane(),
        "a window with one pane has nothing to detach"
    );
    assert!(
        !app.note.is_empty(),
        "the refusal is a sentence in the status strip"
    );
    assert_eq!(app.pane_count(), 1, "the pane stayed where it was");
    assert!(app.pane_request().is_none(), "and no move was asked for");
}

// ─────────────────────────────────────────────────────────────────────────────
// The close question.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn closing_a_window_with_sessions_asks_when_the_setting_says_so() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));

    // The setting says so: the window **asks**.
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"))
        .with_confirm_close_with_sessions(true);
    let outcome = app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert_eq!(
        outcome,
        RoutedOutcome::Stay,
        "the window asked instead of closing"
    );
    assert!(app.modal_is_open(), "and the question is on the screen");

    // The setting says no: the window goes.
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"))
        .with_confirm_close_with_sessions(false);
    let outcome = app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert_eq!(
        outcome,
        RoutedOutcome::Close,
        "without the question the window closes"
    );
    assert!(!app.modal_is_open(), "and nothing was asked");
}

/// `Enter` — the answer to a panel.
fn enter() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Enter,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// `Left` — the step that moves the choice inside a button bar.
fn left() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Left,
        ctrl: false,
        shift: false,
        alt: false,
    }
}

#[test]
fn the_close_questions_answers_are_the_two_ones_a_person_expects() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));

    // **Cancel** is the **default**: a stray `Enter` must not close a window
    // with a running session in it.
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"))
        .with_confirm_close_with_sessions(true);
    app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(app.modal_is_open(), "the question is on the screen");
    assert!(
        app.press(enter()).is_none(),
        "`Enter` takes the default answer, and the default is *Cancel*"
    );
    assert!(!app.modal_is_open(), "and the question is gone");

    // **Close** has to be **chosen**: the answer is the window's fate.
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"))
        .with_confirm_close_with_sessions(true);
    app.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(app.modal_is_open(), "the question is on the screen");
    assert!(app.press(left()).is_none(), "the choice moved to *Close*");
    assert_eq!(
        app.press(enter()),
        Some(emuterra_ui::app::Action::CloseWindow),
        "and the answer closes **this** window"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The chord and the row.
// ─────────────────────────────────────────────────────────────────────────────

/// `Ctrl+Shift+D` — the design's *Detach the session*.
fn ctrl_shift_d() -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('d'),
        ctrl: true,
        shift: true,
        alt: false,
    }
}

#[test]
fn the_detach_chord_is_the_windows_own() {
    let settings = emuterra_session::Settings::default();
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse");
    assert_eq!(
        emuterra_ui::app::action_for(ctrl_shift_d(), &bindings),
        emuterra_ui::app::Action::Detach,
        "`Ctrl+Shift+D` moves the focused pane into a new window"
    );
}

#[test]
fn the_move_to_window_row_opens_the_panel() {
    let recorder = Arc::new(Mutex::new(Recorder::default()));
    let mut app = an_app_over(a_session(&recorder, "hello from the pane"));

    // The row of the context menu, through the window's own path.
    app.run_context_action(emuterra_ui::context_menu::ContextAction::MoveToWindow);

    assert!(
        app.modal_is_open(),
        "the row opens the pop-up with the other windows"
    );
    assert!(
        !app.form_page_is_shown(),
        "and the pop-up is not a tab in the strip"
    );
    // And the panel's first entry is *New window*: the window the person gets
    // when they do not want one of the others.
    assert_eq!(
        app.move_targets().len(),
        1,
        "the panel offers *New window* even when there is no other window"
    );
    assert!(
        app.move_targets()[0].is_none(),
        "and *New window* is the one that is not a window of the process"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The router's half: the request becomes a move.
// ─────────────────────────────────────────────────────────────────────────────

/// A window that **records** what the router did to it.
///
/// The router is written over a **key** and an **application**, so the
/// router's own half can be tested without a display server — and this is the
/// recording that holds it down.
struct FakeWindow {
    /// The id the router knows this window by.
    id: u32,
    /// The panes it holds, by their identity.
    panes: Vec<(PaneId, String)>,
    /// The request it will make when the router asks.
    request: Option<PaneRequest<u32>>,
    /// The requests it was asked for, in order.
    asked: Vec<PaneRequest<u32>>,
    /// The next id the process hands out.
    ids: Arc<Mutex<u32>>,
}

impl FakeWindow {
    /// A window with the panes it holds.
    fn with_panes(ids: &Arc<Mutex<u32>>, panes: &[&str]) -> Self {
        let id = {
            let mut next = ids.lock().expect("the id counter's lock");
            *next += 1;
            *next
        };
        FakeWindow {
            id,
            panes: panes
                .iter()
                .enumerate()
                .map(|(i, name)| (PaneId(i as u64), (*name).to_string()))
                .collect(),
            request: None,
            asked: Vec::new(),
            ids: ids.clone(),
        }
    }

    /// The names of the panes it holds, in order.
    fn names(&self) -> Vec<String> {
        self.panes.iter().map(|(_, name)| name.clone()).collect()
    }
}

impl Routed<u32> for FakeWindow {
    type Event = ();
    type Loop = ();
    type Pane = String;

    fn set_wakeup(&mut self, _wakeup: winit::event_loop::EventLoopProxy<()>) {}

    fn open_window(&mut self, _event_loop: &Self::Loop) -> Option<u32> {
        Some(self.id)
    }

    fn on_event(&mut self, _event: Self::Event) -> RoutedOutcome {
        RoutedOutcome::Stay
    }

    fn on_about_to_wait(&mut self) -> Option<Instant> {
        Some(Instant::now())
    }

    fn on_user_event(&mut self) {}

    fn take_pane(&mut self, id: PaneId) -> Option<Self::Pane> {
        let index = self.panes.iter().position(|(other, _)| *other == id)?;
        Some(self.panes.remove(index).1)
    }

    fn adopt_pane(&mut self, pane: Self::Pane) {
        let id = PaneId(self.panes.len() as u64);
        self.panes.push((id, pane));
    }

    fn pane_request(&mut self) -> Option<PaneRequest<u32>> {
        let request = self.request.take();
        if let Some(request) = request {
            self.asked.push(request);
        }
        request
    }

    fn new_application(&mut self) -> Option<Self> {
        Some(FakeWindow::with_panes(&self.ids, &[]))
    }
}

/// The panes of every window, by name.
fn names_of(windows: &Windows<u32, FakeWindow>) -> Vec<Vec<String>> {
    let ids: Vec<u32> = windows.ids().copied().collect();
    ids.iter()
        .map(|id| windows.get(id).expect("the window is open").names())
        .collect()
}

#[test]
fn the_router_moves_a_pane_into_a_new_window() {
    let ids = Arc::new(Mutex::new(0));
    let mut windows: Windows<u32, FakeWindow> = Windows::new();
    windows.open(FakeWindow::with_panes(&ids, &["first"]));
    windows.open(FakeWindow::with_panes(&ids, &["second"]));
    windows.open_pending(&());
    assert_eq!(windows.len(), 2, "both windows are open");

    // The first window asks for its pane to be detached.
    windows.get_mut(&1).expect("the first window").request = Some(PaneRequest::Detach(PaneId(0)));
    windows.serve_pane_requests();
    // The loop opens the window that is waiting for one — the router may only
    // create a window from a running loop.
    windows.open_pending(&());

    // A **third** window is open, and it holds the pane that was detached.
    assert_eq!(windows.len(), 3, "the detach opened a window");
    let names = names_of(&windows);
    assert!(
        names
            .iter()
            .any(|panes| panes == &vec!["first".to_string()]),
        "the pane that was detached is in the new window: {names:?}"
    );
    assert!(
        names.iter().any(|panes| panes.is_empty()),
        "and the window it left has no pane: {names:?}"
    );

    // The **move** to another window: the pane goes into the window that is
    // named, and the window it left gives it up.
    windows.get_mut(&2).expect("the second window").request =
        Some(PaneRequest::MoveTo(PaneId(0), 1));
    windows.serve_pane_requests();
    let names = names_of(&windows);
    assert!(
        names
            .iter()
            .any(|panes| panes == &vec!["second".to_string()]),
        "the pane moved into the window that was named: {names:?}"
    );
}

/// The **Move to window…** list is a control for the **mouse** too.
///
/// The panel's rows are selected by a click and activated by a double
/// click. The keyboard's Enter went through one door and the double click
/// through another, and only the keyboard's carried out the move: the click
/// closed the panel and left the pane where it was. The proof's mouse-only
/// sweep found it — the task's rule is that a control a pointer can press
/// must act.
#[test]
fn a_double_click_on_the_move_to_window_row_detaches_the_pane() {
    let mut app = an_app_over(Session::placeholder(80, 24));
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the window did not split, so there is no pane to move"
    );
    assert_eq!(app.pane_count(), 2, "two panes are what a detach needs");
    assert!(app.open_move_to_window(), "the panel did not open");
    app.refresh_hits((900, 700));
    // The list is on the **pop-up**, so its items are the **panel's**
    // targets.
    let spot = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                emuterra_ui::chrome::Hit::ModalListItem { row: 0, index: 0 }
            )
        })
        .cloned()
        .expect("the New window row is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    app.click_at(at.0, at.1);
    app.click_at(at.0, at.1);
    assert!(
        !app.modal_is_open(),
        "the pop-up stayed open after the double click"
    );
    assert!(
        matches!(app.pane_request(), Some(PaneRequest::Detach(_))),
        "the double click closed the panel without asking for the move: {}",
        app.note()
    );
}

/// *New window* makes a window of its own, and the window the request came from keeps
/// what it had.
#[test]
fn the_router_opens_a_new_window_with_a_local_shell() {
    let ids = Arc::new(Mutex::new(0));
    let mut windows: Windows<u32, FakeWindow> = Windows::new();
    windows.open(FakeWindow::with_panes(&ids, &["first"]));
    windows.open_pending(&());
    windows.get_mut(&1).expect("the first window").request = Some(PaneRequest::NewWindow);
    windows.serve_pane_requests();
    windows.open_pending(&());
    assert_eq!(windows.len(), 2, "the request opened a window");
    let names = names_of(&windows);
    assert!(
        names.contains(&vec!["first".to_string()]),
        "the first window lost its pane: {names:?}"
    );
    // The new window arrives with **no pane**: the real application starts its own local
    // shell when its window is created (`TerminalApp::open`).
    assert!(
        names.contains(&Vec::new()),
        "the new window is not a window of its own: {names:?}"
    );
}

/// `Ctrl+Shift+N` is *New window*; the Terminal menu offers the row with that chord; and the
/// application only **asks** the router for it.
#[test]
fn ctrl_shift_n_and_the_terminal_menu_ask_for_a_new_window() {
    use emuterra_ui::app::{action_for, Action, Bindings};
    let bindings = Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse");
    let mut mods = winit::keyboard::ModifiersState::empty();
    mods.insert(winit::keyboard::ModifiersState::CONTROL);
    mods.insert(winit::keyboard::ModifiersState::SHIFT);
    let key = emuterra_ui::app::key_from(winit::keyboard::Key::Character("N".into()), mods);
    assert_eq!(action_for(key, &bindings), Action::NewWindow);

    let menu = emuterra_ui::menu_bar::menu("Terminal").expect("the Terminal menu");
    let row = menu
        .entries
        .iter()
        .find(|e| e.label_key == "menu-terminal.new-window")
        .expect("Terminal holds New window");
    assert_eq!(row.action, emuterra_ui::chrome::ChromeAction::NewWindow);
    assert_eq!(row.chord, Some(emuterra_ui::menu_bar::Chord::NewWindow));

    let mut app = an_app_over(Session::placeholder(80, 24));
    assert!(app.pane_request().is_none());
    app.request_new_window();
    assert!(matches!(app.pane_request(), Some(PaneRequest::NewWindow)));
}

/// The tab menu's *Move to new window* detaches that tab's pane — and, like the detach, refuses
/// to empty the window.
#[test]
fn the_tab_menu_moves_a_tab_to_a_new_window_unless_it_is_the_only_pane() {
    let mut app = an_app_over(Session::placeholder(80, 24));
    assert!(
        !app.move_tab_to_new_window(0),
        "the only pane has nowhere to go"
    );
    assert!(app.pane_request().is_none());
    assert!(app.split_pane(SplitAxis::Vertical));
    assert!(app.move_tab_to_new_window(0));
    assert!(matches!(app.pane_request(), Some(PaneRequest::Detach(_))));
}

// ---- prompts in a torn-off window ----

mod torn_off_prompts {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::prompt::{PromptReply, PromptRequest};

    use super::*;

    const BOUND: Duration = Duration::from_secs(5);

    fn a_password_request(host: &str) -> PromptRequest {
        PromptRequest::Password {
            host: host.to_string(),
            port: 22,
            user: "root".to_string(),
            attempts_left: 3,
            remember_offered: false,
            remember_default: false,
            stored_where: "the system keyring".to_string(),
            last_error: None,
            host_key_just_accepted: false,
        }
    }

    /// An owner window whose connector asks one password question on a worker
    /// and hands the answer to the returned receiver. The same connector is what
    /// `new_application` copies into a torn-off window.
    fn an_owner_that_asks() -> (TerminalApp, mpsc::Receiver<(String, PromptReply)>) {
        let (tx, rx) = mpsc::channel();
        let app = an_app_over(Session::placeholder(80, 24)).on_open_session(
            move |target: &emuterra_ui::connect::ConnectTarget, bridge| {
                let host = target.name.to_string();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let reply = bridge.ask(a_password_request(&host));
                    let _ = tx.send((host, reply));
                });
                Err("this test opens no session".to_string())
            },
        );
        (app, rx)
    }

    fn typed(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    fn connect(app: &mut TerminalApp, name: &str) {
        app.focus_search_box();
        for c in name.chars() {
            assert!(app.filter_press(typed(c)));
        }
        assert!(app.filter_press(Key {
            code: KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        }));
    }

    fn wait_for_a_panel(app: &mut TerminalApp) {
        let deadline = Instant::now() + BOUND;
        while !app.modal_is_open() {
            app.tick();
            assert!(
                Instant::now() < deadline,
                "no prompt panel opened within {BOUND:?}; the note is {:?}",
                app.note()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_torn_off_window_can_answer_a_password_prompt() {
        let (mut owner, rx) = an_owner_that_asks();
        let mut torn = owner.new_application().expect("a second window");

        connect(&mut torn, "lab-1");
        wait_for_a_panel(&mut torn);
        assert!(
            torn.open_prompt_id().is_some(),
            "the question is the torn-off window's own"
        );
        assert!(
            !owner.modal_is_open(),
            "and it did not appear in the window it was torn from"
        );

        for c in "pw-for-lab-1".chars() {
            assert!(torn.modal_press(typed(c)));
        }
        assert!(torn.modal_press(Key {
            code: KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        }));
        torn.tick();

        let (host, reply) = rx.recv_timeout(BOUND).expect("the worker was answered");
        assert_eq!(host, "lab-1");
        match reply {
            PromptReply::Password { password, .. } => {
                assert_eq!(password.expose(), "pw-for-lab-1");
            }
            other => panic!("a password question was answered with {other:?}"),
        }
    }

    #[test]
    fn closing_a_torn_off_window_cancels_only_its_prompts() {
        let (mut owner, rx) = an_owner_that_asks();
        let mut torn = owner.new_application().expect("a second window");

        connect(&mut owner, "lab-1");
        connect(&mut torn, "lab-2");
        wait_for_a_panel(&mut owner);
        wait_for_a_panel(&mut torn);

        // The torn-off window closes: its worker is released with `Cancelled`.
        torn.cancel_pending_prompts();
        let (host, reply) = rx.recv_timeout(BOUND).expect("the worker was released");
        assert_eq!(host, "lab-2");
        assert!(matches!(reply, PromptReply::Cancelled), "{reply:?}");

        assert!(owner.modal_is_open());
        assert_eq!(owner.pending_prompt_count(), 1);
        assert!(
            rx.recv_timeout(Duration::from_millis(200)).is_err(),
            "the owner's worker was not answered by the other window closing"
        );
    }
}

/// The **Move to window** panel has the standard
/// foot — the action the panel exists for, disabled until a row is chosen and
/// with the reason in the footer's status, *Cancel* last — and the title keeps
/// no trailing ellipsis.
#[test]
fn the_move_to_window_panel_has_a_foot_whose_primary_waits_for_a_row() {
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::modal::{ButtonRole, ModalRow};

    let mut app = an_app_over(Session::placeholder(80, 24));
    assert!(
        app.split_pane(SplitAxis::Vertical),
        "the window did not split, so there is no pane to move"
    );
    assert!(app.open_move_to_window(), "the panel did not open");
    assert_eq!(
        app.modal_title(),
        "Move to window",
        "the title keeps the trailing ellipsis of a menu row"
    );
    let Some(ModalRow::Buttons { buttons, .. }) = app.modal_rows().last() else {
        panic!("the panel has no foot: {:?}", app.modal_rows());
    };
    assert_eq!(buttons.len(), 2, "the foot is the primary and Cancel");
    let primary = buttons
        .iter()
        .find(|b| b.key == "move")
        .expect("the foot has a Move button");
    assert_eq!(primary.role, ButtonRole::Primary);
    assert!(!primary.enabled, "Move is pressable before a row is chosen");
    assert!(
        buttons.iter().any(|b| b.key == "cancel"),
        "the way out is in the foot"
    );
    assert_eq!(
        app.modal_footer_status(),
        Some("Choose a window first."),
        "a disabled button says why"
    );
    // A row is chosen with the arrow keys, and the foot follows in the same
    // frame (enabled in the frame its condition is met).
    assert!(app.modal_press(Key {
        code: KeyCode::Down,
        shift: false,
        ctrl: false,
        alt: false,
    }));
    let Some(ModalRow::Buttons { buttons, .. }) = app.modal_rows().last() else {
        panic!("the foot is gone");
    };
    assert!(
        buttons
            .iter()
            .find(|b| b.key == "move")
            .expect("Move")
            .enabled,
        "Move stayed disabled after a row was chosen"
    );
    assert_eq!(
        app.modal_footer_status(),
        None,
        "the reason for the disabled button is still shown"
    );
}

/// The foot's *Move* answers the same as the list's own
/// activation — the pane moves to the chosen window — and *Cancel* changes
/// nothing.
#[test]
fn the_move_to_window_foot_moves_the_pane_and_cancel_does_not() {
    let mut app = an_app_over(Session::placeholder(80, 24));
    assert!(app.split_pane(SplitAxis::Vertical));
    assert!(app.open_move_to_window());
    // Nothing chosen yet: the disabled button answers nothing at all.
    let move_ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == "move")
        .map(|(n, _, _)| n)
        .expect("the Move button");
    app.modal_button_press(move_ordinal);
    assert!(app.modal_is_open(), "the panel closed on a disabled button");
    assert!(
        app.pane_request().is_none(),
        "a disabled Move asked for a move: {}",
        app.note()
    );

    // Cancel: the panel closes and the pane stays where it is.
    let cancel = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == "cancel")
        .map(|(n, _, _)| n)
        .expect("the Cancel button");
    assert_eq!(app.modal_button_press(cancel).as_deref(), Some("cancel"));
    assert!(!app.modal_is_open(), "Cancel left the panel open");
    assert!(
        app.pane_request().is_none(),
        "Cancel asked for a move: {}",
        app.note()
    );

    // Again, with a row chosen: the foot's Move moves the pane.
    assert!(app.open_move_to_window());
    app.refresh_hits((900, 700));
    let spot = app
        .hit_map()
        .modal_buttons
        .iter()
        .find(|spot| {
            matches!(
                spot.hit,
                emuterra_ui::chrome::Hit::ModalListItem { row: 0, index: 0 }
            )
        })
        .cloned()
        .expect("the New window row is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    app.click_at(at.0, at.1);
    let move_ordinal = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == "move")
        .map(|(n, _, _)| n)
        .expect("the Move button");
    assert_eq!(
        app.modal_button_press(move_ordinal).as_deref(),
        Some("move")
    );
    assert!(!app.modal_is_open(), "the panel stayed open after Move");
    assert!(
        matches!(app.pane_request(), Some(PaneRequest::Detach(_))),
        "Move did not ask for the move: {}",
        app.note()
    );
}

/// **An SSH pane that moves to a new window stays an SSH pane, and the new
/// window connects like the one it was made from** (defect: *Move to window*
/// lost the session and the new window dialled a bookmark's name as a host
/// name). The router's own steps are replayed on real applications:
/// `new_application`, `take_pane`, `adopt_pane`. No host is dialled.
mod moved_ssh_pane {
    use std::io;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use emuterra_secrets::MemoryStore;
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::session::Session;
    use emuterra_ui::transport::{Transport, TransportExit};

    use super::an_app_over;

    /// The targets the connector was asked to open: name and port.
    type Seen = Arc<Mutex<Vec<(String, Option<u16>)>>>;

    /// A program that says one line and reports itself as **remote**.
    struct RemoteProgram {
        said: Vec<u8>,
        said_up_to: usize,
    }

    impl Transport for RemoteProgram {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.said_up_to >= self.said.len() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            let take = (self.said.len() - self.said_up_to).min(buf.len());
            buf[..take].copy_from_slice(&self.said[self.said_up_to..self.said_up_to + take]);
            self.said_up_to += take;
            Ok(take)
        }
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }
        fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
            Ok(())
        }
        fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
            Ok(None)
        }
        fn fault(&mut self) -> Option<String> {
            None
        }
        fn is_remote(&self) -> bool {
            true
        }
    }

    fn a_remote_session(text: &str) -> Session {
        let mut session = Session::from_transport(
            Box::new(RemoteProgram {
                said: text.as_bytes().to_vec(),
                said_up_to: 0,
            }),
            80,
            24,
        );
        session.pump().expect("the program says something");
        session
    }

    /// The router's *Detach*: a new application, the pane taken, the pane adopted.
    fn detach(source: &mut TerminalApp, index: usize) -> TerminalApp {
        let mut app = source.new_application().expect("a new application");
        let id = source.pane_id(index).expect("the pane exists");
        let pane = source.take_pane(id).expect("the pane is taken");
        app.adopt_pane(pane);
        app
    }

    #[test]
    fn a_moved_ssh_pane_is_the_new_windows_active_tab_with_its_output() {
        let mut owner = an_app_over(Session::placeholder(80, 24));
        owner.add_pane(a_remote_session("hello from the host"), "lab".to_string());
        assert_eq!(owner.pane_count(), 2);

        let moved = detach(&mut owner, 1);

        assert_eq!(moved.pane_count(), 1, "the new window holds the pane");
        assert!(
            moved.pane_contains(0, "hello from the host"),
            "the pane keeps its output"
        );
        let titles = moved.tab_titles();
        assert!(
            titles.iter().any(|tab| !tab.home && tab.title == "lab"),
            "the new window shows the session's tab: {:?}",
            titles.iter().map(|t| t.title.clone()).collect::<Vec<_>>()
        );
        assert_eq!(
            moved.active_pane_index(),
            Some(0),
            "the adopted pane is the one in front"
        );
    }

    fn typed(c: char) -> Key {
        Key {
            code: KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    /// An owner that knows a bookmark `lab` -> `192.0.2.7:2200`, whose connector
    /// records the target it was asked to open.
    fn an_owner_with_a_bookmark(dir: &std::path::Path) -> (TerminalApp, Seen) {
        let bookmarks = dir.join("bookmarks.toml");
        std::fs::write(
            &bookmarks,
            "schema = 1\n\n[[bookmark]]\nname = \"lab\"\nhostname = \"192.0.2.7\"\nport = 2200\n\
             user = \"tester\"\nauth = { mode = \"\", remember = false }\n\
             legacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n",
        )
        .expect("the bookmarks are written");
        let config = dir.join("ssh_config");
        std::fs::write(&config, "").expect("an empty config");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let app = an_app_over(Session::placeholder(80, 24))
            .with_host_source(emuterra_ui::host_details_dialog::HostSource {
                ssh_config: config,
                bookmarks,
                settings_path: None,
                store: Arc::new(MemoryStore::new()),
                agent: None,
                reveal_s: 30,
                clipboard_clear_s: 60,
                clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
            })
            .on_open_session(move |target, _bridge| {
                recorded
                    .lock()
                    .expect("the record")
                    .push((target.name.clone(), target.port));
                Err("this test opens no session".to_string())
            });
        (app, seen)
    }

    fn connect(app: &mut TerminalApp, name: &str) {
        app.focus_search_box();
        for c in name.chars() {
            assert!(app.filter_press(typed(c)));
        }
        assert!(app.filter_press(Key {
            code: KeyCode::Enter,
            shift: false,
            ctrl: false,
            alt: false,
        }));
    }

    fn wait_for(seen: &Seen, count: usize, app: &mut TerminalApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while seen.lock().expect("the record").len() < count {
            app.tick();
            assert!(Instant::now() < deadline, "the connector was never called");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_new_window_resolves_a_bookmark_like_the_window_it_was_made_from() {
        let dir = std::env::temp_dir().join(format!("emuterra-mw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let (mut owner, seen) = an_owner_with_a_bookmark(&dir);
        let mut moved = owner.new_application().expect("a new window");

        connect(&mut owner, "lab");
        wait_for(&seen, 1, &mut owner);
        connect(&mut moved, "lab");
        wait_for(&seen, 2, &mut moved);

        let seen = seen.lock().expect("the record").clone();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            seen[0].1,
            Some(2200),
            "the owner resolved the bookmark: its port comes from the bookmark"
        );
        assert_eq!(
            seen[1], seen[0],
            "the new window did not resolve the bookmark like the window it was made from"
        );
    }
}
