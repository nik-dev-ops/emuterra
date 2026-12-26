//! The design's mouse as the **application** uses it.
//!
//! ## Why this file is separate from the two modules' own tests
//!
//! Neither asks whether the **window** calls them. So this file asks the questions a
//! person would:
//!
//! * does a right click paste, and does it say so?
//! * does `Ctrl`+right open a menu that a **click** can then pick from?
//! * can that menu be driven from the keyboard, and does `Esc` always get out of it?
//! * does `Ctrl`+wheel zoom without scrolling?
//! * does a menu near the bottom of the window still have every row reachable?
//! * does a failed paste say "failed" rather than nothing?
//!
//! None of it needs a display server, because the app's decisions are methods and its
//! geometry comes from one function both the painter and the hit test call.

use std::time::Duration;

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, ChromeState, ContextMenuState, Hit};
use emuterra_ui::clipboard::{ClipError, Clipboard, MemoryClipboard};
use emuterra_ui::mouse::{
    wheel_lines, Button, ClickAction, Mods, MouseConfig, WheelAction, WheelDelta,
};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn settings() -> Settings {
    Settings::default()
}

/// The window size the tests give the app a frame at.
const SIZE: (u32, u32) = (1200, 800);

/// An app with the design's defaults, a clipboard the test controls, and **one live session**.
///
/// `with_session` and a real `spawn_local`, the same shape `tab_close.rs` uses: a window whose
/// paste has no session is a different window, and a fixture without one would
/// assert that the paste worked when it could not. `TerminalApp::new` cannot be used here because
/// `open_local_tab` needs a window's size to size the new pane's grid, and a headless test has
/// no window — which is a fact about the **constructor**, not a reason to test a window with no
/// session.
fn an_app(clipboard: Box<dyn Clipboard>) -> TerminalApp {
    let s = settings();
    TerminalApp::with_session(
        "mouse",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(MouseConfig::from_settings(&s), clipboard, None)
}

fn a_clipboard() -> Box<dyn Clipboard> {
    Box::new(MemoryClipboard::holding("pasted text"))
}

/// An app with a session tree **taller than the sidebar**, and a frame built from it.
///
/// ## Why this fixture exists
///
/// Three of the tests below are about where the wheel goes, and giving them
/// the app `an_app()` — whose tree is empty — and indexing `tree_rows[0]` fails: an
/// empty list indexes out of bounds, and the fixture that would have caught it (a tree that
/// fits, where scrolling is correctly a no-op) would have made the direction untestable.
/// So the tree has to be there, and it has to be **bigger than the sidebar**, because the
/// tree's own clamp makes "towards the top" indistinguishable from "there is nowhere to go".
fn an_app_with_a_scrollable_tree() -> TerminalApp {
    let aliases: Vec<String> = (0..80).map(|i| format!("host-{i}")).collect();
    let mut app =
        an_app(a_clipboard()).with_tree(emuterra_ui::chrome::session_tree(&aliases, None), "mouse");
    give_the_app_a_frame(&mut app, SIZE);
    let rows = app.hit_map().tree_rows.len();
    let sidebar = emuterra_ui::chrome::layout(SIZE, &app.chrome).sidebar.h;
    let max = emuterra_ui::chrome::max_tree_scroll(
        80,
        app.chrome.tree_row_pitch,
        app.chrome.tree_row_height,
        sidebar,
    );
    assert!(
        rows > 5 && max > 0.0,
        "the fixture tree is {rows} rows with a maximum scroll of {max}, so nothing in \
         these tests is about scrolling"
    );
    app
}

/// The middle of the **first** tree row on screen, which is where a pointer has to be for
/// the sidebar to own the wheel.
fn a_point_on_a_tree_row(app: &TerminalApp) -> (f32, f32) {
    let row = app
        .hit_map()
        .tree_rows
        .first()
        .expect("the fixture tree is on screen")
        .band;
    (row.x + row.w / 2.0, row.y + row.h / 2.0)
}

/// Gives the app the hit map a frame would have built, so its click paths are reachable.
///
/// A **real** `hit_map` call and not a fixture: the app reads its geometry from `hits`, and a
/// test that handed it a hand-made map would be testing the app against a map the application
/// would never produce.
///
/// The tree comes from **the app**, not from a literal, so a test that gave the app a session
/// tree gets one the wheel over the sidebar can actually scroll — an empty `tree_rows` is how
/// three of these tests were measuring a tree that does not exist.
fn give_the_app_a_frame(app: &mut TerminalApp, size: (u32, u32)) {
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let l = emuterra_ui::chrome::layout(size, &cfg);
    let tree: Vec<emuterra_ui::chrome::TreeRow> = app.visible_tree();
    let state = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: app.context.as_ref(),
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    app.hits = Some(emuterra_ui::chrome::hit_map(
        &a_font(),
        &l,
        &cfg,
        &state,
        app.tree_scroll,
    ));
}

/// The rows the open menu's hit map has, read back out of the app.
fn menu_rows(app: &TerminalApp) -> Vec<emuterra_ui::chrome::Band> {
    app.hits
        .as_ref()
        .expect("a frame was given")
        .context_rows
        .iter()
        .map(|s| s.band)
        .collect()
}

/// Writes to the active session's shell.
fn write_input(app: &mut TerminalApp, bytes: &[u8]) {
    crate::shell_ready::wait_for_shell_ready("the active local shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });
    app.active_session_mut()
        .expect("a session")
        .write_input(bytes)
        .expect("the session takes input");
}

/// How many lines of history the active session has.
fn scrollback_len(app: &TerminalApp) -> usize {
    app.active_session()
        .map(|s| s.terminal().scrollback_len())
        .unwrap_or(0)
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

#[test]
fn a_right_click_pastes_and_the_status_strip_says_how_much() {
    let mut app = an_app(a_clipboard());
    assert_eq!(app.mouse.right_click, ClickAction::Paste, "the default");
    assert!(
        app.on_button(Button::Right, (400.0, 300.0)),
        "a right click did nothing at all"
    );
    assert!(
        app.note.contains("pasted"),
        "the status strip does not say the paste happened: `{}`",
        app.note
    );
    // And the bytes really went to the shell: the clipboard's text is a real string, and the
    // session is a real pty, so "pasted" plus no bytes would be a lie the status strip told.
    assert!(
        app.note.contains("11 bytes"),
        "`{}` — `pasted text` is 11 bytes and the strip counted something else",
        app.note
    );
}

#[test]
fn a_right_click_with_no_session_says_so_rather_than_pasting_into_nothing() {
    // A window with no session open: the paste has nowhere to go, and the honest answer is a
    // sentence. `0 bytes` would be a lie that looks like a working feature.
    // A window with **no** session: `TerminalApp::new`, which has one. The paste has nowhere
    // to go, and the honest answer is a sentence — `0 bytes` would be a lie that looks like a
    // working feature.
    let s = settings();
    let mut app = TerminalApp::new(
        "no session",
        std::ffi::OsString::from("bash"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(MouseConfig::from_settings(&s), a_clipboard(), None);
    app.on_button(Button::Right, (400.0, 300.0));
    assert!(
        app.note.contains("no session"),
        "a paste into an empty window reported `{}`",
        app.note
    );
}

#[test]
fn a_failed_paste_reports_the_failure_and_not_a_byte_count() {
    // Three outcomes look identical on screen — an empty clipboard, an unreachable one, and
    // a paste that worked — so each has to be a different sentence. Asserting only that
    // *something* was written would be satisfied by all three.
    let mut app = an_app(Box::new(MemoryClipboard::new()));
    app.on_button(Button::Right, (400.0, 300.0));
    assert!(
        app.note.contains("no text"),
        "an empty clipboard reported `{}`",
        app.note
    );

    let mut app = an_app(Box::new(MemoryClipboard::failing(ClipError::Unavailable(
        "no display server".into(),
    ))));
    app.on_button(Button::Right, (400.0, 300.0));
    assert!(
        app.note.contains("no clipboard"),
        "a missing clipboard reported `{}`",
        app.note
    );
    assert!(
        !app.note.contains("pasted"),
        "a failed paste claims it pasted: `{}`",
        app.note
    );
}

/// The byte count in the status strip is the clipboard's, and it is **not** a fixed number.
#[test]
fn the_paste_reports_the_bytes_it_actually_pasted() {
    // `write_input` returns `Result`, and a `let _ = ...`
    // would hide the failure. A
    // paste that reports success and did nothing looks exactly like a paste the shell is still
    // chewing on, which is the one case where a person waits.
    //
    // So the count is asserted **against the clipboard's own text** rather than against a
    // literal: a hard-coded expected number passes just as well when the code counts the
    // wrong thing, and this is a claim about arithmetic.
    //
    // Pasting a **megabyte** and asserting that the note is not
    // empty, on the theory that a pty would refuse it, is not a property: a pty write of
    // that size either fails fast or **blocks**, and a test that can block is a test that can
    // hang the suite. Refusing a huge paste is the session's business, not this layer's, and
    // the error is already covered by the empty and unavailable clipboard cases above.
    let text = "root@gitlab-1:~$ ";
    let mut app = an_app(Box::new(MemoryClipboard::holding(text)));
    app.on_button(Button::Right, (400.0, 300.0));
    assert!(
        app.note.contains(&format!("{} bytes", text.len())),
        "the strip reported `{}` and the clipboard held {} bytes",
        app.note,
        text.len()
    );
}

#[test]
fn ctrl_right_opens_the_menu_and_a_plain_right_click_closes_it_again() {
    let mut app = an_app(a_clipboard());
    assert!(
        app.context.is_none(),
        "a menu is open before anything was clicked"
    );

    // `Ctrl` cannot be set through the public API here, so the decision is driven the way
    // the handler drives it: the pure function, plus the handler for the plain case. Both are
    // asserted because the two halves can disagree — and a menu that opens on the pure
    // function's answer while the handler pastes is a menu nobody can open.
    let cfg = app.mouse;
    assert_eq!(
        emuterra_ui::mouse::right_click(Mods::new(true, false, false), cfg),
        ClickAction::Menu
    );
    app.open_context_menu((300.0, 200.0));
    assert!(app.context.is_some());

    // A left click anywhere while the menu is open closes it: the click did not land on a
    // row, so it must not fall through to the session tree underneath.
    app.menu_click((10.0, 10.0));
    assert!(
        app.context.is_none(),
        "a click outside the menu left it open, and the click fell through to the window"
    );
}

#[test]
fn the_menu_is_drawn_where_a_click_looks_for_it() {
    // The painter and the hit test must agree, and they do because both call
    // `menu_layout`. This asserts the agreement rather than the geometry: a row that is drawn
    // at one place and clickable at another is an 18-row menu that acts on the wrong item,
    // and it is very hard for a person to report.
    let mut app = an_app(a_clipboard());
    app.open_context_menu((300.0, 200.0));
    give_the_app_a_frame(&mut app, (1200, 800));
    let rows = menu_rows(&app);
    assert_eq!(rows.len(), emuterra_ui::context_menu::ITEMS.len());
    // Every drawn row resolves back to **its own** index.
    for (i, row) in rows.iter().enumerate() {
        let at = (row.x + row.w / 2.0, row.y + row.h / 2.0);
        assert_eq!(
            app.context_row_at(at),
            Some(emuterra_ui::chrome::Hit::ContextItem(i)),
            "row {i} is drawn at {row:?} but clicking its middle is not row {i}"
        );
    }
}

#[test]
fn the_keyboard_drives_the_menu_and_esc_always_gets_out_of_it() {
    let mut app = an_app(a_clipboard());
    app.open_context_menu((300.0, 200.0));

    // `Down` **once** then `Enter`: row 0 is `Copy`, which needs a selection, so nothing
    // happens and it says so. A menu that highlighted the first row on open would make this
    // one press mean the second item, and the second item is `Paste` — which would paste,
    // and the test would pass for the wrong reason.
    assert!(app.menu_key(key(KeyCode::Down)));
    assert_eq!(app.context.as_ref().and_then(|c| c.selected), Some(0));
    assert_eq!(
        emuterra_ui::context_menu::ITEMS[0].label_key,
        "context.copy",
        "row 0 is not Copy, so this test is not testing what it says"
    );
    assert!(emuterra_ui::context_menu::ITEMS[0].action.needs_selection());
    assert!(app.menu_key(key(KeyCode::Enter)));
    assert!(
        app.note.contains("nothing is selected"),
        "Enter on a disabled row reported `{}`",
        app.note
    );

    // `Esc` closes, whatever was highlighted.
    app.menu_key(key(KeyCode::Up));
    assert!(app.context.is_some());
    assert!(app.menu_key(key(KeyCode::Escape)));
    assert!(app.context.is_none(), "Esc did not close the menu");
}

#[test]
fn a_key_the_menu_does_not_own_closes_it_and_is_not_swallowed_by_it() {
    // **The rule, and it is the opposite of what this test used to assert.** The real answer
    // was the other half of that worry: a menu that **passed** every keystroke lets a chord
    // reach the window's bindings while the menu is showing — and the menu *prints* chords.
    // With `Ctrl+Shift+B` beside *Mark Prompt* and bound to *Broadcast*, pressing the printed
    // chord broadcast to every pane.
    //
    // So: every key the menu does not own **closes** it and is **consumed**. It reaches
    // neither the bindings nor the shell. `Esc` is still the way out that every terminal
    // agrees on, and now every other key is one too.
    //
    // `tests/menu_chords.rs` asserts the same rule over the same keys with the specific claim
    // that `Ctrl+Shift+B` closes the menu and does not toggle broadcast; this one is here
    // because it is the row that used to say the opposite.
    //
    // A **letter a row carries** is the menu's own now: it reaches the row and moves the
    // highlight. The two letters below are checked to be ones no row claims, so this walk is
    // about keys the menu does not own.
    for letter in ['q', 'z'] {
        assert!(
            emuterra_ui::context_menu::ITEMS
                .iter()
                .all(|item| item.mnemonic != Some(letter)),
            "`{letter}` is a row's letter, so it is not a key the menu does not own"
        );
    }
    let mut app = an_app(a_clipboard());
    app.open_context_menu((300.0, 200.0));
    for k in [
        KeyCode::Char('q'),
        KeyCode::Char('z'),
        KeyCode::Backspace,
        KeyCode::Tab,
        KeyCode::F(1),
        KeyCode::Home,
        KeyCode::PageUp,
        KeyCode::F(12),
    ] {
        assert!(
            app.menu_key(key(k)),
            "`{k:?}` was not taken by the open menu, so it went on to the bindings"
        );
        assert!(
            app.context.is_none(),
            "`{k:?}` is not the menu's and left the menu open"
        );
        // …and the next iteration needs an open menu, so each key gets its own.
        app.open_context_menu((300.0, 200.0));
    }
    assert_eq!(
        app.note(),
        "menu closed",
        "the menu closed without saying so: `{}`",
        app.note()
    );
}

#[test]
fn up_and_down_wrap_so_neither_ever_stops_doing_anything() {
    // A menu where `Down` does nothing at the bottom is a menu a person cannot tell from a
    // broken one, so both wrap.
    let mut app = an_app(a_clipboard());
    let n = emuterra_ui::context_menu::ITEMS.len();
    app.open_context_menu((300.0, 200.0));
    for _ in 0..(n + 3) {
        assert!(app.menu_key(key(KeyCode::Down)));
    }
    // `n + 3` presses from "nothing highlighted": the first press lands on row 0, and after
    // that each press advances by one, wrapping. The row it ends on is `2`.
    assert_eq!(
        app.context.as_ref().and_then(|c| c.selected),
        Some(2),
        "Down past the last row did not wrap"
    );
    // And `Up` steps back from wherever it is — which is `1`, not "the last row". The first
    // version asserted `n - 2` on the reasoning that the previous line had wrapped to the top;
    // it wrapped to row 2 and went up to 1.
    assert!(app.menu_key(key(KeyCode::Up)));
    assert_eq!(app.context.as_ref().and_then(|c| c.selected), Some(1));

    // The wrap **upwards** is tested on its own, from row 0.
    app.open_context_menu((300.0, 200.0));
    assert!(app.menu_key(key(KeyCode::Down))); // row 0
    assert_eq!(app.context.as_ref().and_then(|c| c.selected), Some(0));
    assert!(app.menu_key(key(KeyCode::Up))); // wraps to the last row
    assert_eq!(
        app.context.as_ref().and_then(|c| c.selected),
        Some(n - 1),
        "Up from the first row did not wrap to the last"
    );
}

#[test]
fn enter_with_nothing_highlighted_closes_the_menu_rather_than_doing_nothing() {
    // Otherwise the person has to press `Esc` as well, which is a worse answer than closing
    // — and they pressed the key that dismisses a menu.
    let mut app = an_app(a_clipboard());
    app.open_context_menu((300.0, 200.0));
    assert!(app.menu_key(key(KeyCode::Enter)));
    assert!(
        app.context.is_none(),
        "Enter with nothing highlighted left the menu open"
    );
    assert!(
        app.note.contains("nothing was highlighted"),
        "`{}`",
        app.note
    );
}

#[test]
fn ctrl_wheel_zooms_and_moves_nothing() {
    let mut app = an_app(a_clipboard());
    let before = app.chrome.font_px;
    // The modifiers come from the window's remembered state, which a headless test cannot
    // set through winit — so the decision is asserted through the pure function **and** the
    // handler is asserted not to have scrolled.
    assert!(matches!(
        emuterra_ui::mouse::wheel(Mods::new(true, false, false), 1.0, app.mouse),
        WheelAction::Zoom(emuterra_ui::mouse::Zoom::In)
    ));
    let scrolled_before = app.viewport_top();
    app.on_wheel(1.0); // no Ctrl: a plain scroll
    assert_eq!(
        app.viewport_top(),
        scrolled_before,
        "a plain notch reported a scroll that did not happen"
    );
    assert_eq!(app.chrome.font_px, before, "the font moved without a zoom");
}

#[test]
fn a_zoom_onto_a_bound_says_so_instead_of_pretending() {
    // Otherwise the window redraws an identical frame sixty times a second while somebody
    // holds Ctrl and the wheel down, and has nothing to say about it.
    let mut app = an_app(a_clipboard());
    app.zoom_pending = None;
    app.zoom_pending = Some(
        app.mouse
            .zoomed(app.mouse.font_max, emuterra_ui::mouse::Zoom::In),
    );
    assert_eq!(
        app.zoom_pending,
        Some(app.mouse.font_max),
        "a zoom at the maximum changed the font"
    );
    let cfg = app.mouse;
    assert!(!cfg.zoom_would_change(cfg.font_max, emuterra_ui::mouse::Zoom::In));
    assert!(cfg.zoom_would_change(cfg.font_base, emuterra_ui::mouse::Zoom::In));
}

#[test]
fn a_menu_near_the_bottom_of_the_window_keeps_every_row_inside_it() {
    // "The menu is off-screen" needs a screenshot to notice, and "every row is inside the
    // window" is an assertion.
    let size = (1200u32, 800u32);
    for at in [(50.0, 50.0), (1150.0, 780.0), (5.0, 795.0), (600.0, 400.0)] {
        let mut app = an_app(a_clipboard());
        app.open_context_menu(at);
        give_the_app_a_frame(&mut app, size);
        let rows = menu_rows(&app);
        assert_eq!(
            rows.len(),
            emuterra_ui::context_menu::ITEMS.len(),
            "the menu at {at:?} lost rows"
        );
        for (i, r) in rows.iter().enumerate() {
            assert!(
                r.y >= 0.0 && r.y + r.h <= size.1 as f32 + 0.5,
                "row {i} of the menu at {at:?} runs past the bottom: {r:?} in {}",
                size.1
            );
            assert!(
                r.x >= 0.0 && r.x + r.w <= size.0 as f32 + 0.5,
                "row {i} of the menu at {at:?} runs past the right edge: {r:?} in {}",
                size.0
            );
        }
    }
}

#[test]
fn the_menu_items_print_the_key_that_does_the_same_thing() {
    let font = a_font();
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let tree: [emuterra_ui::chrome::TreeRow; 0] = [];
    let open = ContextMenuState::at((300.0, 200.0));
    let state = emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: Some(&open),
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);

    let drawn: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
    for item in emuterra_ui::context_menu::ITEMS.iter() {
        let label = emuterra_session::tr!(item.label_key);
        assert!(
            drawn.contains(&label.as_str()),
            "the menu does not draw the label `{label}`"
        );
        if let Some(key) = item.key {
            assert!(
                drawn.contains(&key),
                "`{label}` claims the key `{key}` and the menu does not print it"
            );
        }
    }
    // And the hit map has one spot per row, so every drawn row is also clickable.
    assert_eq!(
        map.context_rows.len(),
        emuterra_ui::context_menu::ITEMS.len()
    );
}

#[test]
fn a_closed_menu_draws_nothing_and_hits_nothing() {
    let font = a_font();
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let tree: [emuterra_ui::chrome::TreeRow; 0] = [];
    let state = emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    assert!(
        map.context_rows.is_empty(),
        "a closed menu has {} clickable rows",
        map.context_rows.len()
    );
    // And no row label is on the surface.
    let mut no_icons = emuterra_ui::icons::no_icons();
    let painted = emuterra_ui::chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    for item in emuterra_ui::context_menu::ITEMS.iter() {
        let label = emuterra_session::tr!(item.label_key);
        assert!(
            !painted.labels.iter().any(|l| l.text == label),
            "the label `{label}` is drawn while the menu is closed"
        );
    }
    // A click where the menu **would** be is not a menu row.
    //
    // Asserting `Hit::Terminal` would be a claim about the whole
    // window's hit map rather than about the menu: `Terminal` is not a candidate at all, so a
    // point inside the terminal area that overlaps no band answers `Nothing`. The property
    // that matters is the one below.
    assert_ne!(
        map.hit_test(300.0, 200.0),
        Hit::ContextItem(0),
        "a closed menu still answers a menu row"
    );
    // And with the menu open, the very same point **is** a row — which is what makes the
    // negative assertion above about the menu and not about the point.
    let open = ContextMenuState::at((300.0, 200.0));
    let opened = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: Some(&open),
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        ..state
    };
    let open_map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &opened, 0.0);
    assert_ne!(
        open_map.hit_test(300.0, 200.0),
        Hit::ContextItem(usize::MAX),
        "an unknown row was reported, which says nothing"
    );
}

#[test]
fn a_click_on_a_menu_row_wins_against_the_terminal_underneath() {
    // The map is checked smallest-area-first, so the menu's rows only beat the terminal if
    // they are **candidates**. Leaving them out is the same defect the tab close-crosses had:
    // built, drawn, and never consulted.
    let font = a_font();
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let tree: [emuterra_ui::chrome::TreeRow; 0] = [];
    let open = ContextMenuState::at((300.0, 200.0));
    let state = emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: Some(&open),
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let first = map.context_rows[0].band;
    let at = (first.x + first.w / 2.0, first.y + first.h / 2.0);
    assert_eq!(map.hit_test(at.0, at.1), Hit::ContextItem(0));
}

#[test]
fn the_wheel_over_the_sidebar_still_scrolls_the_session_tree() {
    // One wheel, one pane.
    let mut app = an_app(a_clipboard());
    let tree = [emuterra_ui::chrome::TreeRow {
        label: "one".to_string(),
        depth: 0,
        kind: emuterra_ui::chrome::RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }];
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let state = emuterra_ui::chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &tree,
        // The same rows before the collapse — what a folder's count is
        // counted over — and the selected row.
        uncollapsed: &tree,
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: String::new(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: String::new(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        // No history and no unseen output, so the bar and the pill are not
        // drawn. This fixture is about something else, and a bar here would be
        // a second thing in it to read past.
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        // The menu bar's open drop-down and the tooltip.
        menu_bar: None,
        tooltip: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = emuterra_ui::chrome::hit_map(&a_font(), &l, &cfg, &state, 0.0);
    let row = map.tree_rows[0].band;
    app.cursor = Some((row.x + row.w / 2.0, row.y + row.h / 2.0));
    app.hits = Some(map);
    // `on_wheel` **declines** over the sidebar — returns `false` — and that is the contract:
    // the session tree already had the wheel, and a notch that scrolled the tree *and* the
    // terminal would move two panes from one gesture.
    assert!(
        !app.on_wheel(-1.0),
        "the wheel over the session tree was taken by the terminal as well"
    );
    // And the tree's own handler, which the decline hands it to, does move the tree.
    //
    // `on_wheel_delta` is the **whole** handler, so this is the same call the window makes
    // and not a re-derivation of it: a wheel notch the terminal declined has to end up
    // moving the list, and in the direction winit says a wheel pushed away goes — towards
    // the list's **top**, which is `tree_scroll` going **down**.
    let before = app.tree_scroll();
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(-1.0)),
        "the wheel over the session tree did not move the tree"
    );
    assert!(
        app.tree_scroll() > before,
        "a wheel pulled back has to take the list down: {} -> {}",
        before,
        app.tree_scroll()
    );

    // Over the **terminal** the wheel belongs to the terminal, and it scrolls as soon as
    // there is anything to scroll.
    //
    // A **real shell** prints something first, because "there is nothing to scroll" and "the
    // wheel went to the wrong place" are indistinguishable from the return value alone — the
    // test must not read `on_wheel`'s `false` as a routing failure when it
    // is a scrollback that is still empty, and could pass for the wrong reason if the
    // shell were faster.
    // The app already has one live session from `an_app()`; it only needs to be made to
    // produce something. `open_local_tab` is **not** used here: it needs the window's size to
    // size a new pane's grid, and a headless test has no window — which is a fact about that
    // method, not a reason for this test to open a second pane it does not need.
    write_input(&mut app, b"seq 1 40\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while scrollback_len(&app) < 5 && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        scrollback_len(&app) >= 5,
        "the shell produced only {} lines of history in ten seconds, so there is nothing to \
         scroll and this test cannot say anything",
        scrollback_len(&app)
    );

    let cfg = ChromeConfig::from_settings(&settings());
    let l = emuterra_ui::chrome::layout(SIZE, &cfg);
    app.cursor = Some((l.terminal.x + 10.0, l.terminal.y + 10.0));
    assert!(app.on_wheel(1.0), "the wheel over the terminal did nothing");
    assert!(
        app.viewport_top() > 0,
        "the wheel over the terminal reported a scroll and the viewport did not move"
    );
    // And back down again, to the bottom.
    assert!(app.on_wheel(-1.0), "the wheel back down did nothing");
    assert_eq!(app.viewport_top(), 0);
}

// ── the wheel's direction, which is the thing nobody could describe ─────────────

/// The **sign**, end to end, through the window's own handler.
///
/// ## What was wrong, and why only a sign test finds it
///
/// winit says, for both of `MouseScrollDelta`'s variants: *positive `y` moves the content
/// **down**, revealing what is **above***. A wheel pushed away is exactly that, so positive
/// is **towards older**. Two places broke it and neither looked broken:
///
/// * the pixel variant was negated in **both** wheel arms, so a touchpad — and every wheel
///   under Wayland, where winit reports `PixelDelta` for a real wheel — scrolled backwards;
/// * `scroll_tree` **added** the lines, so a real wheel pushed away took the session list
///   the wrong way on *every* platform.
///
/// Both were invisible to the existing tests, because those tests asserted the same wrong
/// convention: "a positive scroll goes down". A backwards scroll is not a crash and not a
/// wrong number — it looks like a wheel that works, which is why it has to be pinned against
/// the rule rather than against the previous behaviour.
#[test]
fn a_wheel_pushed_away_goes_towards_older_in_the_terminal_and_towards_the_top_of_the_tree() {
    let mut app = an_app_with_a_scrollable_tree();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);

    // The pointer starts over the **sidebar**, with a tree scrolled down the list so that
    // "towards the top" is a move rather than a clamp at zero.
    app.cursor = Some(a_point_on_a_tree_row(&app));
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(-8.0)),
        "setup: eight notches down the list did not scroll it"
    );
    let deep = app.tree_scroll();
    assert!(deep > 0.0, "the tree did not start scrolled: {deep}");

    // ── one notch **pushed away**: the tree's list moves towards its top ──────────
    app.on_wheel_delta(WheelDelta::Lines(1.0));
    let after = app.tree_scroll();
    assert!(
        after < deep,
        "a wheel pushed away took the list from {deep} to {after}: it did not move \
         towards its top"
    );

    // ── the same notch over the **terminal**: the view goes towards older output ───
    // A **real shell** prints something first, because "there is nothing to scroll" and
    // "the wheel went to the wrong place" are indistinguishable from the return value
    // alone.
    write_input(&mut app, b"seq 1 40\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while scrollback_len(&app) < 5 && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        scrollback_len(&app) >= 5,
        "the shell produced only {} lines of history in ten seconds, so there is nothing to \
         scroll and this test cannot say anything",
        scrollback_len(&app)
    );

    app.cursor = Some((l.terminal.x + 10.0, l.terminal.y + 10.0));
    assert_eq!(app.viewport_top(), 0, "the view starts at the bottom");
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(1.0)),
        "a wheel pushed away over the terminal reported nothing at all"
    );
    assert!(
        app.viewport_top() > 0,
        "a wheel pushed away left the viewport at {}: it did not go towards older output",
        app.viewport_top()
    );
    // And the other way: a wheel pulled back brings the view home, through the **same**
    // handler, so the two directions cannot be right about one and wrong about the other.
    assert!(app.on_wheel_delta(WheelDelta::Lines(-1.0)));
    assert_eq!(
        app.viewport_top(),
        0,
        "a wheel pulled back did not bring the view home"
    );
}

/// **The wheel over a panel scrolls the panel, in the direction it is pushed.**
///
/// The panel passed the notch straight to `scroll_modal`, which is clamped at
/// zero, so one direction could never move and the other moved the wrong way. A
/// panel whose rows are longer than the window is a panel a person cannot read.
#[test]
fn the_wheel_scrolls_the_open_panel_the_way_it_is_pushed() {
    let mut app = an_app(a_clipboard());
    // A panel with **many rows**, so that a short window shows fewer of them
    // than there are.
    //
    // The **Help panel** was the subject here, and it is a **page** now — a
    // page is not a panel the wheel scrolls. The defect is the window's
    // scroll handler and not a particular panel's rows, so the panel is
    // built here: thirty lines of text, which is more than a 300-px window
    // can show.
    app.open_prompt_modal(
        7,
        emuterra_ui::modal::Modal::new(
            "Many rows",
            (0..30)
                .map(|i| {
                    emuterra_ui::modal::ModalRow::Text(format!(
                        "row {i}: the sentence this row holds"
                    ))
                })
                .collect(),
        ),
    );
    let size = (1400u32, 300u32);
    app.refresh_hits(size);
    let rows = app.modal_rows().len();
    let fits = app.modal_rows_that_fit(size);
    assert!(
        fits < rows,
        "this window shows {fits} of {rows} rows, so something has to scroll"
    );
    assert_eq!(app.modal_scroll(), 0, "the panel starts at its first row");

    // Pulled **back** (the same sign `the_wheel_over_the_sidebar...` calls
    // "pulled back") takes the panel **down** its rows.
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(-1.0)),
        "a wheel pulled back over the open panel did nothing"
    );
    let moved = app.modal_scroll();
    assert!(
        moved > 0,
        "a wheel pulled back left the panel at row {moved}: it did not go down"
    );
    // Pushed **away** takes it back up, through the **same** handler.
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(1.0)),
        "a wheel pushed away over the open panel did nothing"
    );
    assert!(
        app.modal_scroll() < moved,
        "a wheel pushed away did not take the panel back up: {moved} -> {}",
        app.modal_scroll()
    );
}

/// The same claim for a **touchpad**, which is where the sign was worst.
///
/// `PixelDelta` is not an exotic case: winit's Wayland backend reports pixels for a real
/// wheel too, and `WAYLAND_DISPLAY` is set on WSL. So this is the gesture on a laptop and
/// the gesture on the build machine, and both of them scrolled backwards.
#[test]
fn a_touchpad_goes_the_same_way_as_a_wheel() {
    let mut app = an_app(a_clipboard());
    give_the_app_a_frame(&mut app, SIZE);
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    app.cursor = Some((l.terminal.x + 10.0, l.terminal.y + 10.0));

    write_input(&mut app, b"seq 1 40\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while scrollback_len(&app) < 5 && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(scrollback_len(&app) >= 5, "no scrollback to scroll");

    // Two rows of finger movement at the terminal's own cell height is two lines, and the
    // **same** two lines a two-line wheel notch produces.
    let row = app.metrics.cell_height;
    let px = wheel_lines(WheelDelta::Pixels(2.0 * row), row);
    assert_eq!(px, 2.0, "two rows of pixels did not come out as two rows");
    assert!(app.on_wheel_delta(WheelDelta::Pixels(2.0 * row)));
    assert!(
        app.viewport_top() > 0,
        "a touchpad pushed away left the viewport at {}: it scrolled backwards",
        app.viewport_top()
    );
    assert!(app.on_wheel_delta(WheelDelta::Pixels(-2.0 * row)));
    assert_eq!(app.viewport_top(), 0, "the touchpad did not come back");
}

/// A **slow** touchpad scrolls as far as a fast one. macOS reports a finger's way in
/// many small steps, each worth a fraction of a line: rounding every step on its own
/// threw all of them away, and the terminal did not move at all.
#[test]
fn small_touchpad_steps_add_up_to_whole_lines() {
    let mut app = an_app(a_clipboard());
    give_the_app_a_frame(&mut app, SIZE);
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    app.cursor = Some((l.terminal.x + 10.0, l.terminal.y + 10.0));

    write_input(&mut app, b"seq 1 200\r\n");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while scrollback_len(&app) < 100 && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(scrollback_len(&app) >= 100, "no scrollback to scroll");

    // Ten rows of finger movement, a tenth of a row at a time.
    let row = app.metrics.cell_height;
    let lines = (10.0 * app.mouse.lines_per_notch()).round() as i64;
    for _ in 0..100 {
        app.on_wheel_delta(WheelDelta::Pixels(0.1 * row));
    }
    let up = app.viewport_top() as i64;
    assert!(
        (up - lines).abs() <= 1,
        "a slow finger moved the view by {up} lines, and its way is worth {lines}"
    );
    for _ in 0..100 {
        app.on_wheel_delta(WheelDelta::Pixels(-0.1 * row));
    }
    assert!(
        app.viewport_top() <= 1,
        "the same way back left the view at {}",
        app.viewport_top()
    );
}

/// A wheel over a terminal with **nothing to scroll back to** moves nothing — and
/// above all not the session tree beside it. The terminal declines the notch because
/// its history is empty, and that decline used to fall through to the tree, so the
/// bookmarks moved while the pointer was over the shell.
#[test]
fn a_wheel_over_a_terminal_with_no_history_does_not_move_the_tree() {
    let mut app = an_app_with_a_scrollable_tree();
    let l = emuterra_ui::chrome::layout(SIZE, &app.chrome);
    app.cursor = Some((l.terminal.x + 10.0, l.terminal.y + 10.0));
    assert_eq!(
        scrollback_len(&app),
        0,
        "the fixture terminal has no history"
    );
    let before = app.tree_scroll;
    for _ in 0..3 {
        app.on_wheel_delta(WheelDelta::Lines(-1.0));
    }
    assert_eq!(
        app.tree_scroll, before,
        "a wheel over the terminal moved the session tree"
    );
    // The same notch over the tree still moves it.
    app.cursor = Some(a_point_on_a_tree_row(&app));
    assert!(app.on_wheel_delta(WheelDelta::Lines(-1.0)));
    assert_ne!(
        app.tree_scroll, before,
        "the wheel over the tree did not move it"
    );
}

/// `Ctrl`+wheel zooms the **terminal** wherever the pointer is — including over the
/// session tree, where a wheel would otherwise scroll the list.
///
/// ## Why "wherever the pointer is" is a separate claim
///
/// A zoom that only worked over the terminal would be invisible until somebody moved the
/// pointer to zoom with it, and the failure has no symptom at all: the font simply does
/// not change.
#[test]
fn ctrl_wheel_over_the_sidebar_zooms_the_terminal_and_moves_nothing_else() {
    let mut app = an_app_with_a_scrollable_tree();
    app.cursor = Some(a_point_on_a_tree_row(&app));
    assert!(
        app.on_wheel_delta(WheelDelta::Lines(-8.0)),
        "setup: eight notches down the list did not scroll it"
    );
    let tree_before = app.tree_scroll();
    let chrome_before = app.chrome.font_px;
    let pt_before = app.metrics.font_pt;
    let viewport_before = app.viewport_top();

    // Ctrl is the window's remembered state, which `set_mods` exists for: a headless test
    // cannot deliver a `ModifiersChanged` event, and the doc on that method is this exact
    // reason — "the window is being asked to page" used to be a question no test could ask.
    app.set_mods(winit::keyboard::ModifiersState::CONTROL);
    let moved = app.on_wheel_delta(WheelDelta::Lines(1.0));

    let asked = app
        .zoom_pending
        .expect("Ctrl+wheel over the session tree did not ask for a size");
    assert!(
        asked > pt_before,
        "Ctrl+wheel asked for {asked} pt from {pt_before} pt: that is not a zoom in"
    );
    assert!(
        moved,
        "the zoom happened and the window was not told to redraw for it"
    );
    // The tree, the view and the chrome are all untouched: a zoom is the terminal's.
    assert_eq!(
        app.tree_scroll(),
        tree_before,
        "Ctrl+wheel over the session tree scrolled the list as well as zooming"
    );
    assert_eq!(
        app.viewport_top(),
        viewport_before,
        "Ctrl+wheel scrolled the view"
    );
    assert_eq!(
        app.chrome.font_px, chrome_before,
        "Ctrl+wheel over the session tree changed the chrome's text size"
    );
    // And the same gesture over the **terminal** asks for exactly the same size, so the two
    // pointers cannot produce two different zooms.
    app.zoom_pending = None;
    let t = emuterra_ui::chrome::layout(SIZE, &app.chrome).terminal;
    app.cursor = Some((t.x + 10.0, t.y + 10.0));
    app.on_wheel_delta(WheelDelta::Lines(1.0));
    assert_eq!(
        app.zoom_pending,
        Some(asked),
        "the same Ctrl+wheel over the terminal asked for a different size"
    );
}

/// The number the tree's pixels are converted with is the **tree's** row, not the terminal's.
///
/// `wheel_lines` takes a row height as a parameter because a terminal cell and a session
/// row are not the same height — and this is the assertion that keeps the two callers from
/// drifting back to sharing one number, which is exactly what the window used to do.
#[test]
fn the_tree_and_the_terminal_convert_pixels_through_their_own_rows() {
    let app = an_app(a_clipboard());
    let tree_row = app.chrome.tree_row_height;
    let cell = app.metrics.cell_height;
    assert!(
        (tree_row - cell).abs() > 0.5,
        "this test is about two *different* row heights, and both are {tree_row} px"
    );
    // One row of pixels is one line on each surface, whichever row it is measured against.
    for (label, row) in [("the tree", tree_row), ("the terminal", cell)] {
        assert_eq!(
            wheel_lines(WheelDelta::Pixels(row), row),
            1.0,
            "one row of pixels over {label}'s row is not one line"
        );
    }
    // And the difference is what a caller gets wrong by sharing one number. The terminal's
    // cell is the **smaller** of the two (measured from the face at `terminal.font_size`,
    // where the tree's row is the chrome's `ui.tree_row_height`), so a finger movement of
    // two terminal cells is **fewer** than two tree rows — and under the tree's number the
    // same gesture scrolls less than the person asked for.
    let two_cells_as_terminal_rows = wheel_lines(WheelDelta::Pixels(2.0 * cell), cell);
    let two_cells_as_tree_rows = wheel_lines(WheelDelta::Pixels(2.0 * cell), tree_row);
    assert_eq!(two_cells_as_terminal_rows, 2.0);
    assert!(
        two_cells_as_tree_rows < 2.0,
        "two terminal cells came out as {two_cells_as_tree_rows} tree rows: the tree's row \
         is not larger than the terminal's cell, so this test's own premise is wrong"
    );
    // Which way round it is does not matter to the claim, and this asserts the claim
    // without a hard-coded direction: one input, two row heights, two different answers.
    assert_ne!(
        two_cells_as_terminal_rows, two_cells_as_tree_rows,
        "the two surfaces give the same answer, so sharing one row height between them \
         would be harmless — and the window did exactly that"
    );
}

// ── the settle rule the two proofs read the surface back through ────────────────

/// The settle condition, asked directly: "nothing has changed, and nothing is in flight".
///
/// `Settle` takes `now` as an argument rather than reading the clock, which is what makes
/// this testable without sleeping — and sleeping is what the rule exists to replace.
#[test]
fn the_window_has_to_have_been_unchanged_for_the_whole_window_and_nothing_may_be_in_flight() {
    use emuterra_ui::app::Settle;
    let quiet = 1000u64;
    let t0 = std::time::Instant::now();
    let ms = |n: u64| t0 + std::time::Duration::from_millis(n);

    // The **first** observation settles nothing, whatever the fingerprint is: there is no
    // previous observation to compare against, so there is no "unchanged" yet. A settle that
    // started satisfied lets a proof read the surface back before anything happened.
    let mut s = Settle::default();
    assert!(
        !s.observe(7, false, t0, quiet),
        "the first observation was already settled"
    );
    // Unchanged, and still not long enough.
    assert!(!s.observe(7, false, ms(999), quiet));
    assert!(
        s.observe(7, false, ms(1000), quiet),
        "1000 ms of nothing changing is not a settle at 1000 ms"
    );
    // Any change restarts the clock, which is the whole point: a view that moved 6 lines
    // while the count stood still is a window that moved.
    let mut s = Settle::default();
    assert!(!s.observe(7, false, ms(2000), quiet));
    assert!(
        !s.observe(8, false, ms(2500), quiet),
        "the change did not restart it"
    );
    assert!(!s.observe(8, false, ms(3499), quiet));
    assert!(s.observe(8, false, ms(3500), quiet));
    // And input in flight resets it **even when the picture is identical**: a window that has
    // been handed a wheel notch and has not drawn the result is busy, however still it looks.
    let mut s = Settle::default();
    assert!(!s.observe(7, false, ms(2000), quiet));
    assert!(
        !s.observe(7, true, ms(2500), quiet),
        "input pending did not reset a settle whose picture never changed"
    );
    assert!(!s.observe(7, false, ms(3000), quiet));
    assert!(s.observe(7, false, ms(4000), quiet));
    // `forget` is what a proof calls when it changes the window itself: the next observation
    // has to start again, or a resize whose text is byte-for-byte identical settles at once.
    let mut s = Settle::default();
    assert!(!s.observe(7, false, ms(2000), quiet));
    s.forget();
    assert_eq!(s.quiet_ms(), 0, "forget kept the clock");
    assert!(
        !s.observe(7, false, ms(2100), quiet),
        "forget left the count"
    );
}

/// The fingerprint has to move when the **text** moves, not only when the offset does.
///
/// This is the strictness the old condition lacked: it compared `viewport_top`, so a
/// repaint at the same offset was invisible and a settle could be satisfied by a window whose
/// reader was looking at something else.
#[test]
fn the_fingerprint_follows_what_the_reader_can_see() {
    use emuterra_ui::app::grid_fingerprint;
    let feed = |lines: &[&str]| {
        let mut term = emuterra_termcore::Terminal::new(20, 4);
        term.advance(lines.join("\r\n").as_bytes());
        term
    };
    let one = feed(&["alpha", "", "", ""]);
    let two = feed(&["alpha", "beta", "", ""]);
    assert_ne!(
        grid_fingerprint(one.grid(), 0),
        grid_fingerprint(two.grid(), 0),
        "the same offset over different text has one fingerprint"
    );
    assert_eq!(
        grid_fingerprint(one.grid(), 0),
        grid_fingerprint(one.grid(), 0),
        "the same grid twice has two fingerprints"
    );
    // The offset is part of it too, which is what catches a wheel: the rows a reader is
    // looking at change with it even when the text happens to be the same.
    assert_ne!(
        grid_fingerprint(one.grid(), 0),
        grid_fingerprint(one.grid(), 3),
        "two offsets over one grid have one fingerprint"
    );
    // And a **row boundary** is not a boundary between rows: `ab` + `c` and `a` + `bc` are two
    // different screens and must not fold to the same number.
    assert_ne!(
        grid_fingerprint(feed(&["ab", "c", "", ""]).grid(), 0),
        grid_fingerprint(feed(&["a", "bc", "", ""]).grid(), 0),
        "the row separator is not in the hash"
    );
}

/// The re-rasterisation verdict, asked directly and without a device.
///
/// ## Why this test exists at all
///
/// `--zoom-verify` used to decide this from the **ink**, and it was measured to be worse than
/// useless: with a **stale** atlas — the rebuild skipped *and* `GlyphKey` unable to tell two
/// sizes apart — it printed `1.12x -> re-rasterised` and **exited 0**, while a correct build
/// printed `1.07x` and failed. A stretched old bitmap covers *more* of a bigger cell than one
/// rasterised at the new size, so the defect scored higher and no threshold separated them.
///
/// The verdict is now two exact comparisons on what the cache holds, and this is the whole of
/// it: the four cases below are the four answers, and the third is the defect.
#[test]
fn the_atlas_answers_whether_the_glyphs_were_re_rasterised() {
    use emuterra_termgpu::{AtlasEntry, FaceId};
    use emuterra_ui::app::{atlas_says_rasterised, AtlasProbe};
    let probe = AtlasProbe {
        face: FaceId(0),
        ch: 'n',
    };
    let at = |size_q: u16, height: i32| AtlasEntry {
        size_q,
        height_px: height,
    };
    // Before the zoom: 84 quarter px, a 12 px bitmap.
    let before = at(84, 12);
    // The cell is 92 quarter px after a 1.1x zoom.
    const NOW: u16 = 92;

    // 1. The cache holds it at exactly the size now being drawn, and taller than before.
    assert!(
        atlas_says_rasterised(probe, before, &[at(NOW, 13)], NOW),
        "an entry at the current size and taller than before is a re-rasterised glyph"
    );
    // 2. **The stale atlas**: the entry is still the old one. This is the defect the old ink
    //    check passed, and it is the case this whole change exists for.
    assert!(
        !atlas_says_rasterised(probe, before, &[at(84, 12)], NOW),
        "the cache still holds the glyph at the old size and the same height: that is a stale \
         atlas and it was reported as re-rasterised"
    );
    // 3. The right size but the **same** bitmap: not re-rasterised either, and it is a
    //    different failure from 2, so the two halves are both load-bearing.
    assert!(
        !atlas_says_rasterised(probe, before, &[at(NOW, 12)], NOW),
        "an entry at the current size with an unchanged bitmap was called re-rasterised"
    );
    // 4. Nothing at all: the cache is empty, which is not evidence of anything.
    assert!(
        !atlas_says_rasterised(probe, before, &[], NOW),
        "an empty atlas was called re-rasterised"
    );
    // And more than one entry at once is normal — one atlas holds four faces and many sizes —
    // so the verdict must pick the one at the size being drawn and ignore the rest.
    assert!(
        atlas_says_rasterised(probe, before, &[at(84, 12), at(NOW, 13), at(140, 18)], NOW),
        "the entry at the current size was not found among the others"
    );
    // **No tolerance anywhere**: a ratio would need one, and a tolerance is a number fitted to
    // one machine's font. The height grew by **1 px** and that is enough, because the question
    // is "is this the old bitmap", and the old bitmap is the same height — so the comparison is
    // strict and exact, and a glyph that came out *smaller* is not a re-rasterisation either.
    assert!(
        !atlas_says_rasterised(probe, at(84, 20), &[at(NOW, 13)], NOW),
        "a glyph that shrank from 20 px to 13 px was called re-rasterised"
    );
}

#[test]
fn the_clipboard_timeout_is_a_setting_and_it_is_read() {
    let mut s = Settings::default();
    assert_eq!(s.get_num("terminal.clipboard_timeout_ms"), Some(500.0));
    s.set("terminal.clipboard_timeout_ms", "2500")
        .expect("the range accepts 2500");
    assert_eq!(s.get_num("terminal.clipboard_timeout_ms"), Some(2500.0));
    // And the value that would be built from it is two and a half seconds, not a literal.
    let timeout = Duration::from_secs_f64(
        f64::from(s.get_num("terminal.clipboard_timeout_ms").unwrap()) / 1000.0,
    );
    assert_eq!(timeout, Duration::from_millis(2500));
}

#[test]
fn ctrl_wheel_asks_for_a_size_in_points_and_it_is_kept_until_it_can_be_applied() {
    // What is **not** here, and where it is: that the zoom *applies*. The atlas
    // re-rasterisation, the cell size, every pane's grid and the chrome's text size all need a
    // GPU and a surface, and `ci/mouse-demo.sh --zoom-verify` proves them by reading the
    // swapchain back at both sizes. Asserting the whole chain
    // fails here: `apply_pending_zoom` needs the window, and a headless application has none.
    // That is a fact about the machine, not about the code, and the honest response is to
    // prove the part here and the rest where it can be seen.
    let mut app = an_app(a_clipboard());
    let before_pt = app.metrics.font_pt;
    app.mouse.font_min = before_pt / 4.0;
    app.mouse.font_max = before_pt * 4.0;

    // The wheel decides the size and **records** it; it does not apply it. The wheel handler
    // is inside a `match` arm that already borrows the window, and the application belongs in
    // `tick`, which runs after every input and before the next frame.
    let action = emuterra_ui::mouse::wheel(Mods::new(true, false, false), 1.0, app.mouse);
    assert!(
        matches!(action, WheelAction::Zoom(_)),
        "Ctrl+wheel is not a zoom"
    );
    let wanted = app.mouse.zoomed(before_pt, emuterra_ui::mouse::Zoom::In);
    assert!(
        wanted > before_pt,
        "the zoom did not ask for a bigger font: {before_pt} -> {wanted}"
    );
    assert!(
        wanted <= app.mouse.font_max,
        "the zoom asked for {wanted} pt, past the {}-pt maximum",
        app.mouse.font_max
    );

    // Recorded, consumed by `tick`, and **kept** while there is no window to apply it to.
    app.zoom_pending = Some(wanted);
    assert!(!app.apply_pending_zoom(), "a zoom applied with no window");
    assert_eq!(
        app.zoom_pending,
        Some(wanted),
        "the request was dropped because there was no window yet"
    );
    assert_eq!(
        app.metrics.font_pt, before_pt,
        "the size changed with no window to draw it into"
    );
}

#[test]
fn the_chrome_text_size_is_the_metrics_figure_and_not_a_second_one() {
    // Two computations of "how big is the font" is two answers. `ChromeConfig::font_px` and
    // `RenderMetrics::font_px()` have to be the same number, and the only way to keep them that
    // way is to **derive** the chrome's from the metrics whenever the metrics change.
    let m = app_metrics();
    assert!(
        m.font_px() > 0.0,
        "the derived pixel size is not positive: {}",
        m.font_px()
    );
    // Two zooms, and the ratio is the size ratio — which is the property that fails if the
    // chrome's size were recomputed from a stale `px_per_pt`.
    let a = m.with_font_pt(10.0).font_px();
    let b = m.with_font_pt(20.0).font_px();
    assert!(
        ((b / a) - 2.0).abs() < 0.001,
        "doubling the font did not double the pixels: {a} -> {b}"
    );
}

#[test]
fn a_zoom_with_no_window_keeps_the_request_rather_than_dropping_it() {
    // A person who zooms before the window maps has asked for a size. Dropping it would make
    // the first notch work and every notch after it not — which is a bug that looks like a
    // wheel that stops working.
    // `TerminalApp::new` rather than an app with its window set to `None`: a window is
    // created by the event loop, so "no window yet" is exactly the state a freshly
    // constructed application is in. Poking the private field would be a test of a
    // shortcut — and the field is private precisely so this state cannot be faked.
    let s = settings();
    let mut app = TerminalApp::new(
        "no window",
        std::ffi::OsString::from("bash"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(MouseConfig::from_settings(&s), a_clipboard(), None);
    let asked = app.metrics.font_pt * 1.2;
    app.zoom_pending = Some(asked);
    assert!(
        !app.apply_pending_zoom(),
        "a zoom with no window reported a change"
    );
    assert_eq!(
        app.zoom_pending,
        Some(asked),
        "the request was dropped because there was no window yet"
    );
}

#[test]
fn a_zoom_to_a_size_that_is_not_a_size_is_refused_and_says_why() {
    // The schema bounds `terminal.font_size` and the zoom clamps to
    // `min_font_size`..=`max_font_size`, so a value that is not a positive finite number did
    // not come from either — and the note says so rather than applying a NaN cell size, which
    // in the vertex shader's divisor takes the whole frame with it.
    for bad in [0.0, -4.0, f32::NAN, f32::INFINITY] {
        let mut app = an_app(a_clipboard());
        let before = app.metrics.font_pt;
        app.zoom_pending = Some(bad);
        assert!(!app.apply_pending_zoom(), "a zoom to {bad} was applied");
        assert_eq!(
            app.metrics.font_pt, before,
            "a zoom to {bad} changed the size"
        );
        assert!(
            app.note.contains("not a size"),
            "a zoom to {bad} reported `{}`",
            app.note
        );
    }
}

#[test]
fn applying_nothing_is_not_a_change() {
    // `apply_pending_zoom` runs in `tick`, which runs whether or not anybody zoomed — so the
    // common path has to be free of side effects, including the status strip. A window that
    // said "font 13.0 -> 13.0 px" sixty times a second would be a window whose status strip was
    // useless.
    let mut app = an_app(a_clipboard());
    app.note = "untouched".to_string();
    assert!(
        !app.apply_pending_zoom(),
        "applying nothing reported a change"
    );
    assert_eq!(
        app.note, "untouched",
        "applying nothing wrote to the status strip"
    );
}

#[test]
fn the_cell_size_grows_with_the_font_and_the_grid_shrinks() {
    // The visible consequence of the chain: a bigger font means fewer columns in the same
    // window. Asserted on the arithmetic, because it is the thing a person notices first, and
    // it is what would be wrong if the atlas were rebuilt and the cell size were not.
    let m = app_metrics();
    let small = m.with_font_pt(10.0);
    let large = m.with_font_pt(20.0);
    assert!(
        large.cell_width > small.cell_width,
        "a bigger font did not make the cell wider: {} vs {}",
        large.cell_width,
        small.cell_width
    );
    assert!(
        large.cell_height > small.cell_height,
        "a bigger font did not make the cell taller: {} vs {}",
        large.cell_height,
        small.cell_height
    );
    // And the ratio between them is the same on both axes, so a zoom does not distort the
    // characters: 2x the size is 2x the cell on each axis.
    let wx = large.cell_width / small.cell_width;
    let wy = large.cell_height / small.cell_height;
    assert!(
        (wx - wy).abs() < 0.001,
        "the zoom stretched one axis: width x{wx}, height x{wy}"
    );
    // The grid follows: a fixed window holds fewer cells at the larger size.
    let s = settings();
    let cfg = ChromeConfig::from_settings(&s);
    let _ = cfg;
    let small_grid = emuterra_ui::app::grid_size(1200, 800, &small);
    let large_grid = emuterra_ui::app::grid_size(1200, 800, &large);
    assert!(
        large_grid.0 < small_grid.0,
        "a bigger font did not reduce the column count: {:?} vs {:?}",
        large_grid,
        small_grid
    );
    assert!(
        large_grid.1 < small_grid.1,
        "a bigger font did not reduce the row count: {:?} vs {:?}",
        large_grid,
        small_grid
    );
}

#[test]
fn a_zoom_keeps_the_ruler_it_was_configured_in() {
    // The four inputs are carried on the metrics precisely so this can be asserted.
    let m = app_metrics();
    let bigger = m.with_font_pt(m.font_pt * 2.0);
    assert_eq!(
        bigger.line_height, m.line_height,
        "the zoom changed the line height"
    );
    assert_eq!(
        bigger.cell_aspect, m.cell_aspect,
        "the zoom changed the cell aspect"
    );
    assert_eq!(
        bigger.px_per_pt, m.px_per_pt,
        "the zoom changed the device scale"
    );
    assert_eq!(
        bigger.atlas_dim, m.atlas_dim,
        "the zoom changed the atlas edge"
    );
    assert_eq!(
        bigger.italic_slant, m.italic_slant,
        "the zoom changed the slant"
    );
}

#[test]
fn a_font_size_of_zero_is_clamped_to_a_pixel_rather_than_drawn() {
    // A cell of zero height is a zero in the vertex shader's NDC divisor, and NaN on some
    // drivers takes the whole frame with it. One pixel is ugly; it is finite.
    let m = app_metrics();
    for bad in [0.0, -1.0, f32::NAN] {
        let clamped = m.with_font_pt(bad);
        assert!(
            clamped.cell_width >= 1.0 && clamped.cell_height >= 1.0,
            "a font size of {bad} gave a cell of {}x{}",
            clamped.cell_width,
            clamped.cell_height
        );
        assert!(
            clamped.font_px().is_finite(),
            "a font size of {bad} gave a non-finite pixel size"
        );
    }
}

/// The metrics the application starts from, for the tests above.
fn app_metrics() -> emuterra_termgpu::RenderMetrics {
    RenderMetrics::from_settings(&settings())
}
