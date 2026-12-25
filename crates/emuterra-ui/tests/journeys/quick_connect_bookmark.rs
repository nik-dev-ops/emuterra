//! **Journey 2** — a person **quick-connects** to a host and **saves** it as a
//! bookmark.
//!
//! ## What the day looks like
//!
//! 1. the person types an **address** into the quick-connect row;
//! 2. opens the **New session** form — the row's long form — and fills it in:
//!    the host, the **user**, the **port** and the **auth mode**;
//! 3. ticks **Save as bookmark**, names the bookmark and puts it in a
//!    **folder**;
//! 4. presses **Connect**, and the session opens;
//! 5. and the bookmark is in the **store**, in the folder the person chose —
//!    and it is still there after the store is read **again**.
//!
//! ## What is measured
//!
//! The bookmark is read through the **store** (the file the command line reads
//! too) and the connect is read off the **target** the connector was given.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::connect::ConnectTarget;
use emuterra_ui::connect_dialog;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1400, 900);

/// The address the person types.
const ADDRESS: &str = "tester@127.0.0.1:2222";

/// The host the person types in the form.
const HOST: &str = "127.0.0.1";

/// The user the person types in the form.
const USER: &str = "tester";

/// The port the person types in the form.
const PORT: &str = "2222";

/// The name the person gives the bookmark.
const BOOKMARK: &str = "lab";

/// The folder the bookmark is put in.
const FOLDER: &str = "Servers";

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(10);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fake host
// ---------------------------------------------------------------------------

/// A host that keeps every byte the window wrote to it.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the host's lock")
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

/// The window, its files and the targets its connector was given.
fn a_window(dir: &std::path::Path, seen: Arc<Mutex<Vec<ConnectTarget>>>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let mut app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    let config = dir.join("config");
    std::fs::write(&config, "Host *\n  UserKnownHostsFile /dev/null\n").expect("the config");
    let bookmarks = dir.join("bookmarks.toml");
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
        bookmarks,
        settings_path: Some(dir.join("settings.toml")),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });
    let recorder = seen.clone();
    app = app.on_open_session(move |target, _bridge| {
        recorder
            .lock()
            .expect("the targets' lock")
            .push(target.clone());
        Ok(Session::from_transport(
            Box::new(Recorder {
                written: Arc::new(Mutex::new(Vec::new())),
            }),
            80,
            24,
        ))
    });
    app.refresh_hits(WINDOW);
    app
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

/// A letter, as the field would receive it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// A named key, as the window's own key map builds it.
fn named(name: winit::keyboard::NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(name),
        winit::keyboard::ModifiersState::empty(),
    )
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
            "{what} within {BOUND:?}; the note is {:?}",
            app.note()
        );
        std::thread::sleep(POLL);
    }
}

/// The panel's own text, as a person reads it.
fn panel_text(app: &TerminalApp) -> String {
    app.modal_lines().join("\n")
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **quick connect, and save it as a bookmark**.
#[test]
fn a_person_quick_connects_and_saves_the_host_as_a_bookmark() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let bookmarks_path = dir.path().join("bookmarks.toml");
    let seen: Arc<Mutex<Vec<ConnectTarget>>> = Arc::new(Mutex::new(Vec::new()));
    let mut app = a_window(dir.path(), Arc::clone(&seen));
    let mut step = 0;

    // -- 1. the person types an address into the quick-connect row ------------
    step += 1;
    println!("STEP {step}: the person types an address into the quick-connect row");
    app.focus_search_box();
    for character in ADDRESS.chars() {
        assert!(
            app.filter_press(typed(character)),
            "the key {character:?} was not the row's"
        );
    }
    assert_eq!(
        app.filter_field().value(),
        ADDRESS,
        "the row does not hold what was typed"
    );

    // -- 2. and opens the New session form ------------------------------------
    step += 1;
    println!("STEP {step}: the person opens the New session form");
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Menu, "Sessions");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|row| row.label == "New session…")
        .expect("the Sessions menu has a New session row");
    assert!(
        app.choose_menu_bar_row(row),
        "the row did not act (note: {:?})",
        app.note()
    );
    assert!(
        app.connect_dialog_is_open(),
        "and the panel it opens is the Connect dialog"
    );
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(connect_dialog::TITLE),
        "the panel says what it is"
    );

    // -- 3. the host ----------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person types the host");
    for character in HOST.chars() {
        press(&mut app, typed(character));
    }

    // -- 4. the port ----------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person types the port");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    // The field starts with the default port, so it is cleared first.
    for _ in 0..8 {
        press(&mut app, named(winit::keyboard::NamedKey::Backspace));
    }
    for character in PORT.chars() {
        press(&mut app, typed(character));
    }

    // -- 5. the user ----------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person types the user");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    for character in USER.chars() {
        press(&mut app, typed(character));
    }

    // -- 6. the auth mode -----------------------------------------------------
    step += 1;
    println!("STEP {step}: the person chooses the auth mode");
    // *Identity file* follows Auth mode in Sign-in, so the second
    // Down from User reaches the select: the password is the first.
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    // A **row of choices**, so it is chosen from the list and not typed.
    press(&mut app, key(KeyCode::Right, false, false));
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    press(&mut app, named(winit::keyboard::NamedKey::Enter));
    assert!(
        panel_text(&app).contains("Save password: Ask"),
        "the row says which mode is chosen: {:?}",
        panel_text(&app)
    );

    // -- 7. save as bookmark --------------------------------------------------
    step += 1;
    println!("STEP {step}: the person ticks Save as bookmark");
    // Down over the identity file, its Browse… button and the advanced
    // expander to the switch.
    for _ in 0..4 {
        press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    }
    assert!(app.press(typed(' ')).is_none(), "space turns the switch on");
    assert!(
        panel_text(&app).contains("Save as bookmark: true"),
        "the switch says it is on: {:?}",
        panel_text(&app)
    );

    // -- 8. the bookmark's name and folder ------------------------------------
    step += 1;
    println!("STEP {step}: the person names the bookmark and picks its folder");
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    for character in BOOKMARK.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, named(winit::keyboard::NamedKey::ArrowDown));
    for character in FOLDER.chars() {
        press(&mut app, typed(character));
    }

    // -- 9. and connects ------------------------------------------------------
    step += 1;
    println!("STEP {step}: the person presses Connect");
    let panes_before = app.pane_count();
    press(&mut app, named(winit::keyboard::NamedKey::Enter));
    wait_for(&mut app, "the connector was never called", |_| {
        !seen.lock().expect("the targets' lock").is_empty()
    });
    let targets = seen.lock().expect("the targets' lock").clone();
    assert_eq!(targets.len(), 1, "the connector was called once");
    assert_eq!(targets[0].name, HOST, "the host the person typed");
    assert_eq!(targets[0].port, Some(2222), "and the port they gave");
    assert_eq!(targets[0].user.as_deref(), Some(USER), "and the user");
    assert_eq!(
        targets[0].policy,
        Some(emuterra_core::password::PasswordPolicy::Ask),
        "and the auth mode they chose, as the policy the connect uses"
    );
    wait_for(&mut app, "the session did not open", |app| {
        app.pane_count() > panes_before
    });

    // -- 10. the bookmark is in the store, in the folder ----------------------
    step += 1;
    println!("STEP {step}: the bookmark is in the store, in the folder");
    let store = emuterra_session::bookmarks::BookmarkStore::new(bookmarks_path.clone());
    let all = store.load().expect("the store reads");
    assert_eq!(all.len(), 1, "one bookmark was written: {all:?}");
    assert_eq!(all[0].name, BOOKMARK, "the name the person gave");
    assert_eq!(all[0].hostname, HOST, "the host it points at");
    assert_eq!(all[0].port, 2222, "the port the person gave");
    assert_eq!(all[0].user, USER, "the user the person gave");
    assert_eq!(
        all[0].group.as_deref(),
        Some(FOLDER),
        "and the folder the bookmark is in: {:?}",
        all[0].group
    );
    assert_eq!(
        all[0].auth.mode, "ask",
        "and the auth mode it was saved with"
    );

    // -- 11. and it survives a reload ----------------------------------------
    step += 1;
    println!("STEP {step}: the bookmark survives a reload");
    let reloaded = emuterra_session::bookmarks::BookmarkStore::new(bookmarks_path.clone());
    let all = reloaded.load().expect("the store reads again");
    assert_eq!(all.len(), 1, "the bookmark is still there: {all:?}");
    assert_eq!(all[0].name, BOOKMARK, "with the name the person gave");
    assert_eq!(
        all[0].group.as_deref(),
        Some(FOLDER),
        "and in the folder the person chose: {:?}",
        all[0].group
    );
    let written = std::fs::read_to_string(&bookmarks_path).expect("the file is readable");
    assert!(
        written.contains(&format!("group = \"{FOLDER}\"")),
        "and the file says so in its own words: {written:?}"
    );

    println!("JOURNEY 2: {step} steps, and the host is saved as a bookmark");
}
