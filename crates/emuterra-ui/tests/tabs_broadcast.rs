//! The **broadcast's selection** across tabs.
//!
//! *"Broadcast preko tabova i view-ova … da mogu da odaberem aktivne tabove"*.
//!
//! * every tab is selected when it opens, so the default is the old "every pane";
//! * a deselected tab receives **nothing**, not even when its pane is the focused one;
//! * the selection follows a close, so the numbers keep naming the same sessions.
//!
//! The shells are **real** (`Session::spawn_local`), so "did this reach that pane" is
//! answered by the pane's own grid rather than by a mock — the same rule
//! `tests/window_features.rs`'s broadcast tests follow.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::context_menu::{ContextAction, Rows};
use std::time::{Duration, Instant};

/// The window the geometry is measured in: the screenshot size.
const WINDOW: (u32, u32) = (816, 639);

fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application with **one** local shell in **one** tab, with one frame drawn.
fn an_app() -> TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    );
    app.refresh_hits(WINDOW);
    app
}

/// `Ctrl+Shift+B`, the schema's `terminal.broadcast_key`.
fn broadcast_chord() -> Key {
    let mut mods = winit::keyboard::ModifiersState::empty();
    mods.insert(winit::keyboard::ModifiersState::CONTROL);
    mods.insert(winit::keyboard::ModifiersState::SHIFT);
    emuterra_ui::app::key_from(winit::keyboard::Key::Character("b".into()), mods)
}

fn press_and_apply(app: &mut TerminalApp, key: Key) {
    if let Some(action) = app.press(key) {
        app.apply(action);
    }
}

/// Gives `pane` `deadline`'s worth of turns to print `text`, and says whether it did.
fn pane_prints(app: &mut TerminalApp, pane: usize, text: &str, deadline: Duration) -> bool {
    let until = Instant::now() + deadline;
    while Instant::now() < until {
        app.tick();
        if app.pane_contains(pane, text) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn write(app: &mut TerminalApp, text: &str) {
    crate::shell_ready::wait_for_shell_ready("all local tab shells", || {
        app.tick();
        (0..app.pane_count()).all(|pane| app.pane_has_output(pane))
    });
    app.apply(Action::Write(text.as_bytes().to_vec()));
}

/// **Two tabs, both selected by default, and both shells receive** the keystroke.
#[test]
fn two_tabs_are_selected_and_both_shells_receive() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    assert_eq!(
        app.broadcast_tabs(),
        vec![0, 1],
        "a new tab is selected, so the default is every tab"
    );

    press_and_apply(&mut app, broadcast_chord());
    assert!(app.broadcast_is_on(), "the chord turned the broadcast on");
    assert_eq!(
        app.write_targets_for(b"echo BOTH-TABS\r"),
        vec![0, 1],
        "both tabs' panes are written to, in strip order"
    );

    write(&mut app, "echo BOTH-TABS\r");
    let deadline = Duration::from_secs(20);
    for pane in [0usize, 1] {
        assert!(
            pane_prints(&mut app, pane, "BOTH-TABS", deadline),
            "pane {pane} never printed the broadcast command"
        );
    }
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(2),
        "the status counts the panes that will receive"
    );
}

/// **A deselected tab receives nothing** — when the source is an **included** tab.
///
/// So the excluded tab is silent when the keystroke comes from a tab that is in the
/// selection.
#[test]
fn a_deselected_tab_receives_no_key() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    assert_eq!(
        app.toggle_broadcast_tab(0),
        Some(false),
        "the first tab was deselected"
    );
    // The **included** second tab is the one the keyboard is in.
    assert_eq!(
        app.active_tab(),
        usize::from(app.home_tab()) + 1,
        "the keyboard is in the included tab"
    );

    press_and_apply(&mut app, broadcast_chord());
    assert_eq!(
        app.write_targets_for(b"echo ONLY-SECOND\r"),
        vec![1],
        "only the selected tab's pane is written to"
    );
    write(&mut app, "echo ONLY-SECOND\r");
    let deadline = Duration::from_secs(20);
    assert!(
        pane_prints(&mut app, 1, "ONLY-SECOND", deadline),
        "the selected pane printed the command"
    );
    // Give the other shell the same time to show it, and check it did not: a shell
    // that received the bytes would have echoed them by now.
    std::thread::sleep(Duration::from_millis(200));
    app.tick();
    assert!(
        !app.pane_contains(0, "ONLY-SECOND"),
        "a deselected tab received a keystroke"
    );
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(1),
        "the bar counts the one tab the keystroke reaches"
    );
}

/// **Typing in the deselected tab reaches it and the selected ones** — the source
/// is always a target.
///
/// This is the mirror of `a_deselected_tab_receives_no_key`: an exclusion is about
/// *other* tiles, never about the tile a person is typing in — a tile nobody can
/// type into would be a tile that looks live and is not.
#[test]
fn typing_in_the_deselected_tab_reaches_it_and_the_selected_one() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    assert_eq!(
        app.toggle_broadcast_tab(0),
        Some(false),
        "the first tab was deselected"
    );
    // Go **back** to the deselected tab: it is the source of the keystroke. The
    // strip's index is one past Home's when Home is on.
    let home = usize::from(app.home_tab());
    assert!(app.select_tab(home), "the deselected tab is showing");
    press_and_apply(&mut app, broadcast_chord());
    assert!(app.broadcast_is_on());

    let mut targets = app.write_targets_for(b"x");
    targets.sort_unstable();
    assert_eq!(
        targets,
        vec![0, 1],
        "the source and the selected tab, in either order"
    );
    assert!(
        app.note().contains("BROADCAST: 2 tabs"),
        "the note counts the sessions reached, source included: {}",
        app.note()
    );
    assert_eq!(app.status_strip("12:00").broadcast, Some(2));

    // On two real shells: both print the command — the deselected source first.
    write(&mut app, "echo FROM-EXCLUDED\r");
    let deadline = Duration::from_secs(20);
    for pane in [0usize, 1] {
        assert!(
            pane_prints(&mut app, pane, "FROM-EXCLUDED", deadline),
            "pane {pane} never printed the command typed in the deselected tab"
        );
    }
}

/// **`Ctrl+C` is still the focused pane's alone** — the exception survives the
/// selection.
#[test]
fn the_interrupt_goes_to_the_focused_pane_only() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    press_and_apply(&mut app, broadcast_chord());
    assert_eq!(
        app.write_targets_for(b"\x03"),
        vec![1],
        "Ctrl+C goes to the focused pane and nowhere else"
    );
    assert_eq!(
        app.write_targets_for(b"\x04"),
        vec![0, 1],
        "and the exception is the interrupt and not every control character"
    );
}

/// **A tab that closes leaves the set**, and every tab behind it shifts down.
#[test]
fn a_closed_selected_tab_is_removed_and_the_numbers_follow() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    assert!(app.open_local_tab(), "a third tab opened");
    // Set {0, 2}: the middle tab is not selected.
    assert_eq!(app.toggle_broadcast_tab(1), Some(false));
    assert_eq!(app.broadcast_tabs(), vec![0, 2]);

    // Close the **first** tab: its pane is the only pane of tab 0.
    assert!(app.close_pane(0), "the first tab closed with its last pane");
    assert_eq!(
        app.broadcast_tabs(),
        vec![1],
        "the old tab 2 is the new tab 1, and the old tab 1 is gone from the set"
    );
    assert!(
        app.broadcast_tab_selected(1),
        "the surviving selected tab is the one that used to be third"
    );
    assert!(
        !app.broadcast_tab_selected(0),
        "the tab that was deselected is still deselected"
    );
}

/// **The right-click menu toggles exactly one tab**, and its marker follows.
#[test]
fn the_tab_menu_toggles_exactly_one_tab_and_the_dot_follows() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    app.refresh_hits(WINDOW);
    // Home is the first tab when `ui.home_tab` is on (its default), so the first
    // **session** tab is strip index 1.
    let home = usize::from(app.home_tab());

    // The dot is on for both tabs before the menu opens, and both are selected.
    let titles = app.tab_titles();
    assert!(titles[home].broadcast, "the first tab's dot is on");
    assert!(titles[home + 1].broadcast, "the second tab's dot is on");

    assert!(app.open_tab_menu(home), "the first session tab has a menu");
    assert_eq!(
        app.context.as_ref().map(|open| open.rows),
        Some(Rows::Tab),
        "a right click on a tab opens the tab's own menu"
    );
    let open = app.context.as_ref().expect("the menu is open");
    assert!(
        open.is_checked(0),
        "the broadcast row is ticked because the tab is selected"
    );
    assert_eq!(
        open.rows.items()[0].label_key,
        "context.broadcast-to-this-tab",
        "the first row is the toggle"
    );

    // Click the row, the way a person does.
    let map = app.refresh_hits(WINDOW);
    let row = map
        .context_rows
        .iter()
        .find(|s| s.hit == Hit::ContextItem(0))
        .expect("the row is a target")
        .band;
    assert!(
        app.menu_click((row.x + row.w * 0.5, row.y + row.h * 0.5)),
        "the menu took the click"
    );

    assert_eq!(
        app.broadcast_tabs(),
        vec![1],
        "exactly the clicked tab was taken out, and the other stayed in"
    );
    let titles = app.tab_titles();
    assert!(
        !titles[home].broadcast,
        "the dot is off for the deselected tab"
    );
    assert!(titles[home + 1].broadcast, "the dot stays on for the other");

    // Opening the menu again shows the marker off.
    assert!(app.open_tab_menu(home));
    assert!(
        !app.context
            .as_ref()
            .expect("the menu is open")
            .is_checked(0),
        "the tick follows the selection"
    );
    // And the selection is visible **while the broadcast is off**: preparing the set
    // is the reason the dot does not wait for `Ctrl+Shift+B`.
    assert!(!app.broadcast_is_on(), "the broadcast was never turned on");

    // The second row closes the tab it was opened on.
    assert!(app.open_tab_menu(home));
    app.run_context_action(ContextAction::TabClose);
    assert_eq!(app.pane_count(), 1, "the tab closed");
    assert_eq!(app.broadcast_tabs(), vec![0], "and left the selection");
}

#[test]
fn the_tab_menu_exposes_rename_and_the_complete_color_palette() {
    use emuterra_ui::context_menu::ContextAction;
    let mut app = an_app();
    let session = usize::from(app.home_tab());
    assert!(app.open_tab_menu(session));
    let rows = app.context.as_ref().unwrap().rows.items();
    assert!(rows
        .iter()
        .any(|row| row.action == ContextAction::TabRename));
    let color_menu = rows
        .iter()
        .find(|row| row.action == ContextAction::TabColorMenu)
        .expect("one tab colour submenu");
    assert!(color_menu.opens_submenu);
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(row.action, ContextAction::TabSetColor(_)))
            .count(),
        0,
        "the palette is still expanded into the main menu"
    );
    app.run_context_action(ContextAction::TabColorMenu);
    let colors = app.context.as_ref().unwrap().submenu.as_ref().unwrap();
    assert_eq!(
        colors.items.len(),
        9,
        "the submenu has the complete palette"
    );
    assert_eq!(
        colors
            .items
            .iter()
            .map(|item| item.name)
            .collect::<Vec<_>>(),
        ["none", "red", "orange", "yellow", "green", "teal", "blue", "indigo", "gray"]
    );
    let mut mnemonics: Vec<_> = colors
        .items
        .iter()
        .map(|item| {
            item.mnemonic
                .expect("a submenu mnemonic")
                .to_ascii_lowercase()
        })
        .collect();
    mnemonics.sort_unstable();
    mnemonics.dedup();
    assert_eq!(
        mnemonics.len(),
        colors.items.len(),
        "submenu mnemonics collide"
    );
    for item in &colors.items {
        let expected = match item.name {
            "none" => None,
            "red" => Some(0xEF4444),
            "orange" => Some(0xF97316),
            "yellow" => Some(0xEAB308),
            "green" => Some(0x22C55E),
            "teal" => Some(0x14B8A6),
            "blue" => Some(0x3B82F6),
            "indigo" => Some(0x6366F1),
            "gray" => Some(0x9CA3AF),
            other => panic!("unexpected tab colour {other}"),
        }
        .map(|hex| {
            let channel = |shift| {
                emuterra_session::colour::srgb_to_linear(((hex >> shift) & 0xFF) as f32 / 255.0)
            };
            [channel(16), channel(8), channel(0), 1.0]
        });
        assert_eq!(
            item.swatch, expected,
            "{} does not use the tab's exact palette colour",
            item.name
        );
    }
    app.menu_key(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('b'),
        shift: false,
        ctrl: false,
        alt: false,
    });
    app.menu_key(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Enter,
        shift: false,
        ctrl: false,
        alt: false,
    });
    assert_eq!(app.tab_titles()[session].color.as_deref(), Some("blue"));
    app.open_tab_menu(session);
    app.run_context_action(ContextAction::TabRename);
    assert!(app.tree_prompt_is_open());
    assert_eq!(
        app.modal_title(),
        emuterra_session::tr!(
            "tree-menu.rename-tab-title",
            "name" => app.tab_titles()[session].title.as_str()
        )
    );
}

/// **The status counts the tabs a keystroke reaches**: the selection plus the
/// focused tab when it is excluded, because the source is always a target. A
/// split tab in the ordinary window still receives the keystroke in **all** its
/// panes.
#[test]
fn the_status_counts_the_tabs_a_keystroke_reaches() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    // Cut the **first** session tab, so the set has a split in it.
    let home = usize::from(app.home_tab());
    assert!(app.select_tab(home), "the first session tab is showing");
    assert!(app.split_pane(emuterra_ui::split::SplitAxis::Horizontal));

    press_and_apply(&mut app, broadcast_chord());
    assert_eq!(app.pane_count(), 3);
    assert_eq!(
        app.status_strip("12:00").broadcast,
        Some(2),
        "two selected tabs — a split tab is still one session"
    );
    assert_eq!(
        app.write_targets_for(b"x"),
        app.broadcast_target_panes(),
        "the keyboard walks the panes of the selected tabs"
    );
    assert_eq!(
        app.write_targets_for(b"x").len(),
        3,
        "and a split tab still receives in every one of its panes"
    );

    // Deselecting the split tab leaves the other tab's single pane — **and** the
    // keyboard is still in the deselected tab, whose focused pane is the source of
    // the next keystroke, so the count is two sessions reached.
    assert_eq!(app.toggle_broadcast_tab(0), Some(false));
    assert_eq!(app.status_strip("12:00").broadcast, Some(2));
    let mut targets = app.write_targets_for(b"x");
    targets.sort_unstable();
    assert_eq!(targets, vec![1, 2], "the other tab and the source");
}

/// **An empty selection sends nothing and says so**, rather than turning on a mode
/// over no panes.
#[test]
fn an_empty_selection_refuses_the_broadcast_and_says_so() {
    let mut app = an_app();
    assert_eq!(app.toggle_broadcast_tab(0), Some(false));
    assert!(app.broadcast_tabs().is_empty());

    assert!(!app.toggle_broadcast(), "the broadcast did not turn on");
    assert!(app.note().contains("no tab is selected"), "{}", app.note());
}

/// **`Ctrl+Tab` still cycles the tabs**, and every tab the cycle lands on is
/// scrolled into view (the second half is `tests/tab_scroll.rs`'s subject).
#[test]
fn ctrl_tab_still_cycles_and_brings_the_tab_into_view() {
    let mut app = an_app();
    for _ in 0..6 {
        assert!(app.open_local_tab(), "another tab opened");
    }
    let ctrl_tab = Key {
        code: KeyCode::Tab,
        ctrl: true,
        shift: false,
        alt: false,
    };
    let start = app.active_tab();
    let count = app.tab_count();
    let action = app.press(ctrl_tab).expect("Ctrl+Tab is the window's own");
    app.apply(action);
    assert_eq!(
        app.active_tab(),
        (start + 1) % count,
        "the cycle moved to the next tab and wrapped at the end"
    );
    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tabs
            .iter()
            .any(|spot| spot.hit == Hit::Tab(app.active_tab())),
        "the tab the cycle landed on is in the strip's window"
    );
    // And the cycle keeps moving; it is not the same key twice.
    let after_first = app.active_tab();
    let action = app
        .press(ctrl_tab)
        .expect("Ctrl+Tab is still the window's own");
    app.apply(action);
    assert_eq!(app.active_tab(), (after_first + 1) % count);
}

/// **Every tab starts selected and the dot is drawn for the Home tab never** — it
/// owns no session, so it can never be a broadcast target.
#[test]
fn the_home_tab_can_never_be_selected_or_receive() {
    let mut app = an_app();
    assert!(app.home_tab(), "the fixture has the pinned Home tab");
    assert_eq!(
        app.toggle_broadcast_tab(9),
        None,
        "an index past the session tabs names no tab"
    );
    let titles = app.tab_titles();
    assert!(titles[0].home, "the first tab is Home");
    assert!(!titles[0].broadcast, "the Home tab never carries the dot");
}

/// **`Shift+F10` opens the tab's menu** on the strip's cursor — the keyboard door to
/// the selection, the same chord the tree's rows use.
#[test]
fn shift_f10_opens_the_tabs_menu_from_the_keyboard() {
    let mut app = an_app();
    assert!(app.open_local_tab(), "a second tab opened");
    app.refresh_hits(WINDOW);
    let home = usize::from(app.home_tab());
    // The strip has the keyboard, on the first session tab.
    assert!(app.focus_region(1));
    assert!(app.focus_region(1));
    assert_eq!(app.focus(), emuterra_ui::app::Focus::Tabs);
    assert!(app.tabs_press(Key {
        code: KeyCode::Right,
        ctrl: false,
        shift: false,
        alt: false,
    }));
    // The strip's cursor starts on the active (last) tab, so that `Right` stepped onto
    // the `+` button; `Left` brings it back onto a real tab, whose menu is the point.
    assert!(app.tabs_press(Key {
        code: KeyCode::Left,
        ctrl: false,
        shift: false,
        alt: false,
    }));
    let cursor = app.tab_cursor().expect("the cursor is on a tab");
    assert!(
        app.tabs_press(Key {
            code: KeyCode::F(10),
            ctrl: false,
            shift: true,
            alt: false,
        }),
        "the strip took Shift+F10"
    );
    assert_eq!(
        app.context.as_ref().map(|open| open.rows),
        Some(Rows::Tab),
        "Shift+F10 opened the menu on the cursor's tab (cursor {cursor})"
    );
    // Its row toggles the tab, as a right click would.
    app.run_context_action(ContextAction::TabBroadcast);
    assert!(
        !app.broadcast_tab_selected(cursor.saturating_sub(home)),
        "the cursor's tab left the broadcast's set"
    );
}
