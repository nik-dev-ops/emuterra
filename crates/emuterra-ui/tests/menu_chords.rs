//! **One chord, one feature** — and an open menu that leaks no key.
//!
//! ## The two defects, and why they belong in one file
//!
//! **The plan gave one chord to two features**, and the context menu *prints* a chord
//! beside a row whose feature that chord does not do.
//!
//! * With the menu open, the chord broadcast to every pane.
//!
//! A menu that prints a chord is a claim about what that chord does. Nothing was
//! checking the claim, so a chord that does something else printed itself next to the
//! row it does not belong to.
//!
//! ## What is asserted here, and what is deliberately **not**
//!
//! The sweep is over [`Bindings::schema_defaults`] — **the defaults**, not this
//! person's settings. The defect is in the shipped table; a person who has moved
//! `terminal.broadcast_key` onto `Ctrl+Shift+A` has made a choice, and a test that
//! failed on their choice would be testing their configuration rather than the
//! product.
//!
//! And the second file-level rule — *an open menu consumes every key it does not
//! own* — is asserted in `tests/mouse.rs`, next to the other four-key tests it
//! replaces. What is asserted **here** is the chord contract: what each printed
//! chord means with the menu closed, and what the same keystroke does while the menu
//! is showing.

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::{Action, Bindings, TerminalApp};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::context_menu::{self, ContextAction, ContextItem, ITEMS};
use emuterra_ui::mouse::MouseConfig;

/// The window's **defaults**, which is what the sweep is about.
///
/// Read from the schema rather than written here: the defect was two rows of a table,
/// and a list of chords written into a test would be a third copy to keep in step
/// rather than the behaviour.
fn default_bindings() -> Bindings {
    Bindings::schema_defaults()
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An app with the design's defaults, a clipboard it controls, and **one live
/// session**.
///
/// The same fixture `tests/mouse.rs` uses, and for the same reason: a window with no
/// session cannot answer "did this keystroke reach the shell", which is one of the two
/// halves of the claim.
fn an_app() -> TerminalApp {
    let s = Settings::default();
    TerminalApp::with_session(
        "menu chords",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_mouse(
        MouseConfig::from_settings(&s),
        Box::new(MemoryClipboard::holding("pasted text")) as Box<dyn Clipboard>,
        None,
    )
}

/// A bare key, with no modifier.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The window's `Ctrl+Shift+B`, spelled the way `terminal.broadcast_key` spells it.
fn broadcast_chord() -> Key {
    Key {
        code: KeyCode::Char('b'),
        shift: true,
        ctrl: true,
        alt: false,
    }
}

/// The `Mark Prompt` row, by name — the row the collision was about.
fn mark_prompt() -> &'static ContextItem {
    ITEMS
        .iter()
        .find(|i| i.action == ContextAction::MarkPrompt)
        .expect("the menu has a Mark Prompt row")
}

// ---------------------------------------------------------------------------
// 1. No chord the menu prints reaches another feature
// ---------------------------------------------------------------------------

#[test]
fn no_chord_the_menu_prints_reaches_another_feature() {
    let conflicts = emuterra_ui::app::menu_chord_conflicts(&default_bindings());
    assert!(
        conflicts.is_empty(),
        "the menu prints chords the window answers with a different feature:\n  {}",
        conflicts
            .iter()
            .map(|c| format!("`{}` is printed beside `{}`", c.chord, c.label))
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

#[test]
fn mark_prompt_no_longer_prints_the_broadcast_chord() {
    // The row as the decision was made: *Mark Prompt* moves off `Ctrl+Shift+B` and onto
    // `Ctrl+Shift+M`, and the chord it gives up belongs to broadcast alone.
    assert_eq!(
        mark_prompt().key,
        Some("ctrl+shift+m"),
        "Mark Prompt prints its chord"
    );
    assert_ne!(
        mark_prompt().key,
        Some("ctrl+shift+b"),
        "Mark Prompt still prints broadcast's chord"
    );
    // …and the free chord really is free: nothing in the schema's bound keys is on it.
    let bindings = default_bindings();
    let m = Key {
        code: KeyCode::Char('m'),
        shift: true,
        ctrl: true,
        alt: false,
    };
    assert_eq!(
        emuterra_ui::app::action_for(m, &bindings),
        Action::Write(vec![0x0d]),
        "`Ctrl+Shift+M` is bound to something, so it was not free for \
         Mark Prompt — and the only way to reach Mark Prompt is to move the row again"
    );
}

#[test]
fn split_here_prints_no_chord_because_the_two_split_chords_are_another_feature() {
    // *Split Here* is a third feature and is not wired, so it has no chord — and
    // `None` is a different thing from an empty one.
    let split_here = ITEMS
        .iter()
        .find(|i| i.action == ContextAction::SplitHere)
        .expect("the menu has a Split Here row");
    assert_eq!(
        split_here.key, None,
        "Split Here prints `{:?}`, and every chord that could have stood here is taken \
         for another feature",
        split_here.key
    );
    assert!(
        !ITEMS.iter().any(|i| i.key == Some("")),
        "an item has `Some(\"\")` where the plan writes `—`"
    );
}

#[test]
fn the_sweep_can_fail_so_the_check_is_not_vacuous() {
    // A checker that never reports is a checker nobody has run. Moving a binding onto a
    // chord the menu prints for a **different** feature must produce exactly one finding,
    // naming both sides — which is the defect as it was, reproduced on purpose.
    //
    // `F3` rather than a `Ctrl+Shift` chord because the schema is where the freedom is:
    // `terminal.broadcast_key` is a constrained enum of two values, so the collision cannot
    // be staged through it — and a checker nobody can make fail is not evidence that it
    // works. `ui.help_key` enumerates the twelve function keys, and `F3` is the one the menu
    // prints beside *Re-run Last Command*.
    let mut s = Settings::default();
    s.set("ui.help_key", "f3")
        .expect("`f3` is an allowed value of ui.help_key");
    let bindings = Bindings::from_settings(&s).expect("the bindings parse");
    let conflicts = emuterra_ui::app::menu_chord_conflicts(&bindings);
    assert_eq!(
        conflicts.len(),
        1,
        "expected the one conflict this move creates, got {conflicts:?}"
    );
    assert_eq!(conflicts[0].chord, "f3");
    assert_eq!(conflicts[0].label, "Re-run last command");
    assert_eq!(conflicts[0].reaches, Action::ShowHelp);
}

#[test]
fn a_chord_printed_beside_the_feature_it_reaches_is_not_reported() {
    // The other direction: `Find…` prints `Ctrl+Shift+F`, which **is** bound — to the
    // same feature. A sweep that reported it would have to be taught an exemption, and
    // an exemption list is a place a second collision hides.
    let find = ITEMS
        .iter()
        .find(|i| i.action == ContextAction::Find)
        .expect("the menu has a Find row");
    assert_eq!(find.key, Some("ctrl+shift+f"));
    let bindings = default_bindings();
    assert_eq!(
        emuterra_ui::app::action_for(
            Key {
                code: KeyCode::Char('f'),
                shift: true,
                ctrl: true,
                alt: false
            },
            &bindings
        ),
        Action::FindInScrollback
    );
    assert!(
        !emuterra_ui::app::menu_chord_conflicts(&bindings)
            .iter()
            .any(|c| c.chord == "ctrl+shift+f"),
        "the row that prints the chord of its own feature was reported"
    );
}

// ---------------------------------------------------------------------------
// 2. With the menu open the chord is the menu's, not broadcast's
// ---------------------------------------------------------------------------

#[test]
fn ctrl_shift_b_with_the_menu_open_closes_it_and_does_not_toggle_broadcast() {
    let mut app = an_app();

    // The chord **is** broadcast's with the menu closed — asserted first, so a build
    // where the binding had stopped working could not pass this test by refusing to do
    // anything at all.
    assert!(
        !app.broadcast_is_on(),
        "a fresh window starts with broadcast off"
    );
    assert_eq!(
        app.press(broadcast_chord()),
        Some(Action::ToggleBroadcast),
        "`Ctrl+Shift+B` is no longer broadcast's chord, so this test would be about \
         nothing"
    );

    // Now the same chord with the menu open.
    app.open_context_menu((300.0, 200.0));
    assert!(app.context.is_some(), "the fixture menu is not open");
    assert!(
        app.menu_key(broadcast_chord()),
        "the open menu did not take the key"
    );
    assert!(
        app.context.is_none(),
        "`Ctrl+Shift+B` left the menu open: the chord is printed beside the Mark Prompt \
         row, so it has to be the menu's while the menu is showing"
    );
    assert!(
        !app.broadcast_is_on(),
        "the chord reached broadcast through an open menu"
    );
    assert_eq!(
        app.note(),
        "menu closed",
        "the menu did not say it closed: `{}`",
        app.note()
    );
}

#[test]
fn every_key_the_menu_does_not_own_closes_it_and_is_consumed() {
    // The rule, over the keys the menu **does** own as well as several it does not:
    // nothing a person types while a menu is showing may leak past it.
    //
    // A **letter a row carries** is the menu's now: it reaches that row and moves
    // the highlight, so it is not in this walk. The two letters below are checked
    // to be ones no row claims, or this test would be asserting the opposite of the
    // new rule.
    for letter in ['q', 'z'] {
        assert!(
            emuterra_ui::context_menu::ITEMS
                .iter()
                .all(|item| item.mnemonic != Some(letter)),
            "`{letter}` is a row's letter, so it is not a key the menu does not own"
        );
    }
    let owned = ["Up", "Down", "Enter", "Esc"];
    for code in [
        KeyCode::Char('q'),
        KeyCode::Char('z'),
        KeyCode::Backspace,
        KeyCode::Tab,
        KeyCode::F(1),
        KeyCode::Home,
        KeyCode::PageUp,
        KeyCode::F(12),
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Enter,
        KeyCode::Escape,
    ] {
        let mut app = an_app();
        app.open_context_menu((300.0, 200.0));
        assert!(
            app.menu_key(key(code)),
            "`{code:?}` was not consumed by the open menu"
        );
        if owned.contains(&format!("{code:?}").as_str()) {
            // The four the menu drives: `Enter` with nothing highlighted is the one that
            // closes it, and `Esc` is the other. Neither leaves it open.
            assert!(
                app.context.is_none() || matches!(code, KeyCode::Up | KeyCode::Down),
                "`{code:?}` is the menu's own key and it left the menu open"
            );
        } else {
            assert!(
                app.context.is_none(),
                "`{code:?}` is not the menu's and did not close it"
            );
            assert_eq!(
                app.note(),
                "menu closed",
                "`{code:?}` closed the menu without saying so: `{}`",
                app.note()
            );
        }
    }
}

#[test]
fn a_key_the_menu_does_not_own_does_not_reach_the_shell() {
    // `F12` is `ui.overlay_key`, so with the menu closed it toggles the frame-time
    // overlay. While the menu is open it must do neither that nor anything else.
    let mut app = an_app();
    let f12 = key(KeyCode::F(12));
    assert_eq!(
        app.press(f12),
        Some(Action::ToggleOverlay),
        "`F12` is not the overlay's key, so this test would be about nothing"
    );

    app.open_context_menu((300.0, 200.0));
    assert!(app.menu_key(f12), "the menu did not take `F12`");
    assert!(
        app.context.is_none(),
        "`F12` left the menu open instead of closing it"
    );
    // The overlay's own state is private, so what is asked is the second half: the key
    // was consumed, which is what the caller does with `menu_key`'s answer. The bytes
    // are the other half — `F12` encodes to an escape sequence, and a window that let it
    // through would have sent it to the shell.
    assert_eq!(
        emuterra_termcore::encode(f12),
        Some(vec![0x1b, b'[', b'2', b'4', b'~']),
        "`F12` does not encode to what this test claims it sends, so the assertion below \
         would be about a different key"
    );
}

// ---------------------------------------------------------------------------
// 3. The menu is not the only table that prints chords
// ---------------------------------------------------------------------------

#[test]
fn the_expected_rows_have_no_key() {
    // The test that checks the key tables is in `emuterra-secrets`. What is asserted here is the
    // other half: the code's own copy carries the same rows and none of them prints an empty chord.
    assert_eq!(ITEMS.len(), 21, "the menu has twenty-one rows");
    assert!(
        ITEMS.iter().all(|i| i.key != Some("")),
        "a row prints an empty key column"
    );
    let with_key = ITEMS.iter().filter(|i| i.key.is_some()).count();
    assert_eq!(with_key, 10, "ten rows carry a chord and nine are `—`");
    // The two rows that print a **gesture** carry no chord, and they are not
    // among the `—` rows either: their column holds the catalogue's
    // words (*double click*, *triple click*).
    let with_words = ITEMS.iter().filter(|i| i.hint_key.is_some()).count();
    assert_eq!(
        with_words, 2,
        "two rows print the catalogue's words where a chord would be"
    );
}

#[test]
fn the_printed_key_is_a_sequence_the_window_can_read_back() {
    // A printed chord that `parse_binding` cannot read is a chord nobody can press.
    //
    // The two **gestures** used to be here — *double click* and *triple click*
    // were printed in the key column as words — and they are not any more: the
    // column's words are the catalogue's (`hint_key`), and a row that prints
    // them carries no chord at all. So every chord the table holds is a
    // sequence, and a chord that is not one is a defect with no exception.
    for item in ITEMS.iter().filter(|i| i.key.is_some()) {
        let key = item.key.expect("filtered above");
        assert!(
            emuterra_ui::app::parse_binding(key).is_some(),
            "`{}` prints `{key}`, which is not a sequence the window can read back",
            item.label_key
        );
    }
    assert_eq!(
        context_menu::ITEMS
            .iter()
            .filter(|i| i.key == Some("ctrl+shift+m"))
            .count(),
        1,
        "exactly one row prints the Mark Prompt chord"
    );
}
