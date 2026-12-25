//! One event loop, many windows.
//!
//! ## What this is
//!
//! winit allows **one** event loop per process, and a live SSH session cannot
//! cross a process boundary — so "detach a pane into a new window" means a
//! **second window of the same process**. This module is the **router**: it
//! holds the windows the process has and gives every event to the window it
//! belongs to.
//!
//! The window is not itself the handler: were `TerminalApp` to implement
//! `winit::application::ApplicationHandler` itself, so there was exactly one
//! window and exactly one application. Now `TerminalApp` is the **window's
//! application** and this module is the **handler**.
//!
//! ## Why the router is written over a key and an application
//!
//! Because the routing **is** the claim, and a claim needs a test. winit's
//! `WindowId` cannot be built by a test — every `WindowId::dummy()` is the
//! same id — so a router keyed by `WindowId` could only be checked with a
//! display server, and this environment has none. So the router is written
//! over a **key** (`K`) and an **application** (`A`), and the window's own
//! router is the instantiation `Windows<WindowId, TerminalApp>`: the same
//! code, with the key the platform hands out and the application the window
//! owns. A test uses another instantiation and the **same** functions.
//!
//! ## The three rules
//!
//! * an event for a window that does not exist is **dropped**;
//! * an event for a window that does exist goes to **that** window and to no
//!   other;
//! * a window that asks to close **leaves**, and the **last** window's close
//!   ends the program.
//!
//! With one window these three rules are what the window did on its own, so
//! **nothing changes** for a person who never detaches a pane.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Instant;

use winit::event_loop::EventLoopProxy;

/// What a window's application says about the event it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoutedOutcome {
    /// The window stays and wants more.
    Stay,
    /// The window is finished: it may be closed.
    Close,
    /// The program is finished: the whole loop ends.
    Quit,
}

/// What the router did with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The event reached the window that owns it.
    Delivered,
    /// No window has that id: the event was **dropped**.
    Dropped,
    /// The window asked to close, and was closed.
    Closed,
    /// The window asked the program to quit.
    Quit,
}

/// What a window asks the process to do with one of its panes.
///
/// ## Why the window **asks** and does not do it
///
/// Because a pane that leaves one window and arrives in another is a **move
/// between two windows of one process**, and the process is the router: it
/// holds the windows, it knows their ids, and it is the only thing that may
/// create a window (a window may only be created from a **running** loop).
///
/// So the window records the request and the router carries it out — the same
/// arrangement as the layout file's debounced write, and for the same reason:
/// the window cannot do the thing alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneRequest<K> {
    /// The pane goes into a **new** window of this process.
    Detach(crate::pane_tree::PaneId),
    /// The pane goes into the window with this key, as a **new tab** there.
    MoveTo(crate::pane_tree::PaneId, K),
    /// A **new window** of this process with a fresh local shell in it (*Terminal → New
    /// window*, `emt open --new-window`).
    NewWindow,
}

/// What the router needs from the application of a window.
///
/// The trait is the **seam** between the router and the window: the router
/// knows which window an event belongs to, and the application knows what the
/// event means. Neither knows the other's business.
pub trait Routed<K>: Sized {
    /// The event the router forwards to a window.
    type Event;
    /// The running loop — which only a real window can be built from.
    type Loop;
    /// The **pane** a detach moves — the session, the scrollback and the grid
    /// that go with it.
    type Pane;

    /// The **wake-up** the window uses to be woken from another thread.
    fn set_wakeup(&mut self, wakeup: EventLoopProxy<()>);

    /// Create the window and answer the id it has.
    fn open_window(&mut self, event_loop: &Self::Loop) -> Option<K>;

    /// One event that belongs to this window.
    fn on_event(&mut self, event: Self::Event) -> RoutedOutcome;

    /// The window's tick — and the **deadline** the loop should sleep until.
    ///
    /// The deadline is the window's own answer and not the loop's: with several
    /// windows the router takes the **earliest** of them, because a window that
    /// blinks its caret must not wait for another window's frame cap.
    ///
    /// **`None` means "this window needs no wake-up"** — and the router turns it
    /// into `ControlFlow::Wait`. A window with nothing to poll (no session, no
    /// worker) and nothing to draw has no deadline at all, and a loop that
    /// sleeps until a *time* instead of until an *event* is the idle window's
    /// whole overshoot.
    fn on_about_to_wait(&mut self) -> Option<Instant>;

    /// The window's own wake-up.
    fn on_user_event(&mut self);

    /// Take the pane out of this window — the **session moves with it**.
    ///
    /// `None` when this window does not hold the pane: a pane that is not
    /// here cannot be taken out of here.
    fn take_pane(&mut self, id: crate::pane_tree::PaneId) -> Option<Self::Pane>;

    /// Take the pane **into** this window, as a new tab.
    fn adopt_pane(&mut self, pane: Self::Pane);

    /// The window's request about a pane, **taken**.
    ///
    /// Taken and not read, because a request that is read twice would move the
    /// same pane twice.
    fn pane_request(&mut self) -> Option<PaneRequest<K>>;

    /// A **new** application for a new window of this process.
    ///
    /// `None` when this application cannot make one — a window that cannot
    /// open a second window says so rather than pretending.
    fn new_application(&mut self) -> Option<Self>;

    /// Whether the window has asked to **close**.
    ///
    /// The window's own way of asking is the menu's *Quit*, the cross on the
    /// last tab — and the socket's `Quit` command, which is the only one of
    /// the three that arrives when **no key was pressed**.
    ///
    /// The default is `false`, so a window that cannot be asked to close says
    /// so by not answering.
    fn wants_to_close(&mut self) -> bool {
        false
    }

    /// Save the window's own geometry, if it has one to save.
    ///
    /// The default writes nothing: a window that has no geometry — a fake in a
    /// router test, an application that never opened a window — is not asked
    /// to invent one.
    ///
    /// The **path is not a parameter**, because the router's generic half
    /// teaches nothing about where a window's geometry lives. The concrete
    /// implementation (`TerminalApp`'s, in this file) resolves the path the
    /// router holds and calls the application's own saving door.
    fn save_geometry(&mut self) {}

    /// Whether this window is a **dialog window** (a view of a panel owned by a
    /// terminal window), not a terminal window.
    ///
    /// A dialog never keeps the process alive and has no layout of its own: the
    /// router's "last window closes, the program ends" and `write_layouts`
    /// count terminal windows only. The default is `false`.
    fn is_dialog(&self) -> bool {
        false
    }

    /// The dialog requests this (terminal) window has for the router,
    /// **taken**.
    fn take_dialog_requests(&mut self) -> Vec<crate::dialog_link::DialogRequest> {
        Vec::new()
    }

    /// A new dialog window for this window's panel, or `None` when this
    /// application cannot make one. The router opens it from a running loop.
    fn new_dialog(&mut self, _view: crate::dialog_link::DialogView) -> Option<Self> {
        None
    }

    /// (On a dialog window.) Show this snapshot of the panel.
    fn update_dialog(&mut self, _view: crate::dialog_link::DialogView) {}

    /// (On a dialog window.) What the person did in it, **taken**.
    fn take_dialog_inputs(&mut self) -> Vec<crate::dialog_link::DialogInput> {
        Vec::new()
    }

    /// One input from its dialog window; the outcome says whether the
    /// answer ended this window.
    fn apply_dialog_input(&mut self, _input: crate::dialog_link::DialogInput) -> RoutedOutcome {
        RoutedOutcome::Stay
    }

    /// Its dialog window could not be created: show the panel in the window
    /// instead.
    fn dialog_failed(&mut self) {}

    /// Write the window's layout file (the router asks every **terminal**
    /// window, once, when the loop has ended). The default writes nothing.
    fn write_layout(&mut self) {}
}

/// The windows of the process, and the router that feeds them their events.
pub struct Windows<K, A> {
    /// The windows that are open, by their id.
    apps: HashMap<K, A>,
    /// The applications that are waiting for a window, and the terminal window
    /// that owns each one when it is a dialog.
    pending: Vec<(Option<K>, A)>,
    /// The dialog window each terminal window has open, by the key.
    dialogs: HashMap<K, K>,
    /// The loop's wake-up, given to every window that is opened.
    wakeup: Option<EventLoopProxy<()>>,
}

impl<K, A> Default for Windows<K, A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, A> Windows<K, A> {
    /// A router with no windows.
    pub fn new() -> Self {
        Windows {
            apps: HashMap::new(),
            pending: Vec::new(),
            dialogs: HashMap::new(),
            wakeup: None,
        }
    }

    /// Register an application for a window.
    ///
    /// The window itself is created when the loop is running — a window may
    /// only be created from a **running** loop's `ActiveEventLoop` — so the
    /// application waits here until the router opens it.
    pub fn open(&mut self, app: A) {
        self.pending.push((None, app));
    }

    /// How many windows are open.
    pub fn len(&self) -> usize {
        self.apps.len()
    }

    /// The ids of the open windows.
    pub fn ids(&self) -> impl Iterator<Item = &K> {
        self.apps.keys()
    }

    /// The loop's wake-up, given to every window that is opened.
    pub fn set_wakeup(&mut self, wakeup: EventLoopProxy<()>) {
        self.wakeup = Some(wakeup);
    }
}

impl<K, A> Windows<K, A>
where
    K: Eq + Hash + Copy,
    A: Routed<K>,
{
    /// Whether **no window that keeps the program alive** is open.
    ///
    /// Dialog windows do not count: a dialog is a view of a panel its terminal
    /// window owns, and the program is finished when the last *terminal*
    /// window is.
    pub fn is_empty(&self) -> bool {
        self.apps.values().all(|app| app.is_dialog())
    }

    /// The window with this id.
    pub fn get(&self, id: &K) -> Option<&A> {
        self.apps.get(id)
    }

    /// The window with this id, mutably.
    pub fn get_mut(&mut self, id: &K) -> Option<&mut A> {
        self.apps.get_mut(id)
    }

    /// Close the window with this id — and whether the **program** is finished.
    /// The last window's close ends the program, which is why the answer is
    /// returned rather than only acted upon: the caller is the one that owns
    /// the loop, and the loop is what has to be ended.
    pub fn close(&mut self, id: &K) -> bool {
        self.remove_window(id);
        self.is_empty()
    }

    /// The dialog window of this terminal window, if it has one open.
    pub fn dialog_of(&self, owner: &K) -> Option<K> {
        self.dialogs.get(owner).copied()
    }

    /// Take a window out of the router, **dialog first**: a terminal window
    /// that closes first answers its open panel `Cancelled` (the same path
    /// the dialog's own close takes), then its dialog window is destroyed,
    /// then the window itself. A dialog that is removed forgets its owner's
    /// link.
    fn remove_window(&mut self, id: &K) {
        // A dialog window that goes by itself (not through its owner's `Close`)
        // leaves its owner's panel unanswered: cancel it.
        if let Some(owner) = self
            .dialogs
            .iter()
            .find(|(_, dialog)| *dialog == id)
            .map(|(owner, _)| *owner)
        {
            self.dialogs.remove(&owner);
            if let Some(app) = self.apps.get_mut(&owner) {
                app.apply_dialog_input(crate::dialog_link::DialogInput::CloseRequested);
            }
        }
        if let Some(dialog) = self.dialogs.remove(id) {
            if let Some(owner) = self.apps.get_mut(id) {
                owner.apply_dialog_input(crate::dialog_link::DialogInput::CloseRequested);
            }
            drop(self.apps.remove(&dialog));
        }
        self.dialogs.retain(|_, dialog| dialog != id);
        self.pending.retain(|(owner, _)| owner.as_ref() != Some(id));
        drop(self.apps.remove(id));
    }

    /// Move the dialog requests and inputs between the windows, and say whether
    /// an input ended the **program**.
    ///
    /// Each terminal window's requests are served first (`Open` creates a
    /// dialog window that waits for the loop, or shows the panel in the one
    /// that exists; `Update` shows a new snapshot; `Close` destroys the dialog
    /// window), then each dialog's inputs go to its owner, in order. A dialog
    /// whose owner is gone is closed, and an input for a window that is gone is
    /// dropped.
    pub fn serve_dialogs(&mut self) -> bool {
        use crate::dialog_link::DialogRequest;
        let mut requests: Vec<(K, DialogRequest)> = Vec::new();
        for (key, app) in self.apps.iter_mut().filter(|(_, app)| !app.is_dialog()) {
            for request in app.take_dialog_requests() {
                requests.push((*key, request));
            }
        }
        for (owner, request) in requests {
            let live = self.dialogs.get(&owner).copied();
            match request {
                DialogRequest::Open(view) | DialogRequest::Update(view) => {
                    if let Some(dialog) = live.and_then(|id| self.apps.get_mut(&id)) {
                        dialog.update_dialog(view);
                    } else if let Some((_, dialog)) = self
                        .pending
                        .iter_mut()
                        .find(|(pending_owner, _)| pending_owner.as_ref() == Some(&owner))
                    {
                        dialog.update_dialog(view);
                    } else if let Some(dialog) = self
                        .apps
                        .get_mut(&owner)
                        .and_then(|app| app.new_dialog(view))
                    {
                        self.pending.push((Some(owner), dialog));
                    }
                }
                DialogRequest::Close => {
                    if let Some(dialog) = self.dialogs.remove(&owner) {
                        drop(self.apps.remove(&dialog));
                    }
                    self.pending
                        .retain(|(pending_owner, _)| pending_owner.as_ref() != Some(&owner));
                }
            }
        }

        // A dialog whose owner is gone is closed.
        let orphans: Vec<K> = self
            .dialogs
            .iter()
            .filter(|(owner, _)| !self.apps.contains_key(owner))
            .map(|(_, dialog)| *dialog)
            .collect();
        for dialog in orphans {
            self.dialogs.retain(|_, id| *id != dialog);
            drop(self.apps.remove(&dialog));
        }

        let mut quit = false;
        let live: Vec<(K, K)> = self.dialogs.iter().map(|(o, d)| (*o, *d)).collect();
        for (owner, dialog) in live {
            let inputs = match self.apps.get_mut(&dialog) {
                Some(app) => app.take_dialog_inputs(),
                None => continue,
            };
            for input in inputs {
                let Some(app) = self.apps.get_mut(&owner) else {
                    break;
                };
                match app.apply_dialog_input(input) {
                    RoutedOutcome::Stay => {}
                    RoutedOutcome::Close => {
                        self.remove_window(&owner);
                        break;
                    }
                    RoutedOutcome::Quit => {
                        self.remove_window(&owner);
                        quit = true;
                        break;
                    }
                }
            }
        }
        quit
    }

    /// Open every application that is waiting for a window.
    ///
    /// An application whose window could not be created is **dropped**: there
    /// is nothing to show and nothing to retry.
    pub fn open_pending(&mut self, event_loop: &A::Loop) {
        for (owner, mut app) in std::mem::take(&mut self.pending) {
            if let Some(wakeup) = self.wakeup.clone() {
                app.set_wakeup(wakeup);
            }
            match (app.open_window(event_loop), owner) {
                (Some(id), owner) => {
                    self.apps.insert(id, app);
                    if let Some(owner) = owner {
                        self.dialogs.insert(owner, id);
                    }
                }
                // A dialog that could not get a window: the owner shows the
                // panel in its own window instead.
                (None, Some(owner)) => {
                    if let Some(owner) = self.apps.get_mut(&owner) {
                        owner.dialog_failed();
                    }
                }
                (None, None) => {}
            }
        }
    }

    /// Route an event to the window that owns it.
    ///
    /// An event for a window that does not exist is **dropped**: the router
    /// does not guess which window meant it.
    pub fn route(&mut self, id: &K, event: A::Event) -> Route {
        let Some(app) = self.apps.get_mut(id) else {
            return Route::Dropped;
        };
        let outcome = app.on_event(event);
        match outcome {
            RoutedOutcome::Stay => Route::Delivered,
            RoutedOutcome::Close => {
                // Released here: the app wrote its final layout in `close_window`
                // (and is frozen after it), and what it still owned was stopped
                // by its shutdown. Its dialog window goes first.
                self.remove_window(id);
                Route::Closed
            }
            RoutedOutcome::Quit => {
                self.remove_window(id);
                Route::Quit
            }
        }
    }

    /// Every window's tick — and the **earliest** deadline between them.
    ///
    /// The earliest, because the loop may only sleep until the first window
    /// that has something to do: a window that blinks its caret must not wait
    /// for another window's frame cap.
    ///
    /// **`None` only when no window has a deadline at all**: a window that needs
    /// no wake-up does not speak for the others, so the ones that do have a
    /// deadline are still asked for.
    pub fn tick(&mut self) -> Option<Instant> {
        self.apps
            .values_mut()
            .filter_map(|app| app.on_about_to_wait())
            .min()
    }

    /// Close the windows that **asked** to close, and say whether the program
    /// is finished.
    ///
    /// ## Why the router does this and not the window
    ///
    /// Because only the router may take a window out of the process — the
    /// window can ask, and the router carries the ask out. That is the same
    /// arrangement the pane's move uses, and for the same reason.
    ///
    /// ## The last window
    ///
    /// The last window's close ends the **program**: the answer is `true` and
    /// the loop exits.
    ///
    /// ## The window's geometry goes first
    ///
    /// Each window is asked to save its own size and place **before** it leaves
    /// the router: the geometry is a fact about a live window, and a window
    /// that was removed is a window that can no longer be asked. A write that
    /// fails is logged by the implementation and never stops the close — a
    /// window that cannot save its place must still close.
    pub fn close_asked_windows(&mut self) -> bool {
        let mut asked: Vec<K> = Vec::new();
        for (key, app) in self.apps.iter_mut() {
            if app.wants_to_close() {
                asked.push(*key);
            }
        }
        for key in asked {
            if let Some(app) = self.apps.get_mut(&key) {
                app.save_geometry();
            }
            self.close(&key);
        }
        self.is_empty()
    }

    /// Write the layout file of every **terminal** window, open or closed.
    /// A dialog window has no layout and is not asked.
    pub fn write_layouts(&mut self) {
        for app in self.apps.values_mut().filter(|app| !app.is_dialog()) {
            app.write_layout();
        }
    }

    /// Every window's wake-up.
    pub fn wake(&mut self) {
        for app in self.apps.values_mut() {
            app.on_user_event();
        }
    }

    /// Carry out the panes the windows asked for.
    ///
    /// ## The order, and why it is this one
    ///
    /// The requests are **collected first** and carried out afterwards: a
    /// window that is asked for a pane while another window is being given
    /// one must not see a half-finished move. So the router reads every
    /// window's request, and then does the moves.
    ///
    /// ## What a move is
    ///
    /// **The pane's session moves; nothing is respawned.** The pane leaves
    /// the window that had it and arrives in the other one — the same
    /// [`crate::session::Session`] value, with its grid and its scrollback, so
    /// the text printed before the detach is still on the new window's grid.
    ///
    /// ## A window that is gone
    ///
    /// A *Move to window…* that names a window which has closed puts the
    /// pane **back** where it came from: a pane that is nowhere is a session
    /// that is running with nobody watching it.
    pub fn serve_pane_requests(&mut self) {
        // The requests, and the window each came from.
        let mut requests: Vec<(K, PaneRequest<K>)> = Vec::new();
        for (key, app) in self.apps.iter_mut() {
            if let Some(request) = app.pane_request() {
                requests.push((*key, request));
            }
        }
        for (source, request) in requests {
            match request {
                PaneRequest::Detach(id) => {
                    // The **new** window: an application of its own, made by the
                    // window that is giving the pane away — it knows the
                    // configuration the pane needs.
                    let Some(mut app) = self
                        .apps
                        .get_mut(&source)
                        .and_then(|app| app.new_application())
                    else {
                        continue;
                    };
                    let Some(pane) = self.apps.get_mut(&source).and_then(|app| app.take_pane(id))
                    else {
                        continue;
                    };
                    app.adopt_pane(pane);
                    // The window is **opened** by the router, because a window
                    // may only be created from a running loop.
                    self.open(app);
                }
                PaneRequest::NewWindow => {
                    let Some(app) = self
                        .apps
                        .get_mut(&source)
                        .and_then(|app| app.new_application())
                    else {
                        continue;
                    };
                    // No pane: the application starts its own local shell when its window
                    // is created.
                    self.open(app);
                }
                PaneRequest::MoveTo(id, target) => {
                    let Some(pane) = self.apps.get_mut(&source).and_then(|app| app.take_pane(id))
                    else {
                        continue;
                    };
                    match self.apps.get_mut(&target) {
                        Some(app) => app.adopt_pane(pane),
                        None => {
                            // The window is gone: the pane goes home.
                            if let Some(app) = self.apps.get_mut(&source) {
                                app.adopt_pane(pane);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The process's windows, as the **other** windows see them.
///
/// ## Why a shared list and not a call into the router
///
/// Because the window that offers *Move to window…* is a **window**, and the
/// router is not something a window can ask: the router holds the windows,
/// and a window inside the router cannot reach out of it. So the list is
/// **shared**: every window writes its own entry and reads the others'.
///
/// ## Why the titles are the windows' own
///
/// "The other windows of the process (by their first tab's title)". A window
/// with no tab has no title to show, and says so.
#[derive(Clone, Default)]
pub struct WindowRegistry {
    windows: std::sync::Arc<std::sync::Mutex<Vec<(winit::window::WindowId, String)>>>,
}

impl WindowRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// The window's own entry — its title as the other windows see it.
    pub fn set_title(&self, id: winit::window::WindowId, title: String) {
        let mut windows = self.windows.lock().expect("the registry's lock");
        match windows.iter_mut().find(|(other, _)| *other == id) {
            Some(entry) => entry.1 = title,
            None => windows.push((id, title)),
        }
    }

    /// The window is gone.
    pub fn remove(&self, id: winit::window::WindowId) {
        let mut windows = self.windows.lock().expect("the registry's lock");
        windows.retain(|(other, _)| *other != id);
    }

    /// The **other** windows, by their title.
    ///
    /// The window's own entry is **left out**: a window that offers to move a
    /// pane into itself has offered the person nothing.
    pub fn others(&self, me: winit::window::WindowId) -> Vec<(winit::window::WindowId, String)> {
        let windows = self.windows.lock().expect("the registry's lock");
        windows
            .iter()
            .filter(|(id, _)| *id != me)
            .cloned()
            .collect()
    }
}

/// What one window of the process is: a terminal window, or the dialog window
/// of a panel that a terminal window owns.
///
/// The router is generic over this one type, so the three routing rules, the
/// tick and the close logic stay the router's; only what a window *is* differs.
pub enum AppWindow {
    /// A terminal window: the one a person opens the program for.
    Terminal(Box<crate::app::TerminalApp>),
    /// A dialog window: a view of a panel its terminal window owns.
    Dialog(Box<crate::dialog_window::DialogWindow>),
}

impl AppWindow {
    /// The terminal window's application, if this is one.
    pub fn terminal(&self) -> Option<&crate::app::TerminalApp> {
        match self {
            AppWindow::Terminal(app) => Some(app),
            AppWindow::Dialog(_) => None,
        }
    }

    /// The terminal window's application, mutably, if this is one.
    pub fn terminal_mut(&mut self) -> Option<&mut crate::app::TerminalApp> {
        match self {
            AppWindow::Terminal(app) => Some(app),
            AppWindow::Dialog(_) => None,
        }
    }
}

impl From<crate::app::TerminalApp> for AppWindow {
    fn from(app: crate::app::TerminalApp) -> Self {
        AppWindow::Terminal(Box::new(app))
    }
}

/// The window's own router: the windows of this process, keyed by winit's id.
pub type WindowRouter = Windows<winit::window::WindowId, AppWindow>;

impl winit::application::ApplicationHandler for WindowRouter {
    /// The loop is running: the windows that were waiting for one are opened.
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.open_pending(event_loop);
    }

    /// One event, for one window.
    ///
    /// The event goes to the window whose id it carries, and to no other: a
    /// keystroke that belongs to the second window must not reach the first
    /// one's shell.
    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        // The window's own **cross** arrives as `CloseRequested`, and the
        // application drops its window while handling that event (its
        // `on_window_event` sets the window to `None` before answering
        // `Close`). So the geometry must be saved **before** the event is
        // delivered: afterwards there is no live window left to ask.
        //
        // The other close the window **asks** for — the menu's *Quit*, the last
        // tab, the socket — is carried out by `close_asked_windows`, and that
        // is where it is saved. One fact, two doors into the same close.
        if matches!(&event, winit::event::WindowEvent::CloseRequested) {
            if let Some(app) = self.get_mut(&id) {
                app.save_geometry();
            }
        }
        match self.route(&id, event) {
            Route::Closed => {
                // The **last** window's close ends the program; another
                // window's close leaves the rest of the process running.
                if self.is_empty() {
                    event_loop.exit();
                }
            }
            Route::Quit => event_loop.exit(),
            Route::Delivered | Route::Dropped => {}
        }
        // What a dialog window just sent its owner, and what the owner now
        // asks of its dialog, move **right after** the event, not on the next
        // tick: a key typed in a dialog must show in the same turn.
        if self.serve_dialogs() {
            event_loop.exit();
        }
        self.open_pending(event_loop);
    }

    /// The loop is about to sleep: every window ticks, and the earliest
    /// deadline is the one the loop sleeps until.
    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        // The panes the windows asked for: a detach is carried out **before**
        // the windows are opened, so the new window is created in this same
        // turn of the loop and the pane is already in it when it appears.
        self.serve_pane_requests();
        // The dialog windows of the panels.
        if self.serve_dialogs() {
            event_loop.exit();
        }
        // A window that was opened while the loop was running is opened now:
        // the loop is the only thing that may create a window.
        self.open_pending(event_loop);
        let deadline = self.tick();
        // A window that asked to close goes now. The **last** window's close
        // ends the program.
        if self.close_asked_windows() {
            event_loop.exit();
        }
        event_loop.set_control_flow(match deadline {
            Some(deadline) => winit::event_loop::ControlFlow::WaitUntil(deadline),
            None => winit::event_loop::ControlFlow::Wait,
        });
    }

    /// A **user event** — the accessibility adapter's wake-up. Every window
    /// is told, because the event names no window.
    fn user_event(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop, _event: ()) {
        self.wake();
    }
}

impl Routed<winit::window::WindowId> for crate::app::TerminalApp {
    type Event = winit::event::WindowEvent;
    type Loop = winit::event_loop::ActiveEventLoop;
    type Pane = crate::app::Pane;

    fn set_wakeup(&mut self, wakeup: EventLoopProxy<()>) {
        crate::app::TerminalApp::set_wakeup(self, wakeup);
    }

    fn open_window(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> Option<winit::window::WindowId> {
        crate::app::TerminalApp::open_window(self, event_loop)
    }

    fn on_event(&mut self, event: winit::event::WindowEvent) -> RoutedOutcome {
        crate::app::TerminalApp::on_window_event(self, event)
    }

    fn on_about_to_wait(&mut self) -> Option<Instant> {
        crate::app::TerminalApp::about_to_wait(self)
    }

    fn on_user_event(&mut self) {
        crate::app::TerminalApp::on_user_event(self);
    }

    fn take_pane(&mut self, id: crate::pane_tree::PaneId) -> Option<Self::Pane> {
        crate::app::TerminalApp::take_pane(self, id)
    }

    fn adopt_pane(&mut self, pane: Self::Pane) {
        crate::app::TerminalApp::adopt_pane(self, pane)
    }

    fn pane_request(&mut self) -> Option<PaneRequest<winit::window::WindowId>> {
        crate::app::TerminalApp::pane_request(self)
    }

    fn new_application(&mut self) -> Option<Self> {
        crate::app::TerminalApp::new_application(self)
    }

    fn wants_to_close(&mut self) -> bool {
        crate::app::TerminalApp::wants_to_close(self)
    }

    fn write_layout(&mut self) {
        crate::app::TerminalApp::write_layout(self);
    }

    fn save_geometry(&mut self) {
        // The **window** owns its file's path: the router asks the
        // application's saving door and resolves nothing. That is what makes
        // the same door usable from the Quit arm, which has no router.
        if let Err(error) = crate::app::TerminalApp::save_window_geometry(self) {
            // A close that cannot save its place still closes: the geometry is
            // a convenience, and a read-only data directory is not a reason to
            // keep a window open for ever.
            tracing::warn!("the window geometry could not be saved: {error}");
        }
    }
}

impl Routed<winit::window::WindowId> for AppWindow {
    type Event = winit::event::WindowEvent;
    type Loop = winit::event_loop::ActiveEventLoop;
    type Pane = crate::app::Pane;

    fn set_wakeup(&mut self, wakeup: EventLoopProxy<()>) {
        match self {
            AppWindow::Terminal(app) => Routed::set_wakeup(app.as_mut(), wakeup),
            AppWindow::Dialog(_) => {}
        }
    }

    fn open_window(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) -> Option<winit::window::WindowId> {
        match self {
            AppWindow::Terminal(app) => Routed::open_window(app.as_mut(), event_loop),
            AppWindow::Dialog(dialog) => dialog.open_window(event_loop),
        }
    }

    fn on_event(&mut self, event: winit::event::WindowEvent) -> RoutedOutcome {
        match self {
            AppWindow::Terminal(app) => Routed::on_event(app.as_mut(), event),
            AppWindow::Dialog(dialog) => dialog.on_event(event),
        }
    }

    fn on_about_to_wait(&mut self) -> Option<Instant> {
        match self {
            AppWindow::Terminal(app) => Routed::on_about_to_wait(app.as_mut()),
            AppWindow::Dialog(dialog) => dialog.on_about_to_wait(),
        }
    }

    fn on_user_event(&mut self) {
        if let AppWindow::Terminal(app) = self {
            Routed::on_user_event(app.as_mut());
        }
    }

    fn take_pane(&mut self, id: crate::pane_tree::PaneId) -> Option<Self::Pane> {
        self.terminal_mut().and_then(|app| app.take_pane(id))
    }

    fn adopt_pane(&mut self, pane: Self::Pane) {
        if let Some(app) = self.terminal_mut() {
            app.adopt_pane(pane);
        }
    }

    fn pane_request(&mut self) -> Option<PaneRequest<winit::window::WindowId>> {
        self.terminal_mut().and_then(|app| app.pane_request())
    }

    fn new_application(&mut self) -> Option<Self> {
        self.terminal_mut()
            .and_then(|app| app.new_application())
            .map(AppWindow::from)
    }

    fn wants_to_close(&mut self) -> bool {
        match self {
            AppWindow::Terminal(app) => Routed::wants_to_close(app.as_mut()),
            AppWindow::Dialog(_) => false,
        }
    }

    fn save_geometry(&mut self) {
        if let AppWindow::Terminal(app) = self {
            Routed::save_geometry(app.as_mut());
        }
    }

    fn is_dialog(&self) -> bool {
        matches!(self, AppWindow::Dialog(_))
    }

    fn take_dialog_requests(&mut self) -> Vec<crate::dialog_link::DialogRequest> {
        match self {
            AppWindow::Terminal(app) => app.take_dialog_requests(),
            AppWindow::Dialog(_) => Vec::new(),
        }
    }

    fn new_dialog(&mut self, view: crate::dialog_link::DialogView) -> Option<Self> {
        let AppWindow::Terminal(app) = self else {
            return None;
        };
        Some(AppWindow::Dialog(Box::new(
            crate::dialog_window::DialogWindow::new(
                view,
                app.owner_window_id(),
                Some(app.dialog_env()),
            ),
        )))
    }

    fn update_dialog(&mut self, view: crate::dialog_link::DialogView) {
        if let AppWindow::Dialog(dialog) = self {
            dialog.update(view);
        }
    }

    fn take_dialog_inputs(&mut self) -> Vec<crate::dialog_link::DialogInput> {
        match self {
            AppWindow::Dialog(dialog) => dialog.take_inputs(),
            AppWindow::Terminal(_) => Vec::new(),
        }
    }

    fn apply_dialog_input(&mut self, input: crate::dialog_link::DialogInput) -> RoutedOutcome {
        match self {
            AppWindow::Terminal(app) => app.apply_dialog_input(input),
            AppWindow::Dialog(_) => RoutedOutcome::Stay,
        }
    }

    fn dialog_failed(&mut self) {
        if let AppWindow::Terminal(app) = self {
            app.dialog_failed();
        }
    }

    fn write_layout(&mut self) {
        if let AppWindow::Terminal(app) = self {
            Routed::write_layout(app.as_mut());
        }
    }
}

impl WindowRouter {
    /// Open the first window and run the loop until the last window closes.
    ///
    /// The loop's own error is propagated rather than discarded: a run that
    /// never started must not report a window that opened and closed cleanly.
    pub fn run(app: crate::app::TerminalApp) -> Result<(), crate::app::AppError> {
        let backend = app.display_backend();
        let event_loop = crate::window::build_event_loop_with(backend).map_err(|e| {
            crate::app::AppError::Window(crate::WindowError::EventLoop(e.to_string()))
        })?;
        let mut windows = WindowRouter::new();
        // The **proxy**: the way to wake the loop from another thread. It
        // is made **here**, because the loop is the only thing that can
        // hand one out and the loop is gone by the time `resumed` runs.
        windows.set_wakeup(event_loop.create_proxy());
        windows.open(AppWindow::from(app));
        let outcome = event_loop.run_app(&mut windows).map_err(|e| {
            crate::app::AppError::Window(crate::WindowError::EventLoop(e.to_string()))
        });
        // The **layout file**, one last time.
        //
        // The debounced write is the one that matters — a `kill -9` runs no
        // exit code — and this one catches the changes made in the last
        // second, before the window was closed.
        windows.write_layouts();
        outcome
    }
}
