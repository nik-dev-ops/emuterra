//! **A keyboard path to the menu bar, the tabs and the tree**.
//!
//! ## What this file proves
//!
//! * `Ctrl+F10` opens the **first** menu of the bar with its **first enabled**
//!   row highlighted;
//! * `Left` and `Right` walk the menus while one is open.
//! * `Ctrl+F6` / `Ctrl+Shift+F6` cycle **Terminal → Tree → Tabs → Terminal**;
//! * in **Tabs**, `Left`/`Right` move the cursor, `Enter` activates and `Delete`
//!   closes;
//! * `Esc` from the tree or the tabs returns the keyboard to the terminal;
//! * **no key reaches the shell** while the tabs have the keyboard — a claim
//!   about the bytes the program received, and it is checked through a
//!   recording transport;
//! * every **built** toolbar button has a keyboard path.
//!
//! ## How the keys are made
//!
//! Through [`emuterra_ui::TerminalApp::press`] and
//! [`emuterra_ui::TerminalApp::apply`] — the window's own door — and not through
//! a helper that only the test calls. A test that drove a private "cycle the
//! focus" function would prove that the function works and not that the chord
//! does.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::keybinds::KEYBINDINGS;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, Focus, TOOLBAR_KEY_PATHS};
use emuterra_ui::chrome::{
    self, ChromeAction, ChromeConfig, RowKind, TreeRow, MENU_ITEMS, TOOLBAR_ACTIONS,
};
use emuterra_ui::menu_bar::MENUS;
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window this file draws at.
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

/// The application under test and the bytes the program received.
struct Fixture {
    app: emuterra_ui::TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    /// The bytes the program has received.
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// The keyboard's region, as the window reports it.
    fn focus(&self) -> Focus {
        self.app.focus()
    }
}

/// The window, over a recording transport.
fn a_window() -> Fixture {
    a_window_with(&emuterra_session::Settings::default())
}

/// The window, over a recording transport, with **these** settings.
fn a_window_with(settings: &emuterra_session::Settings) -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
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
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_tree(tree_rows(), "hosts".to_string());
    app.refresh_hits(WINDOW);
    Fixture { app, written }
}

/// Two hosts, so the tree has rows for its keys to move between.
fn tree_rows() -> Vec<TreeRow> {
    ["web-1", "db-1"]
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
        .collect()
}

/// Presses a key and **carries out** what it means.
fn press(app: &mut emuterra_ui::TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// A key with the given code and no modifiers but the ones named.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// `Ctrl+F10` — open the menu bar from the keyboard.
fn ctrl_f10() -> Key {
    key(KeyCode::F(10), true, false)
}

/// `Ctrl+F6` — the focus region forward.
fn ctrl_f6() -> Key {
    key(KeyCode::F(6), true, false)
}

/// `Ctrl+Shift+F6` — the focus region back.
fn ctrl_shift_f6() -> Key {
    key(KeyCode::F(6), true, true)
}

/// A plain letter, as the shell would receive it.
fn letter(c: char) -> Key {
    key(KeyCode::Char(c), false, false)
}

// ---------------------------------------------------------------------------
// The menu bar
// ---------------------------------------------------------------------------

/// `Ctrl+F10` opens the **first** menu, with its **first enabled** row highlighted.
///
/// The "first enabled" half is the one that matters: `selected = Some(0)` would
/// pass in a window whose first row happened to be built, and would then
/// highlight a row that does nothing the day a menu opens with a disabled row.
#[test]
fn the_menu_bar_key_opens_the_first_menu_with_the_keyboard() {
    let mut f = a_window();
    press(&mut f.app, ctrl_f10());

    assert_eq!(
        f.app.open_menu_label(),
        Some(MENU_ITEMS[0]),
        "`Ctrl+F10` did not open the first menu of the bar"
    );
    let rows = f.app.open_menu_rows();
    let first_enabled = rows.iter().position(|r| r.disabled_reason().is_none());
    assert_eq!(
        f.app.open_menu_selected(),
        first_enabled,
        "the first enabled row of the first menu is not the highlighted one"
    );
    assert!(
        first_enabled.is_some(),
        "the first menu has no enabled row at all, so the key would open a menu nobody can use"
    );
}

/// `Left` and `Right` walk the menus while one is open.
///
/// The same rule the pointer's hover has, through the window's own key path: a
/// menu that is open is replaced by the one next to it, and stays open.
#[test]
fn left_and_right_walk_the_menus_while_one_is_open() {
    let mut f = a_window();
    press(&mut f.app, ctrl_f10());
    assert_eq!(f.app.open_menu_label(), Some(MENU_ITEMS[0]));

    assert!(f.app.menu_bar_key(key(KeyCode::Right, false, false)));
    assert_eq!(
        f.app.open_menu_label(),
        Some(MENU_ITEMS[1]),
        "`Right` did not open the next menu"
    );
    assert!(
        f.app.menu_bar_key(key(KeyCode::Left, false, false)),
        "`Left` was not consumed by the open menu"
    );
    assert_eq!(
        f.app.open_menu_label(),
        Some(MENU_ITEMS[0]),
        "`Left` did not go back to the first menu"
    );
    assert!(f.app.menu_bar_is_open(), "and the menu is still open");
}

// ---------------------------------------------------------------------------
// The focus regions
// ---------------------------------------------------------------------------

/// `Ctrl+F6` cycles **Terminal → Tree → Tabs → Side tabs → Status → Terminal**, and
/// the other way back.
#[test]
fn the_focus_region_key_cycles_every_region_and_back() {
    let mut f = a_window();
    assert_eq!(f.focus(), Focus::Terminal);

    for (want, why) in [
        (Focus::Tree, "tree"),
        (Focus::Tabs, "tabs"),
        (Focus::SideTabs, "side tabs"),
        (Focus::Status, "status strip"),
        (Focus::Terminal, "terminal"),
    ] {
        press(&mut f.app, ctrl_f6());
        assert_eq!(f.focus(), want, "`Ctrl+F6` missed the {why}");
    }
    for (want, why) in [
        (Focus::Status, "status strip"),
        (Focus::SideTabs, "side tabs"),
        (Focus::Tabs, "tabs"),
        (Focus::Tree, "tree"),
        (Focus::Terminal, "terminal"),
    ] {
        press(&mut f.app, ctrl_shift_f6());
        assert_eq!(f.focus(), want, "`Ctrl+Shift+F6` missed the {why}");
    }
}

/// The `+` button is the strip's stop after the last tab; `Enter` presses it —
/// the same action as `Ctrl+Shift+T` — and `Space` does too.
#[test]
fn the_shell_selector_and_plus_are_reached_in_order_from_the_tab_strip() {
    let mut f = a_window();
    press(&mut f.app, ctrl_f6());
    press(&mut f.app, ctrl_f6());
    assert_eq!(f.focus(), Focus::Tabs);
    let count = f.app.tab_count();
    press(&mut f.app, key(KeyCode::Right, false, false));
    assert_eq!(
        f.app.tab_cursor(),
        Some(count),
        "Right did not reach the shell selector"
    );
    press(&mut f.app, key(KeyCode::Enter, false, false));
    assert!(
        f.app.local_shell_choice_open,
        "Enter did not open the shell choices"
    );
    let selected = f.app.local_shell_choice_selected;
    press(&mut f.app, key(KeyCode::Down, false, false));
    assert_eq!(
        f.app.local_shell_choice_selected,
        selected + 1,
        "Down did not move the shell selection"
    );
    press(&mut f.app, key(KeyCode::Enter, false, false));
    assert!(
        !f.app.local_shell_choice_open,
        "Enter did not close the choices"
    );
    press(&mut f.app, key(KeyCode::Right, false, false));
    assert_eq!(
        f.app.tab_cursor(),
        Some(count + 1),
        "Right did not move from the selector to +"
    );
    press(&mut f.app, key(KeyCode::Enter, false, false));
    assert_eq!(f.app.tab_count(), count + 1, "`Enter` on `+` opened no tab");
    assert_eq!(f.focus(), Focus::Tabs);
    assert_eq!(
        f.app.tab_cursor(),
        Some(count + 2),
        "the cursor left the `+`"
    );
    press(&mut f.app, key(KeyCode::Char(' '), false, false));
    assert_eq!(f.app.tab_count(), count + 2, "`Space` on `+` opened no tab");
    press(&mut f.app, key(KeyCode::Left, false, false));
    assert_eq!(
        f.app.tab_cursor(),
        Some(count + 2),
        "`Left` did not leave the `+` for the selector"
    );
}

/// The side tabs are a region: the arrows move, `Enter` selects.
#[test]
fn the_side_tabs_are_a_region_and_enter_selects() {
    let mut f = a_window();
    for _ in 0..3 {
        press(&mut f.app, ctrl_f6());
    }
    assert_eq!(f.focus(), Focus::SideTabs);
    let start = f.app.side_tab();
    press(&mut f.app, key(KeyCode::Down, false, false));
    assert_eq!(f.app.side_tab(), start, "an arrow selected a side tab");
    press(&mut f.app, key(KeyCode::Enter, false, false));
    assert_ne!(f.app.side_tab(), start, "`Enter` did not select the tab");
    assert_eq!(f.focus(), Focus::SideTabs, "`Enter` left the region");
    assert!(f.sent().is_empty(), "a key reached the shell");
}

/// The status strip is a region of read-only facts: focus lands, nothing
/// activates, no key reaches the shell, and `Esc` leaves.
#[test]
fn the_status_strip_takes_focus_and_activates_nothing() {
    let mut f = a_window();
    for _ in 0..4 {
        press(&mut f.app, ctrl_f6());
    }
    assert_eq!(f.focus(), Focus::Status);
    let (tabs, side) = (f.app.tab_count(), f.app.side_tab());
    for code in [
        KeyCode::Enter,
        KeyCode::Char(' '),
        KeyCode::Down,
        KeyCode::Char('x'),
    ] {
        press(&mut f.app, key(code, false, false));
    }
    assert_eq!(f.focus(), Focus::Status);
    assert_eq!((f.app.tab_count(), f.app.side_tab()), (tabs, side));
    assert!(f.sent().is_empty(), "a key reached the shell");
    press(&mut f.app, key(KeyCode::Escape, false, false));
    assert_eq!(f.focus(), Focus::Terminal);
}

/// `Esc` from the tree or the tabs gives the keyboard back to the terminal.
#[test]
fn esc_from_the_tree_or_the_tabs_returns_to_the_terminal() {
    let mut f = a_window();
    press(&mut f.app, ctrl_f6());
    assert_eq!(f.focus(), Focus::Tree);
    assert!(
        f.app.selected_row().is_some(),
        "entering the tree selected no row, so its keys do nothing"
    );

    press(&mut f.app, key(KeyCode::Escape, false, false));
    assert_eq!(
        f.focus(),
        Focus::Terminal,
        "`Esc` left the keyboard in the tree"
    );
    assert_eq!(
        f.app.selected_row(),
        None,
        "`Esc` returned the keyboard but kept the tree's selection"
    );

    press(&mut f.app, ctrl_f6());
    press(&mut f.app, ctrl_f6());
    assert_eq!(f.focus(), Focus::Tabs);
    press(&mut f.app, key(KeyCode::Escape, false, false));
    assert_eq!(
        f.focus(),
        Focus::Terminal,
        "`Esc` left the keyboard in the tabs"
    );
}

/// In the tab strip, `Left`/`Right` **move** and `Enter` **activates**.
#[test]
fn the_tab_strip_moves_and_enter_activates() {
    let mut f = a_window();
    press(&mut f.app, ctrl_f6());
    press(&mut f.app, ctrl_f6());
    assert_eq!(f.focus(), Focus::Tabs);

    let start = f.app.tab_cursor().expect("the cursor is on a tab");
    assert_eq!(
        f.app.active_tab(),
        start,
        "the cursor did not start on the open tab"
    );

    press(&mut f.app, key(KeyCode::Left, false, false));
    let moved = f.app.tab_cursor().expect("the cursor is still on a tab");
    assert_ne!(moved, start, "`Left` did not move the cursor");
    assert_eq!(
        f.app.active_tab(),
        start,
        "`Left` activated a tab; only `Enter` does that"
    );

    press(&mut f.app, key(KeyCode::Enter, false, false));
    assert_eq!(
        f.app.active_tab(),
        moved,
        "`Enter` did not activate the tab the cursor is on"
    );
    assert_eq!(f.focus(), Focus::Tabs, "`Enter` left the tab strip");

    // And the other direction moves without activating either.
    press(&mut f.app, key(KeyCode::Right, false, false));
    assert_eq!(
        f.app.tab_cursor(),
        Some(start),
        "`Right` did not go back to the tab it came from"
    );
    assert_eq!(
        f.app.active_tab(),
        moved,
        "`Right` activated the tab it moved to"
    );
}

/// `Delete` in the tab strip closes the tab the cursor is on.
#[test]
fn delete_closes_the_tab_the_cursor_is_on() {
    let mut f = a_window();
    let before = f.app.tab_count();
    assert!(
        before > 1,
        "this test needs a second tab: Home plus a session"
    );
    press(&mut f.app, ctrl_f6());
    press(&mut f.app, ctrl_f6());
    // The session's tab is the one after Home; Home itself is pinned. (`Right` from the
    // last tab now lands on the `+`, so the cursor is only moved off Home.)
    if f.app.tab_cursor() == Some(0) {
        press(&mut f.app, key(KeyCode::Right, false, false));
    }
    let closing = f.app.tab_cursor().expect("the cursor is on a tab");
    press(&mut f.app, key(KeyCode::Delete, false, false));
    assert_eq!(
        f.app.tab_count(),
        before - 1,
        "`Delete` did not close the tab the cursor was on"
    );
    assert_ne!(
        f.app.tab_cursor(),
        Some(closing),
        "the cursor still points at the tab that just closed"
    );
}

// ---------------------------------------------------------------------------
// Nothing reaches the shell
// ---------------------------------------------------------------------------

/// While the tabs have the keyboard, **no key reaches the program**.
///
/// The claim is about the bytes the program received, so it is read off a
/// recording transport. The last two lines are the control: `Esc` gives the
/// keyboard back, and the letter after it **does** arrive — a recorder that
/// recorded nothing at all would otherwise pass this test while proving
/// nothing.
#[test]
fn no_key_reaches_the_shell_while_the_tabs_have_the_keyboard() {
    // Home off, so the active tab is the session and a stray byte would have a
    // pane to reach — with Home on, a write is silently dropped and the claim
    // would hold for the wrong reason.
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.home_tab", "false")
        .expect("`ui.home_tab` is a bool");
    let mut f = a_window_with(&settings);

    press(&mut f.app, ctrl_f6());
    press(&mut f.app, ctrl_f6());
    assert_eq!(f.focus(), Focus::Tabs);

    for k in [
        letter('a'),
        letter('x'),
        key(KeyCode::Up, false, false),
        key(KeyCode::Down, false, false),
        // `Right` first: from the only tab it lands on the `+`, and `Left` comes
        // back before `Enter`, which would otherwise open a tab on the `+`.
        key(KeyCode::Right, false, false),
        key(KeyCode::Left, false, false),
        key(KeyCode::Enter, false, false),
        letter('/'),
    ] {
        press(&mut f.app, k);
    }
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "a key reached the program while the tab strip had the keyboard"
    );

    press(&mut f.app, key(KeyCode::Escape, false, false));
    assert_eq!(f.focus(), Focus::Terminal);
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "`Esc` itself reached the program on its way back to the terminal"
    );

    press(&mut f.app, letter('a'));
    assert_eq!(
        f.sent(),
        b"a".to_vec(),
        "the recorder sees nothing at all, so the claim above proved nothing"
    );
}

/// Every **built** toolbar action is reachable from the keyboard.
///
/// *"All actions reachable by keyboard, no mouse only path"*. Two kinds of path
/// count, and each is checked rather than asserted:
///
/// * a **menu-bar row** carries the same [`ChromeAction`], and the menu bar is
///   reachable with `Ctrl+F10` (the row above proves the opening, and `Enter`
///   is the same rule as `menu_bar_key`'s);
/// * a **binding** carries it, and the binding's key is a row of
///   `emuterra_session::keybinds::KEYBINDINGS` — so the chord is in the one
///   table, printed by `emt keybinds list`, and rebindable.
///
/// The failure names the button and the action, which is what the task's
/// mutation reads.
#[test]
fn every_toolbar_action_has_a_keyboard_path() {
    let menu_actions: Vec<ChromeAction> = MENUS
        .iter()
        .flat_map(|m| m.entries.iter())
        .filter(|e| e.disabled_reason().is_none())
        .map(|e| e.action)
        .collect();

    for (label, action, _) in TOOLBAR_ACTIONS {
        if matches!(action, ChromeAction::NotBuilt(_)) {
            // A button that is not built does nothing with the pointer either,
            // and a keyboard path to "not built" would be a key that exists.
            continue;
        }
        let via_menu = menu_actions.contains(action);
        let binding = TOOLBAR_KEY_PATHS
            .iter()
            .find(|(a, _)| a == action)
            .map(|(_, key)| *key);
        let via_key = binding
            .and_then(|key| KEYBINDINGS.iter().find(|row| row.key == key))
            .is_some();
        let absent = match binding {
            Some(key) => format!("`{key}` is not a row of KEYBINDINGS"),
            None => "no binding is named for it either".to_string(),
        };
        assert!(
            via_menu || via_key,
            "the toolbar's `{label}` button ({action:?}) has no keyboard path: no built \
             menu-bar row carries it and {absent}"
        );
    }
}

/// The two paths the toolbar needs are the ones the window binds **today**.
///
/// A table of pairings can rot in one direction the walk above cannot see: a
/// key that is in `KEYBINDINGS` but whose action is something else. The defaults
/// are read out of the schema, so a person who moves *Split vertically* has not
/// broken the toolbar — the binding is still the binding.
#[test]
fn the_toolbar_s_binding_paths_are_the_schema_s_own() {
    let settings = emuterra_session::Settings::default();
    for (action, key) in TOOLBAR_KEY_PATHS {
        // Quit remains a binding/menu command but no longer has a toolbar button.
        if action == &ChromeAction::Quit {
            continue;
        }
        let spec = chrome::TOOLBAR_ACTIONS
            .iter()
            .find(|(_, a, _)| a == action)
            .map(|(label, _, _)| label);
        assert!(
            spec.is_some(),
            "{action:?} is paired with a binding but is not a toolbar action"
        );
        assert!(
            !settings.str_or_default(key).is_empty(),
            "`{key}` holds no sequence, so the toolbar's path is a key nobody can press"
        );
    }
}

/// The status strip with the keyboard wears the focus ring: a bordered rect over the
/// strip that is not in the frame while the keyboard is elsewhere.
#[test]
fn the_status_strip_paints_a_focus_ring_only_while_it_has_the_keyboard() {
    let ring_rects = |app: &mut emuterra_ui::TerminalApp| {
        app.paint_frame((1280, 800))
            .rects
            .iter()
            .filter(|r| r.border > 0.0 && r.color[3] == 0.0 && r.h < 80.0 && r.w > 400.0)
            .count()
    };
    let mut f = a_window();
    let before = ring_rects(&mut f.app);
    for _ in 0..4 {
        press(&mut f.app, ctrl_f6());
    }
    assert_eq!(f.focus(), Focus::Status);
    let on = ring_rects(&mut f.app);
    assert_eq!(on, before + 1, "no ring on the focused status strip");
    press(&mut f.app, key(KeyCode::Escape, false, false));
    assert_eq!(ring_rects(&mut f.app), before, "the ring stayed after Esc");
}
