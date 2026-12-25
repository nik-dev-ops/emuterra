//! One event loop, many windows.
//!
//! ## What these tests hold down
//!
//! The window is **not** the handler any more: `windows.rs` is, and it routes
//! every event to the window whose id the event carries. The three rules the
//! router obeys are the three tests:
//!
//! * `an_event_for_an_other_window_does_not_reach_this_one` — a keystroke
//!   that belongs to the second window must not reach the first one's shell;
//! * `closing_one_of_two_windows_keeps_the_other` — a window that closes
//!   leaves the rest of the process running;
//! * `closing_the_last_window_quits` — the last window's close ends the
//!   program.
//!
//! ## Why the tests use a **fake** and not a window
//!
//! Because winit's `WindowId` cannot be built by a test — every
//! `WindowId::dummy()` is the same id — and a router keyed by it could only
//! be checked with a display server, which this environment has none of. So
//! the router is written over a **key** and an **application**, and these
//! tests use another instantiation of the **same** functions with a recording
//! fake in place of the window. The window's own router is
//! `Windows<WindowId, TerminalApp>` — the same code with the platform's key
//! and the window's application — and the last test drives **that** type.

use std::time::Instant;

use emuterra_ui::dialog_link::{DialogInput, DialogRequest, DialogView};
use emuterra_ui::windows::{Route, Routed, RoutedOutcome, Windows};

/// The "running loop" of a fake window.
///
/// A real window may only be created from a **running** loop's
/// `ActiveEventLoop`, and that cannot be built without a display server — so
/// the fake's loop is a value of its own.
#[derive(Debug, Clone, Copy)]
struct FakeLoop;

/// A window that records what it was given.
#[derive(Debug, Default)]
struct Recorder {
    /// The id this window has.
    id: u32,
    /// The events this window was given, in order.
    events: Vec<String>,
    /// The event that makes this window ask to close.
    close_on: Option<String>,
    /// Whether this window asks the program to quit.
    quit: bool,
    /// Whether this window asks to close when the router looks.
    ask_to_close: bool,
    /// How many times [`Routed::save_geometry`] was called.
    saves: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Whether this window is a dialog window (a view of a panel).
    dialog: bool,
    /// How many times [`Routed::write_layout`] was called.
    layouts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// What the owner window asks of the router about its dialog.
    requests: Vec<DialogRequest>,
    /// What this dialog window sends back to its owner, until the router takes it.
    inputs_out: Vec<DialogInput>,
    /// The snapshot this dialog window shows.
    view: Option<DialogView>,
    /// How many snapshots this dialog window was given after its first.
    updates: usize,
    /// Set when this dialog could not get a window.
    fail_open: bool,
    /// How many times the owner was told its dialog could not open.
    dialog_failures: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// What happened, across windows, in order.
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    /// Set when the window's application is dropped.
    dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.log
            .lock()
            .expect("the log")
            .push(format!("drop {}", self.id));
        self.dropped
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Recorder {
    /// A window with this id.
    fn with_id(id: u32) -> Self {
        let mut recorder = Recorder::default();
        recorder.id = id;
        recorder
    }

    /// A **dialog** window with this id.
    fn dialog_with_id(id: u32) -> Self {
        let mut recorder = Recorder::with_id(id);
        recorder.dialog = true;
        recorder
    }
}

impl Routed<u32> for Recorder {
    type Event = String;
    type Loop = FakeLoop;
    /// The pane a detach moves — this fake holds none.
    type Pane = String;

    fn set_wakeup(&mut self, _wakeup: winit::event_loop::EventLoopProxy<()>) {}

    fn open_window(&mut self, _event_loop: &FakeLoop) -> Option<u32> {
        if self.fail_open {
            return None;
        }
        Some(self.id)
    }

    fn on_event(&mut self, event: String) -> RoutedOutcome {
        self.events.push(event.clone());
        if self.quit {
            return RoutedOutcome::Quit;
        }
        if self.close_on.as_deref() == Some(event.as_str()) {
            return RoutedOutcome::Close;
        }
        RoutedOutcome::Stay
    }

    fn on_about_to_wait(&mut self) -> Option<Instant> {
        Some(Instant::now())
    }

    fn on_user_event(&mut self) {}

    // The **panes**: this fake holds none and asks for no move, so the
    // router's own half is proved in `tests/detach.rs`, where a fake that
    // **does** hold panes lives.
    fn take_pane(&mut self, _id: emuterra_ui::pane_tree::PaneId) -> Option<Self::Pane> {
        None
    }

    fn adopt_pane(&mut self, _pane: Self::Pane) {}

    fn pane_request(&mut self) -> Option<emuterra_ui::windows::PaneRequest<u32>> {
        None
    }

    fn new_application(&mut self) -> Option<Self> {
        None
    }

    fn wants_to_close(&mut self) -> bool {
        self.ask_to_close
    }

    fn save_geometry(&mut self) {
        self.saves.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn is_dialog(&self) -> bool {
        self.dialog
    }

    fn take_dialog_requests(&mut self) -> Vec<DialogRequest> {
        std::mem::take(&mut self.requests)
    }

    fn new_dialog(&mut self, view: DialogView) -> Option<Self> {
        let mut dialog = Recorder::dialog_with_id(self.id + 100);
        dialog.view = Some(view);
        dialog.log = self.log.clone();
        dialog.fail_open = self.fail_open;
        Some(dialog)
    }

    fn update_dialog(&mut self, view: DialogView) {
        self.view = Some(view);
        self.updates += 1;
    }

    fn take_dialog_inputs(&mut self) -> Vec<DialogInput> {
        std::mem::take(&mut self.inputs_out)
    }

    fn apply_dialog_input(&mut self, input: DialogInput) -> RoutedOutcome {
        self.log
            .lock()
            .expect("the log")
            .push(format!("apply {} {:?}", self.id, input));
        RoutedOutcome::Stay
    }

    fn dialog_failed(&mut self) {
        self.dialog_failures
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn write_layout(&mut self) {
        self.layouts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Two windows, opened.
fn two_windows() -> Windows<u32, Recorder> {
    let mut windows = Windows::new();
    windows.open(Recorder::with_id(1));
    windows.open(Recorder::with_id(2));
    windows.open_pending(&FakeLoop);
    windows
}

/// One window, opened.
fn one_window() -> Windows<u32, Recorder> {
    let mut windows = Windows::new();
    windows.open(Recorder::with_id(1));
    windows.open_pending(&FakeLoop);
    windows
}

/// One terminal window (id 1) and one dialog window (id 2), opened.
fn a_terminal_and_a_dialog() -> Windows<u32, Recorder> {
    let mut windows = Windows::new();
    windows.open(Recorder::with_id(1));
    windows.open(Recorder::dialog_with_id(2));
    windows.open_pending(&FakeLoop);
    windows
}

/// An event for one window does not reach the other.
///
/// The mutation — **route every event to the first app** —
/// makes this test red: the first window's recording then holds the event
/// that was addressed to the second.
#[test]
fn an_event_for_an_other_window_does_not_reach_this_one() {
    let mut windows = two_windows();

    // **One event for each window**, and not one for the first: a router that
    // gave every event to the same window would pass a test that only ever
    // addressed the second one.
    let route = windows.route(&1, "the first window's keystroke".to_string());
    assert_eq!(
        route,
        Route::Delivered,
        "the window that owns the event got it"
    );
    let route = windows.route(&2, "the second window's keystroke".to_string());
    assert_eq!(
        route,
        Route::Delivered,
        "the window that owns the event got it"
    );

    assert_eq!(
        windows.get(&1).expect("the first window").events,
        vec!["the first window's keystroke".to_string()],
        "the first window was given an event that was not its own"
    );
    assert_eq!(
        windows.get(&2).expect("the second window").events,
        vec!["the second window's keystroke".to_string()],
        "the second window was given an event that was not its own"
    );
}

/// An event for a window that does not exist is dropped.
///
/// The router does not guess which window meant it: an event that belongs to
/// no window is **lost**, and losing it is better than giving it to a window
/// that never asked for it.
#[test]
fn an_event_for_a_window_that_does_not_exist_is_dropped() {
    let mut windows = two_windows();

    let route = windows.route(&99, "an event for nobody".to_string());

    assert_eq!(route, Route::Dropped);
    assert!(
        windows.get(&1).expect("the first window").events.is_empty(),
        "the event reached a window that never asked for it"
    );
    assert!(
        windows
            .get(&2)
            .expect("the second window")
            .events
            .is_empty(),
        "the event reached a window that never asked for it"
    );
}

/// Closing one of two windows keeps the other.
#[test]
fn closing_one_of_two_windows_keeps_the_other() {
    let mut windows = two_windows();

    let finished = windows.close(&1);

    assert!(
        !finished,
        "one window is still open, so the program is not finished"
    );
    assert_eq!(windows.len(), 1, "the closed window is gone");
    assert!(
        windows.get(&2).is_some(),
        "the window that was not closed is still there"
    );
}

/// A closed window's application is **released** at once (CODE-A-6): the router
/// used to keep every closed application, workers and all, until the loop ended.
#[test]
fn a_closed_window_is_released_not_retained() {
    let mut windows = two_windows();
    let dropped = std::sync::Arc::clone(&windows.get(&1).expect("window 1").dropped);

    windows.close(&1);

    assert!(
        dropped.load(std::sync::atomic::Ordering::SeqCst),
        "the closed window's application was kept alive by the router"
    );
}

/// Closing the last window quits.
#[test]
fn closing_the_last_window_quits() {
    let mut windows = one_window();

    let finished = windows.close(&1);

    assert!(finished, "no window is left, so the program is finished");
    assert!(windows.is_empty());
}

/// A window that asks to close leaves the router.
///
/// The window's own answer is what the router obeys: the window says "I am
/// finished" and the router takes it away.
#[test]
fn a_window_that_asks_to_close_leaves_the_router() {
    let mut windows = two_windows();
    windows.get_mut(&1).expect("the first window").close_on = Some("close me".to_string());

    let route = windows.route(&1, "close me".to_string());

    assert_eq!(route, Route::Closed);
    assert_eq!(windows.len(), 1, "the window that asked to close is gone");
    assert!(
        windows.get(&2).is_some(),
        "the other window is untouched by the first one's close"
    );
}

/// A window that asks to close saves its geometry before it leaves (F9).
///
/// The mutation — moving `save_geometry` out of the asked branch — makes the
/// second half red (a window that did **not** ask would write a file), and
/// deleting the call makes the first half red.
#[test]
fn a_window_that_asks_to_close_saves_its_geometry_first() {
    let mut windows = one_window();
    let saves = windows.get(&1).expect("the window").saves.clone();
    windows.get_mut(&1).expect("the window").ask_to_close = true;

    assert!(
        windows.close_asked_windows(),
        "the only window closed, so the program is finished"
    );
    assert_eq!(
        saves.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the window that asked to close was not asked to save its geometry"
    );

    // A window that did **not** ask is left alone **and** is not asked to
    // save: closing on a later loop is not the same fact as closing now.
    let mut windows = one_window();
    let saves = windows.get(&1).expect("the window").saves.clone();
    assert!(!windows.close_asked_windows(), "no window asked to close");
    assert_eq!(
        saves.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a window that did not ask to close was asked to save"
    );
}

/// The window's **own** router drops an event for a window that does not
/// exist.
///
/// This is the **real** instantiation — `Windows<WindowId, TerminalApp>` —
/// and not a fake: the rule ("events for an unknown id are
/// dropped") is a rule of the shipped router.
#[test]
fn the_windows_own_router_drops_an_event_for_an_unknown_window() {
    let mut router: Windows<winit::window::WindowId, emuterra_ui::app::TerminalApp> =
        Windows::new();

    let route = router.route(
        &winit::window::WindowId::dummy(),
        winit::event::WindowEvent::Focused(true),
    );

    assert_eq!(route, Route::Dropped);
    assert!(router.is_empty());
}

/// The last **terminal** window's close ends the program although a
/// dialog window is still open.
#[test]
fn closing_the_last_terminal_quits_even_with_a_dialog_open() {
    let mut windows = a_terminal_and_a_dialog();

    let finished = windows.close(&1);

    assert!(
        finished,
        "only a dialog is left, so the program must be finished"
    );

    // And through the asked-to-close door.
    let mut windows = a_terminal_and_a_dialog();
    windows.get_mut(&1).expect("the terminal").ask_to_close = true;
    assert!(
        windows.close_asked_windows(),
        "the terminal asked to close; the dialog must not keep the loop alive"
    );
}

/// A dialog never keeps the process alive, and closing a dialog alone
/// leaves the terminal running.
#[test]
fn a_dialog_never_keeps_the_process_alive() {
    let mut windows: Windows<u32, Recorder> = Windows::new();
    windows.open(Recorder::dialog_with_id(2));
    windows.open_pending(&FakeLoop);
    assert!(
        windows.is_empty(),
        "a router holding only a dialog has no window that keeps the program alive"
    );

    let mut windows = a_terminal_and_a_dialog();
    assert!(!windows.is_empty(), "a terminal window is open");
    let finished = windows.close(&2);
    assert!(!finished, "closing a dialog does not end the program");
    assert!(windows.get(&1).is_some());
}

/// Only terminal windows write a layout file.
#[test]
fn write_layouts_skips_dialogs() {
    let mut windows = a_terminal_and_a_dialog();
    let terminal = windows.get(&1).expect("terminal").layouts.clone();
    let dialog = windows.get(&2).expect("dialog").layouts.clone();

    windows.write_layouts();

    assert_eq!(terminal.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        dialog.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a dialog window was asked to write a layout"
    );
}

/// A snapshot for a fake dialog.
fn a_view(title: &str) -> DialogView {
    let modal = emuterra_ui::modal::Modal::new(
        title,
        vec![emuterra_ui::modal::ModalRow::Text("Delete lab-1?".into())],
    );
    DialogView {
        kind: modal.kind(),
        title: title.to_string(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    }
}

/// An `Open` creates one dialog window, owned by the asking window.
#[test]
fn open_request_creates_one_owned_dialog() {
    let mut windows = one_window();
    windows
        .get_mut(&1)
        .expect("the owner")
        .requests
        .push(DialogRequest::Open(a_view("Delete host")));

    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);

    assert_eq!(windows.len(), 2, "the owner and one dialog");
    assert_eq!(
        windows.dialog_of(&1),
        Some(101),
        "the dialog is the owner's"
    );
    let dialog = windows.get(&101).expect("the dialog window");
    assert!(dialog.dialog);
    assert_eq!(dialog.view.as_ref().expect("a view").title, "Delete host");

    // Nothing asked again: nothing new.
    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);
    assert_eq!(windows.len(), 2);
}

/// What the dialog sends reaches its owner, in order.
#[test]
fn inputs_reach_the_owner_in_order() {
    let mut windows = a_terminal_with_its_dialog();
    let key = |c| {
        DialogInput::Key(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        })
    };
    windows.get_mut(&101).expect("the dialog").inputs_out = vec![
        key('a'),
        DialogInput::Text("b".into()),
        DialogInput::Scroll(1.0),
    ];
    windows
        .get(&1)
        .expect("owner")
        .log
        .lock()
        .expect("log")
        .clear();

    windows.serve_dialogs();

    let log = windows
        .get(&1)
        .expect("owner")
        .log
        .lock()
        .expect("log")
        .clone();
    assert_eq!(log.len(), 3, "three inputs: {log:?}");
    assert!(log[0].starts_with("apply 1 Key"), "{log:?}");
    assert!(log[1].starts_with("apply 1 Text"), "{log:?}");
    assert!(log[2].starts_with("apply 1 Scroll"), "{log:?}");
    assert!(
        windows.get(&101).expect("dialog").inputs_out.is_empty(),
        "the dialog's inputs were taken"
    );
}

/// Closing the owner answers `Cancelled` to its panel, then closes the
/// dialog window, then the owner.
#[test]
fn owner_close_closes_its_dialog_first() {
    let mut windows = a_terminal_with_its_dialog();
    let log = windows.get(&1).expect("owner").log.clone();
    log.lock().expect("log").clear();

    windows.close(&1);

    assert_eq!(
        *log.lock().expect("log"),
        vec![
            "apply 1 CloseRequested".to_string(),
            "drop 101".to_string(),
            "drop 1".to_string()
        ],
        "the panel is cancelled, the dialog goes, then the owner"
    );
    assert!(windows.is_empty());
    assert_eq!(windows.dialog_of(&1), None);
}

/// A second `Open` shows its panel in the same dialog window.
#[test]
fn second_open_updates_the_existing_dialog() {
    let mut windows = a_terminal_with_its_dialog();
    windows
        .get_mut(&1)
        .expect("owner")
        .requests
        .push(DialogRequest::Open(a_view("Rename host")));

    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);

    assert_eq!(windows.len(), 2, "still one dialog window");
    let dialog = windows.get(&101).expect("dialog");
    assert_eq!(dialog.updates, 1);
    assert_eq!(dialog.view.as_ref().expect("view").title, "Rename host");

    // An Update does the same, and two Opens before the window exists are one.
    windows
        .get_mut(&1)
        .expect("owner")
        .requests
        .push(DialogRequest::Update(a_view("Rename host 2")));
    windows.serve_dialogs();
    assert_eq!(windows.get(&101).expect("dialog").updates, 2);

    let mut windows = one_window();
    windows.get_mut(&1).expect("owner").requests = vec![
        DialogRequest::Open(a_view("first")),
        DialogRequest::Open(a_view("second")),
    ];
    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);
    assert_eq!(
        windows.len(),
        2,
        "two Opens before the window exists: one window"
    );
    assert_eq!(
        windows
            .get(&101)
            .expect("dialog")
            .view
            .as_ref()
            .expect("view")
            .title,
        "second"
    );
}

#[test]
fn a_close_request_closes_the_dialog_window() {
    let mut windows = a_terminal_with_its_dialog();
    windows
        .get_mut(&1)
        .expect("owner")
        .requests
        .push(DialogRequest::Close);

    windows.serve_dialogs();

    assert_eq!(windows.len(), 1);
    assert!(windows.get(&1).is_some());
    assert_eq!(windows.dialog_of(&1), None);
}

/// A dialog that cannot get a window tells its owner, which falls back
/// to the in-window sheet; an input from a window that is gone is dropped.
#[test]
fn a_dialog_that_cannot_open_tells_its_owner() {
    let mut windows = one_window();
    {
        let owner = windows.get_mut(&1).expect("owner");
        owner.fail_open = true;
        owner
            .requests
            .push(DialogRequest::Open(a_view("Delete host")));
    }
    let failures = windows.get(&1).expect("owner").dialog_failures.clone();

    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);

    assert_eq!(windows.len(), 1, "no dialog window exists");
    assert_eq!(failures.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(windows.dialog_of(&1), None);
}

/// One terminal (id 1) with its dialog (id 101), opened.
fn a_terminal_with_its_dialog() -> Windows<u32, Recorder> {
    let mut windows = one_window();
    windows
        .get_mut(&1)
        .expect("owner")
        .requests
        .push(DialogRequest::Open(a_view("Delete host")));
    windows.serve_dialogs();
    windows.open_pending(&FakeLoop);
    assert_eq!(windows.dialog_of(&1), Some(101));
    windows
}
