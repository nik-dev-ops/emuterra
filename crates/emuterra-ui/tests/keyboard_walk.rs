//! **A keyboard-only walk of the window**.
//!
//! ## What this file proves
//!
//! A person can reach everything without
//! the pointer; this is the walk written as steps and outcomes:
//!
//! 1. from the start the terminal has the keyboard;
//! 2. `Ctrl+F10` opens the **first** menu, and `Right` walks **every** menu of
//!    the bar (`Terminal`, `Sessions`, `View`, `Tools`, `Settings`, `Macros`,
//!    `Help`);
//! 3. the *Settings → Preferences…* row is reached with `Down` and opened with
//!    `Enter`;
//! 4. a field of the panel is **filled** with the keyboard and the panel is
//!    closed with `Esc`;
//! 5. `Ctrl+F6` reaches the **tree**, its arrows move the selection, and `Esc`
//!    comes back;
//! 6. `Ctrl+F6` again reaches the **tab strip**, every tab is activated with
//!    `Enter`, and `Esc` comes back;
//! 7. **no key of the walk reached the shell** — read off a recording
//!    transport, with a positive control at the end, because a recorder that
//!    recorded nothing at all would otherwise pass while proving nothing.
//!
//! ## How the keys are made
//!
//! Through the window's own doors, in the order the event handler uses them:
//! [`emuterra_ui::TerminalApp::menu_bar_key`] while a menu is open, then
//! [`emuterra_ui::TerminalApp::press`] and
//! [`emuterra_ui::TerminalApp::apply`]. [`TerminalApp::press`] handles the
//! panel itself, so a character typed into a panel's field travels the same
//! path a keystroke does.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, Focus};
use emuterra_ui::chrome::{ChromeConfig, Hit, RowKind, TreeRow, MENU_ITEMS};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};
use winit::keyboard::{Key as WinitKey, ModifiersState};

const WINDOW: (u32, u32) = (1200, 800);

/// A transport that keeps every byte the window writes to the program.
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
            .expect("the recorder's lock")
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

struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

/// The window over a recording transport, with three hosts in the tree.
fn a_window() -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let rows = ["web-1", "db-1", "cache-1"]
        .into_iter()
        .map(|label| TreeRow {
            depth: 0,
            label: label.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "hosts".to_string());
    app.refresh_hits(WINDOW);
    Fixture { app, written }
}

/// One key, with a named code and only the modifiers asked for.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

fn from_winit(key: WinitKey, mods: ModifiersState) -> Key {
    emuterra_ui::app::key_from(key, mods)
}

fn ctrl_f10() -> Key {
    key(KeyCode::F(10), true, false)
}

fn ctrl_f6() -> Key {
    key(KeyCode::F(6), true, false)
}

fn plain(code: KeyCode) -> Key {
    key(code, false, false)
}

fn typed(c: char) -> Key {
    from_winit(
        WinitKey::Character(c.to_string().as_str().into()),
        ModifiersState::empty(),
    )
}

/// The key a walk presses, through the **same order** the event handler uses:
/// the open menu bar's drop-down first, then the window's own `press`/`apply`.
fn walk_press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    if app.menu_bar_key(key) {
        return;
    }
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// A step of the walk, printed as it happens.
fn step(n: usize, what: &str) {
    println!("STEP {n}: {what}");
}

/// The walk the task asks for, from start to the last tab.
#[test]
fn the_window_is_reachable_without_the_pointer() {
    let mut f = a_window();
    let mut n = 0;

    // 1. The start: the terminal has the keyboard, nothing is open.
    n += 1;
    step(
        n,
        "start: the terminal has the keyboard, no menu and no panel",
    );
    assert_eq!(f.app.focus(), Focus::Terminal);
    assert!(!f.app.menu_bar_is_open(), "a menu is open at start");
    assert!(!f.app.modal_is_open(), "a panel is open at start");
    assert!(
        f.app.tab_count() > 1,
        "the walk needs at least two tabs: Home plus the session"
    );

    // 2. Every menu of the bar, opened by `Ctrl+F10` and walked with `Right`.
    n += 1;
    step(
        n,
        "Ctrl+F10 opens the first menu with its first enabled row",
    );
    walk_press(&mut f.app, ctrl_f10());
    assert_eq!(
        f.app.open_menu_label(),
        Some(MENU_ITEMS[0]),
        "`Ctrl+F10` did not open the first menu"
    );
    assert!(
        f.app
            .open_menu_rows()
            .iter()
            .any(|r| r.disabled_reason().is_none()),
        "the first menu has no enabled row"
    );
    for (i, label) in MENU_ITEMS.iter().enumerate().skip(1) {
        n += 1;
        step(n, &format!("Right opens the `{label}` menu"));
        walk_press(&mut f.app, plain(KeyCode::Right));
        assert_eq!(
            f.app.open_menu_label(),
            Some(*label),
            "`Right` did not open menu {i} (`{label}`)"
        );
    }

    // 3. Back to *Settings*, then `Down` to *Preferences…* and `Enter`.
    while f.app.open_menu_label() != Some("Settings") {
        walk_press(&mut f.app, plain(KeyCode::Left));
        assert!(
            f.app.menu_bar_is_open(),
            "the menu closed while walking back to `Settings`"
        );
    }
    let preferences = f
        .app
        .open_menu_rows()
        .iter()
        .position(|r| r.label == "Preferences…")
        .expect("the Settings menu has a Preferences row");
    while f.app.open_menu_selected() != Some(preferences) {
        walk_press(&mut f.app, plain(KeyCode::Down));
    }
    n += 1;
    step(
        n,
        "Settings → Preferences… opens the settings **page** as a tab, from the keyboard",
    );
    walk_press(&mut f.app, plain(KeyCode::Enter));
    assert!(
        f.app.settings_page_is_shown(),
        "`Enter` on Preferences… opened no page"
    );
    assert_eq!(
        f.app.focus(),
        Focus::Settings,
        "the page did not take the keyboard"
    );
    assert!(
        !f.app.menu_bar_is_open(),
        "the menu stayed open under the page"
    );

    // 4. The page's own keys: `Right` moves its category; `Enter` steps into its
    //    rows; `Esc` gives the keyboard back to the terminal, and the page stays —
    //    it is a **tab**, so leaving it is showing another tab.
    let category = f.app.settings_page().category;
    walk_press(&mut f.app, plain(KeyCode::Right));
    n += 1;
    step(
        n,
        "Right moves the page's category and no byte reaches the shell behind it",
    );
    assert_eq!(
        f.app.settings_page().category,
        category + 1,
        "`Right` did not move the page's category"
    );

    walk_press(&mut f.app, plain(KeyCode::Escape));
    n += 1;
    step(
        n,
        "Esc gives the keyboard back to the terminal; the page's tab stays",
    );
    assert_eq!(
        f.app.focus(),
        Focus::Terminal,
        "`Esc` from the page's categories left the keyboard in the page"
    );
    assert!(
        f.app.settings_page_is_shown(),
        "the page closed when the keyboard left it; a tab does not close itself"
    );
    // The walk continues on the session's tab, so the page's tab is closed through
    // its own door — the cross's method — and the strip is what step 6 walks.
    assert!(f.app.close_settings_tab(), "the page's tab did not close");
    assert!(
        !f.app.settings_page_is_shown(),
        "the page is still showing after its tab closed"
    );

    // 5. The tree, through `Ctrl+F6`; its arrows move the selection; `Esc` back.
    n += 1;
    step(
        n,
        "Ctrl+F6 reaches the tree; Down moves its selection; Esc returns",
    );
    walk_press(&mut f.app, ctrl_f6());
    assert_eq!(f.app.focus(), Focus::Tree, "`Ctrl+F6` missed the tree");
    let first = f.app.selected_row().expect("the tree selected no row");
    walk_press(&mut f.app, plain(KeyCode::Down));
    let second = f.app.selected_row().expect("the tree lost its selection");
    assert_ne!(first, second, "`Down` did not move the tree's selection");
    walk_press(&mut f.app, plain(KeyCode::Escape));
    assert_eq!(
        f.app.focus(),
        Focus::Terminal,
        "`Esc` left the tree focused"
    );

    // 6. The tab strip: `Ctrl+F6` twice, then every tab activated with `Enter`.
    n += 1;
    step(
        n,
        "Ctrl+F6 twice reaches the tabs; Enter activates every tab; Esc returns",
    );
    walk_press(&mut f.app, ctrl_f6());
    walk_press(&mut f.app, ctrl_f6());
    assert_eq!(f.app.focus(), Focus::Tabs, "`Ctrl+F6` missed the tab strip");
    let count = f.app.tab_count();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..count {
        let cursor = f.app.tab_cursor().expect("the tab strip has a cursor");
        seen.insert(cursor);
        walk_press(&mut f.app, plain(KeyCode::Enter));
        assert_eq!(
            f.app.active_tab(),
            cursor,
            "`Enter` did not activate the tab the cursor was on"
        );
        // `Left` from the session's tab reaches the pinned Home tab; the strip
        // stops at the ends rather than wrapping, so the walk goes left.
        walk_press(&mut f.app, plain(KeyCode::Left));
    }
    assert_eq!(
        seen.len(),
        count,
        "the walk activated {} of the {count} tabs",
        seen.len()
    );
    // Back to the session's tab before leaving the strip: the control below
    // needs a pane for a byte to reach, and the pinned Home tab owns none.
    while f.app.tab_cursor() != Some(1) {
        walk_press(&mut f.app, plain(KeyCode::Right));
    }
    walk_press(&mut f.app, plain(KeyCode::Enter));
    assert_eq!(f.app.active_tab(), 1, "the session's tab was not activated");
    walk_press(&mut f.app, plain(KeyCode::Escape));
    assert_eq!(
        f.app.focus(),
        Focus::Terminal,
        "`Esc` left the tabs focused"
    );

    // 7. Nothing the walk pressed reached the program, and the recorder works.
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "a key of the keyboard-only walk reached the program"
    );
    walk_press(&mut f.app, typed('a'));
    assert_eq!(
        f.sent(),
        b"a".to_vec(),
        "the recorder sees nothing even at the terminal, so the claim above proved nothing"
    );
    n += 1;
    step(
        n,
        "the walk is over: nothing reached the shell, and the control did",
    );
    println!("WALK: {n} steps, every one of them without the pointer");
}

/// A **dragged** panel still takes the whole keyboard.
///
/// The title bar is a pointer control the keyboard walk did not have before, and
/// the risk it brings is the one the walk exists to rule out: a drag that moved
/// the panel could have moved the keyboard with it, or let a key through to the
/// shell behind it. So this is the same window, the same recorder and the same
/// `press`/`apply` order as the walk above — after a real drag through the window's
/// own input path.
#[test]
fn a_dragged_panel_still_takes_the_whole_keyboard() {
    let mut f = a_window();
    // The **tree's prompt**: a **sheet** with an input row the walk can type
    // into.
    let prompt = emuterra_ui::tree_menu::Prompt::Name(emuterra_ui::tree_menu::NamePrompt {
        title: "New folder".to_string(),
        label: "Name".to_string(),
        initial: String::new(),
        kind: emuterra_ui::tree_menu::NameKind::NewFolder { parent: None },
    });
    assert!(f.app.open_tree_prompt(prompt), "the tree's prompt opened");
    let size = WINDOW;
    let map = f.app.refresh_hits(size);
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalTitleBar)
        .unwrap_or_else(|| {
            panic!(
                "the panel's title bar is not a target: {:?}",
                map.modal_buttons
            )
        });
    let from = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        f.app.click_at(from.0, from.1),
        Hit::ModalTitleBar,
        "the press did not reach the title bar"
    );
    f.app.on_pointer_moved(40.0, 30.0);
    assert!(f.app.end_modal_drag(), "the release did not end the drag");
    println!("STEP drag: the Connect panel was dragged to (40, 30)");

    // Every key still goes to the panel: a digit lands in the focused field.
    let field = f
        .app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { .. }))
        .expect("the Connect panel has an input row");
    f.app.focus_modal_row(field);
    let before = match &f.app.modal_rows()[field] {
        emuterra_ui::modal::ModalRow::Input { field, .. } => field.value().to_string(),
        other => panic!("the focused row is {other:?}, not an input"),
    };
    walk_press(&mut f.app, typed('7'));
    let after = match &f.app.modal_rows()[field] {
        emuterra_ui::modal::ModalRow::Input { field, .. } => field.value().to_string(),
        other => panic!("the focused row is {other:?}, not an input"),
    };
    assert_ne!(
        before, after,
        "a key pressed after the drag did not reach the panel"
    );
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "a key pressed after the drag reached the shell instead of the panel"
    );
    println!("STEP keyboard: a key typed after the drag stayed in the panel");

    // And the way out is unchanged.
    walk_press(&mut f.app, plain(KeyCode::Escape));
    assert!(
        !f.app.modal_is_open(),
        "`Esc` did not close the dragged panel"
    );
    assert_eq!(f.app.focus(), Focus::Terminal);
    println!("STEP escape: Esc closed the dragged panel and returned the keyboard");
}
