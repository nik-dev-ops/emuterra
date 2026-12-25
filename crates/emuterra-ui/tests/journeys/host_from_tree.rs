//! **Journey 1** — a person opens a host from the sidebar, works in it, and
//! closes the tab again.
//!
//! ## What the day looks like
//!
//! 1. the sidebar shows a folder and the host under it;
//! 2. the person **collapses** the folder and **opens** it again — the tree is
//!    theirs to arrange;
//! 3. The person **double-clicks** the host.
//! 4. the person types a **command**, and the host's answer is on the grid;
//! 5. the person **scrolls back** through the output;
//! 6. the person **closes the tab**;
//! 7. and the window is as the person left it: the tree is the tree they
//!    arranged, and the session and the worker behind it are gone.
//!
//! ## What is measured
//!
//! The bytes the host received are read off a **recording transport**, the
//! output is read off the **grid**, and the tree is read off the window's own
//! **model** — never off a private helper's return value.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit, RowKind, TreeRow};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1200, 800);

/// The host the person opens.
const HOST: &str = "web-1";

/// The folder the host is under.
const FOLDER: &str = "Servers";

/// The command the person types.
const COMMAND: &str = "uptime";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

/// The bytes a host received.
type Bytes = Arc<Mutex<Vec<u8>>>;

/// The flag that says a host is **gone**.
type Gone = Arc<AtomicBool>;

/// The slot the connector fills with the host it opened.
type Opened = Arc<Mutex<Option<(Bytes, Gone)>>>;

// ---------------------------------------------------------------------------
// The fake host
// ---------------------------------------------------------------------------

/// A host that **echoes** what it is told and answers a command with a
/// listing.
///
/// The echo is what a person sees on a real host: the shell writes the command
/// back, and the answer follows it. A transport that only recorded the bytes
/// would prove that the window wrote them and not that the pane shows them.
struct FakeHost {
    /// Every byte the window wrote to the host.
    written: Arc<Mutex<Vec<u8>>>,
    /// The bytes the host has to say.
    incoming: Arc<Mutex<Vec<u8>>>,
    /// Set when the host is **gone** — that is, when the session that held it
    /// was dropped with its pane.
    gone: Arc<AtomicBool>,
}

impl FakeHost {
    fn new() -> (Self, Arc<Mutex<Vec<u8>>>, Arc<AtomicBool>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        let incoming = Arc::new(Mutex::new(Vec::new()));
        let gone = Arc::new(AtomicBool::new(false));
        (
            Self {
                written: written.clone(),
                incoming: incoming.clone(),
                gone: gone.clone(),
            },
            written,
            gone,
        )
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::SeqCst);
    }
}

impl Transport for FakeHost {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut incoming = self.incoming.lock().expect("the host's lock");
        if incoming.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let count = incoming.len().min(buf.len());
        buf[..count].copy_from_slice(&incoming[..count]);
        incoming.drain(..count);
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the host's lock")
            .extend_from_slice(bytes);
        let mut incoming = self.incoming.lock().expect("the host's lock");
        // The shell's echo, and — for a command — the answer of the host.
        incoming.extend_from_slice(bytes);
        if bytes.ends_with(b"\r") {
            incoming.extend_from_slice(b"\r\n");
            for line in 0..60 {
                incoming.extend_from_slice(format!("listing {line}\r\n").as_bytes());
            }
        }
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

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The tree the person is looking at: a folder and the host under it.
fn the_tree() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: FOLDER.to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: HOST.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// The window, its tree, and the connector that opens the host.
///
/// The connector hands the test the **opened** host's recorder and its life
/// flag, so the test reads the bytes of the session the person opened and not
/// the bytes of the window's first pane.
fn a_window() -> (TerminalApp, Opened) {
    let settings = emuterra_session::Settings::default();
    let (host, _written, _gone) = FakeHost::new();
    let opened: Opened = Arc::new(Mutex::new(None));
    let mut app = TerminalApp::with_session(
        "hosts",
        Session::from_transport(Box::new(host), 80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(the_tree(), "hosts".to_string());
    let opened_by_the_connector = opened.clone();
    app = app.on_open_session(move |_target, _bridge| {
        let (host, written, gone) = FakeHost::new();
        *opened_by_the_connector
            .lock()
            .expect("the opened host's lock") = Some((written, gone));
        Ok(Session::from_transport(Box::new(host), 80, 24))
    });
    app.refresh_hits(WINDOW);
    (app, opened)
}

/// A key, with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// A letter, as the shell would receive it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Presses a key through the window's own door and carries out what it means.
fn press(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Ticks until `ready` says yes, and says what was waited for when it does not.
fn wait_for(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.collect_opened();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?} and the panes are {}",
            app.note(),
            app.pane_count()
        );
        std::thread::sleep(POLL);
    }
}

/// The centre of the tree row `index`, from the window's own hit map.
fn row_at(app: &mut TerminalApp, index: usize) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .tree_rows
        .iter()
        .find(|spot| spot.hit == Hit::TreeRow(index))
        .unwrap_or_else(|| panic!("row {index} is on screen: {:?}", map.tree_rows));
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The tree as the window's model holds it: the labels and the kinds.
fn the_tree_shape(app: &TerminalApp) -> Vec<(String, bool)> {
    app.tree()
        .iter()
        .map(|row| {
            (
                row.label.clone(),
                matches!(row.kind, RowKind::Folder { expanded: true }),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **open a host from the tree, work in it, close
/// the tab** — and the window is as the person left it.
#[test]
fn a_person_opens_a_host_from_the_tree_works_in_it_and_closes_the_tab() {
    let (mut app, opened) = a_window();
    let mut step = 0;

    // -- 1. the sidebar ------------------------------------------------------
    step += 1;
    println!("STEP {step}: the sidebar shows the folder and the host under it");
    let shape = the_tree_shape(&app);
    assert_eq!(
        shape,
        vec![(FOLDER.to_string(), true), (HOST.to_string(), false)],
        "the folder is open and the host is under it: {shape:?}"
    );

    // -- 2. the person closes the folder -------------------------------------
    step += 1;
    println!("STEP {step}: the person closes the folder");
    let folder = row_at(&mut app, 0);
    assert_eq!(
        app.click_at(folder.0, folder.1),
        Hit::TreeRow(0),
        "the click landed on the folder row"
    );
    // A click is a press **and** a release: the folder opens or closes when the
    // button comes up, so that pressing it can start a drag instead.
    app.on_button_released();
    assert!(
        app.is_collapsed(FOLDER),
        "the folder is closed: the person closed it"
    );
    assert_eq!(
        app.tree().len(),
        1,
        "and the host under it is out of sight: {:?}",
        the_tree_shape(&app)
    );

    // -- 3. and opens it again -----------------------------------------------
    step += 1;
    println!("STEP {step}: the person opens the folder again");
    let folder = row_at(&mut app, 0);
    app.click_at(folder.0, folder.1);
    app.on_button_released();
    assert!(
        !app.is_collapsed(FOLDER),
        "the folder is open again: the person opened it"
    );
    assert_eq!(
        app.tree().len(),
        2,
        "and the host is back: {:?}",
        the_tree_shape(&app)
    );

    // -- 4. the person double-clicks the host --------------------------------
    step += 1;
    println!("STEP {step}: the person double-clicks the host and a session opens");
    let host = row_at(&mut app, 1);
    assert_eq!(
        app.click_at(host.0, host.1),
        Hit::TreeRow(1),
        "the click landed on the host row"
    );
    assert_eq!(
        app.click_at(host.0, host.1),
        Hit::TreeRow(1),
        "the second click landed on the host row"
    );
    let panes_before = app.pane_count();
    wait_for(&mut app, "the session did not open", |app| {
        app.pane_count() > panes_before
    });
    let pane = app.active_index().expect("the session's pane");
    assert_eq!(
        app.pane_count(),
        panes_before + 1,
        "exactly one session was added"
    );
    let (written, gone) = opened
        .lock()
        .expect("the opened host's lock")
        .clone()
        .expect("the connector opened a host");

    // -- 5. the person types a command ---------------------------------------
    step += 1;
    println!("STEP {step}: the person types a command and the host answers");
    for character in COMMAND.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        written.lock().expect("the host's lock").as_slice(),
        format!("{COMMAND}\r").as_bytes(),
        "the command reached the host, byte for byte"
    );
    wait_for(&mut app, "the host's answer never came back", |app| {
        app.pane_contains(pane, "listing 59")
    });

    // -- 6. the person scrolls back ------------------------------------------
    step += 1;
    println!("STEP {step}: the person scrolls back to the command they typed");
    assert_eq!(app.viewport_top(), 0, "the view starts at the live bottom");
    press(&mut app, key(KeyCode::PageUp, false, true));
    assert!(
        app.viewport_top() > 0,
        "`Shift+PageUp` did not scroll the history back: the note is {:?}",
        app.note()
    );
    // The answer is long enough that the command has left the screen, so the
    // person scrolls back until it is there again.
    let deadline = Instant::now() + BOUND;
    while !app.pane_contains(pane, COMMAND) {
        assert!(
            Instant::now() < deadline,
            "the command never came back into view: the note is {:?}",
            app.note()
        );
        press(&mut app, key(KeyCode::PageUp, false, true));
        app.tick();
        std::thread::sleep(POLL);
    }
    assert!(
        app.pane_contains(pane, COMMAND),
        "the pane does not show the command the person typed"
    );
    assert!(
        app.viewport_top() > 0,
        "and the view is not the live bottom: the history was not scrolled back"
    );

    // -- 7. the tree as the person left it, before the tab goes --------------
    step += 1;
    println!("STEP {step}: the tree is as the person left it");
    let tree_before = the_tree_shape(&app);
    let collapsed_before = app.collapsed_folders();
    let selected_before = app.selected_row();
    assert!(
        !app.is_collapsed(FOLDER),
        "the folder the person opened is still open: {collapsed_before:?}"
    );

    // -- 8. the person closes the tab ----------------------------------------
    step += 1;
    println!("STEP {step}: the person closes the tab");
    assert!(app.close_pane(pane), "the tab closed");
    assert_eq!(
        app.pane_count(),
        panes_before,
        "the session's pane is gone: the tab took it with it"
    );

    // -- 9. the session and its worker are gone ------------------------------
    step += 1;
    println!("STEP {step}: the session and the worker behind it are gone");
    let deadline = Instant::now() + BOUND;
    while !gone.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < deadline,
            "the host is still there {BOUND:?} after the tab closed: the session's \
             worker was not stopped"
        );
        app.tick();
        std::thread::sleep(POLL);
    }
    assert!(
        gone.load(Ordering::SeqCst),
        "the host behind the closed tab is still alive"
    );

    // -- 10. and the tree did not move ---------------------------------------
    step += 1;
    println!("STEP {step}: the tree did not move under the person");
    assert_eq!(
        the_tree_shape(&app),
        tree_before,
        "the tree is not the tree the person left: the closed tab moved it"
    );
    assert_eq!(
        app.collapsed_folders(),
        collapsed_before,
        "the folders are not the ones the person left"
    );
    assert_eq!(
        app.selected_row(),
        selected_before,
        "the selection is not the one the person left"
    );

    println!("JOURNEY 1: {step} steps, and the window is as the person left it");
}
