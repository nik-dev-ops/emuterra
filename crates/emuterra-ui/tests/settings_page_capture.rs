//! The **shortcut capture on the Settings page** (settings-input plan **T6**
//! and **T7**) — proved through the window's own doors, without a display
//! server.
//!
//! The route is the keyboard's real one: `open_settings_hit` for the jump,
//! `Enter` to step into the rows and `Enter` on the row to open the edit —
//! the same `activate_settings_row` door a click reaches. The presses then
//! go through `TerminalApp::press_at`, so the **order** is part of the
//! proof: the capture is asked before the window-global allowlist, before
//! the field's own keys and chords, before `settings_page_press`,
//! `action_for` and the shell.
//!
//! The file is compared as text: *the draft fills, the file waits, Enter
//! commits, Apply writes*, and the page's *Cancel* still cancels.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{action_for, Action, Focus, TerminalApp};
use emuterra_ui::settings_page::PageButton;

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn chord(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        shift,
        ctrl,
        alt: false,
    }
}

/// A window with a settings file it can write, and a file seeded with
/// `body` — so *Apply* has somewhere to go and the bindings table reads the
/// person's own file, exactly as the running window does.
fn app_with_seed(body: &str) -> (tempfile::TempDir, std::path::PathBuf, TerminalApp) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, body).expect("the file is seeded");
    let settings = Settings::load(&path).expect("the seed parses");
    let app = super::an_app_with_settings(&path, &settings);
    (dir, path, app)
}

/// The keyboard's route to an **armed** shortcut field: open the page, jump
/// to the row, step into the rows, open the edit. `assert!`s the arm, so
/// every capture proof starts from "the field is listening" (the mutation
/// *arm nothing on the click* fails here).
fn arm(app: &mut TerminalApp, key_name: &str) {
    assert!(app.show_settings_page(), "the page opened");
    assert!(app.open_settings_hit(key_name), "the row opened");
    // The page's own route: `Enter` steps from the category list into the
    // rows, and `Enter` on a field row opens its edit — the one door
    // (`activate_settings_row`) the pointer's press shares.
    app.press(key(KeyCode::Enter));
    app.press(key(KeyCode::Enter));
    let page = app.settings_page();
    assert!(page.edit.is_some(), "the row's edit is open");
    assert!(
        page.capture.is_some(),
        "the shortcut field armed the capture"
    );
}

/// The prefix becomes the whole sequence when the timeout goes by — the
/// future instant says so without a sleep (the shape the panel's
/// `keybindings_expire` proofs use).
fn expire(app: &mut TerminalApp) {
    app.settings_capture_expire(Instant::now() + Duration::from_millis(1100));
}

// ─────────────────────────────────────────────────────────────────────────────
// The arm, the listening state, and the exclusive keyboard
// ─────────────────────────────────────────────────────────────────────────────

/// **The arm**: clicking into a shortcut field — here, the
/// row's `Enter` through the same door — arms the capture and the status
/// strip says what it waits for. *Mutation:* arm nothing on the click → red.
#[test]
fn the_capture_arms_on_the_shortcut_field_and_the_strip_says_it_listens() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    let note = app.note().to_string();
    assert!(
        note.contains("press a shortcut"),
        "the strip names the listening state: {note}"
    );
    // A **non-binding** field row does not arm: the manual route is its only
    // route, and it keeps it.
    let mut app2 = super::an_app();
    assert!(app2.show_settings_page(), "the page opened");
    assert!(
        app2.open_settings_hit("terminal.scrollback_lines"),
        "the row opened"
    );
    app2.press(key(KeyCode::Enter));
    app2.press(key(KeyCode::Enter));
    assert!(app2.settings_page().edit.is_some(), "the field opened");
    assert!(
        app2.settings_page().capture.is_none(),
        "a number row is not a shortcut"
    );
}

/// `Ctrl+Shift+Q` fills the draft and types
/// **nothing** into it — the captured sequence is the whole value, spelled by
/// the grammar, and the file is unchanged until *Apply*. *Mutation:* ask the
/// capture after `settings_page_press` → the `Q` is typed as text too, and
/// the draft reads `ctrl+shift+q` followed by the stray press — red.
#[test]
fn a_captured_chord_fills_the_draft_and_types_nothing() {
    let (_dir, path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('Q'), true, true));
    expire(&mut app);

    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("the edit stayed open")
        .field
        .value()
        .to_string();
    assert_eq!(
        draft, "ctrl+shift+q",
        "the draft holds the captured chord, typed nothing else"
    );
    assert!(
        !path.exists()
            || !std::fs::read_to_string(&path)
                .unwrap()
                .contains("ctrl+shift+q"),
        "and the file waits for Apply"
    );
    // The capture is done and disarmed: the field is a field again.
    assert!(
        app.settings_page().capture.is_none(),
        "a completed capture is gone"
    );
    // `Enter` commits it into the page's **pending** map — the page's own
    // transaction, the same one a typed value goes through.
    app.press(key(KeyCode::Enter));
    assert_eq!(
        app.settings_page()
            .pending
            .get("terminal.close_tab_key")
            .map(String::as_str),
        Some("ctrl+shift+q"),
        "the captured value is the page's pending value"
    );
}

/// `Ctrl+Q` while the capture
/// listens does **not** quit and does not reach the shell — the capture is
/// asked **before** `field_global_action`. *Mutation:* move the capture's
/// check below `field_global_action` → red.
#[test]
fn ctrl_q_does_not_quit_while_the_capture_listens() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    let action = app.press(chord(KeyCode::Char('q'), true, false));
    assert_ne!(
        action,
        Some(Action::Quit),
        "the quit key is the capture's now"
    );
    assert_eq!(app.focus(), Focus::Settings, "and the window is still here");
    assert!(
        app.settings_page().capture.is_some(),
        "still listening — the prefix waits for its second"
    );
}

/// `F1` does not open Help while the capture listens.
#[test]
fn f1_does_not_open_help_while_the_capture_listens() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    let action = app.press(key(KeyCode::F(1)));
    assert_ne!(action, Some(Action::ShowHelp), "F1 is the capture's now");
    assert_eq!(
        app.settings_page()
            .capture
            .as_ref()
            .expect("still listening")
            .pending_step()
            .as_deref(),
        Some("f1"),
        "and the key it heard is the function key itself"
    );
}

/// The listening state shows the pending step **with** its
/// modifiers — the strip's sentence and the plate's spelling both carry
/// `ctrl+k`, not `k`. *Mutation:* show the key alone → red.
#[test]
fn the_listening_shows_the_pending_step_with_its_modifiers() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('k'), true, false));
    let pending = app
        .settings_page()
        .capture
        .as_ref()
        .expect("listening")
        .pending_step();
    assert_eq!(
        pending.as_deref(),
        Some("ctrl+k"),
        "the step with its modifier"
    );
    let note = app.note().to_string();
    assert!(note.contains("ctrl+k"), "the strip says the same: {note}");
}

/// A **pure modifier** press — the window's `F(0)` sentinel for
/// a key it cannot name — changes nothing and goes nowhere. *Mutation:*
/// treat `F(0)` as a key → red.
#[test]
fn a_pure_modifier_changes_nothing() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    let before = app.note().to_string();
    let action = app.press(key(KeyCode::F(0)));
    assert_eq!(action, None, "the sentinel is consumed and means nothing");
    assert!(
        app.settings_page()
            .capture
            .as_ref()
            .unwrap()
            .pending_step()
            .is_none(),
        "and it did not become a step"
    );
    assert_eq!(app.note().to_string(), before, "and the strip did not move");
}

/// **Ctrl+V is captured, not pasted** (analysis proof: `press_at` order; the
/// field's own `field_chord` is never reached): the draft reads `ctrl+v`.
#[test]
fn ctrl_v_is_captured_and_not_pasted() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('v'), true, false));
    expire(&mut app);
    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("the edit stayed open")
        .field
        .value()
        .to_string();
    assert_eq!(
        draft, "ctrl+v",
        "captured as a sequence, not pasted as text"
    );
}

/// `Esc` cancels the capture, writes nothing, and
/// **leaves the field editable** — so `escape` and `enter`, legal named
/// keys the recorder refuses, stay assignable by typing. *Mutation:* close
/// the edit too → the typed route is gone, red.
#[test]
fn esc_cancels_the_capture_and_the_field_stays_editable() {
    let (_dir, path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('k'), true, false));
    app.press(key(KeyCode::Escape));
    assert!(
        app.settings_page().capture.is_none(),
        "the capture is cancelled"
    );
    assert!(
        app.settings_page().edit.is_some(),
        "and the field's edit is still open"
    );
    assert!(
        !path.exists() || std::fs::read_to_string(&path).unwrap().is_empty(),
        "the cancelled capture wrote nothing"
    );
    // The manual route: the first typed key replaces the selected value, the
    // word is the grammar's own named key, and `Enter` commits it.
    for c in "escape".chars() {
        app.press(key(KeyCode::Char(c)));
    }
    app.press(key(KeyCode::Enter));
    assert_eq!(
        app.settings_page()
            .pending
            .get("terminal.close_tab_key")
            .map(String::as_str),
        Some("escape"),
        "escape is assignable by typing "
    );
    // And `enter` itself: the next `Esc` gives the keyboard back to the rows,
    // the route in arms the field again, and the word goes in the same way.
    app.press(key(KeyCode::Escape)); // the edit itself now: `Esc` leaves it
    arm(&mut app, "terminal.close_tab_key");
    app.press(key(KeyCode::Escape)); // disarm — the manual route, on purpose
    for c in "enter".chars() {
        app.press(key(KeyCode::Char(c)));
    }
    app.press(key(KeyCode::Enter));
    assert_eq!(
        app.settings_page()
            .pending
            .get("terminal.close_tab_key")
            .map(String::as_str),
        Some("enter"),
        "and so is enter"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The insert-time refusals
// ─────────────────────────────────────────────────────────────────────────────

/// **F6's guard**: a captured sequence another action
/// holds is **refused at insert time**, the refusal **names the owner**, and
/// the field keeps its value. *Mutation:* drop `conflicting_owner` → red.
#[test]
fn a_conflict_is_refused_and_names_the_owner() {
    let (_dir, path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    // `quit` holds `ctrl+q` at the shipped defaults, and `close_tab` is a
    // window action too — the contexts overlap.
    app.press(chord(KeyCode::Char('q'), true, false));
    expire(&mut app);
    let note = app.note().to_string();
    assert!(
        note.contains("quit") && note.contains("ctrl+q"),
        "the refusal names the owner: {note}"
    );
    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("the edit stayed open")
        .field
        .value()
        .to_string();
    assert_eq!(draft, "ctrl+shift+w", "and the field keeps its old value");
    assert!(
        !path.exists() || !std::fs::read_to_string(&path).unwrap().contains("ctrl+q"),
        "the refused capture wrote nothing"
    );
    assert!(
        app.settings_page().capture.is_some(),
        "a refused capture keeps listening — the person can try again without the click"
    );
}

/// A chord whose **first step is
/// another action's whole binding** is refused too — the rule the load
/// applies, asked at capture time, so the capture cannot produce a value that
/// is written, accepted and inert. *Mutation:* keep only `conflicting_owner`
/// → red.
#[test]
fn a_chord_whose_prefix_another_action_holds_is_refused() {
    let (_dir, _path, mut app) = app_with_seed("[terminal]\nsplit_vertical_key = \"ctrl+k\"\n");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('k'), true, false));
    app.press(key(KeyCode::Char('t')));
    let note = app.note().to_string();
    assert!(
        note.contains("split_vertical") && note.contains("ctrl+k t"),
        "the refusal names the prefix's owner: {note}"
    );
    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("open")
        .field
        .value()
        .to_string();
    assert_eq!(draft, "ctrl+shift+w", "the chord was not inserted");
}

/// The capture validates with the **row's own** grammar —
/// `invert_sequence` for `sftp.invert_key` — so the palette's chord
/// `ctrl+shift+i` is refused for that row at capture time. *Mutation:*
/// validate with `is_sequence` only → red.
#[test]
fn the_palette_chord_is_refused_for_the_invert_key() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "sftp.invert_key");
    app.press(chord(KeyCode::Char('i'), true, true));
    expire(&mut app);
    let note = app.note().to_string();
    assert!(
        note.contains("not recorded"),
        "the row's own grammar answered: {note}"
    );
    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("open")
        .field
        .value()
        .to_string();
    assert_ne!(
        draft, "ctrl+shift+i",
        "the invert row did not take the palette's chord"
    );
}

/// **A bare letter is refused at the insert** (F9): the field is not filled
/// with a value the schema will refuse — the answer comes at capture time.
#[test]
fn a_bare_letter_is_refused_at_the_insert() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(key(KeyCode::Char('a')));
    expire(&mut app);
    let note = app.note().to_string();
    assert!(
        note.contains("not recorded"),
        "the grammar answered first: {note}"
    );
    let draft = app
        .settings_page()
        .edit
        .as_ref()
        .expect("open")
        .field
        .value()
        .to_string();
    assert_eq!(
        draft, "ctrl+shift+w",
        "the field is not filled with a non-sequence"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The disarms
// ─────────────────────────────────────────────────────────────────────────────

/// **leaving the page disarms** the capture —
/// it is page state beside the edit, not window state. *Mutation:* hold the
/// capture in the window → red.
#[test]
fn leaving_the_page_disarms_the_capture() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    assert!(app.close_settings_tab(), "the tab closed");
    assert!(
        app.settings_page().capture.is_none(),
        "leaving the page disarmed the capture"
    );
}

/// **The save and the cancel disarm**: the transaction they end ends the
/// listening with it — a field left armed after *Apply* or *Cancel* would
/// record into a draft that no longer exists.
#[test]
fn a_save_and_a_cancel_disarm_the_capture() {
    let (_dir, _path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.settings_apply(); // flushes the edit  and writes nothing new
    assert!(
        app.settings_page().capture.is_none(),
        "the save disarmed the capture with the edit"
    );

    arm(&mut app, "terminal.close_tab_key");
    app.settings_cancel();
    assert!(
        app.settings_page().capture.is_none(),
        "the cancel disarmed the capture"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// The save semantics
// ─────────────────────────────────────────────────────────────────────────────

/// After *Apply*, the
/// captured shortcut answers **without a restart**. *Mutation:* drop the
/// `from_settings_lenient` line from `after_settings_write` → red — and this
/// is the most valuable guard in the list.
#[test]
fn the_captured_shortcut_is_live_without_a_restart() {
    let (_dir, path, mut app) = app_with_seed("");
    arm(&mut app, "terminal.close_tab_key");
    app.press(chord(KeyCode::Char('Q'), true, true));
    expire(&mut app);
    app.press(key(KeyCode::Enter)); // the page's own commit
    assert!(
        app.press_settings_button(PageButton::Apply),
        "Apply wrote the batch"
    );
    let text = std::fs::read_to_string(&path).expect("the file was written");
    assert!(
        text.contains("ctrl+shift+q"),
        "and the file holds it: {text}"
    );
    assert_eq!(
        action_for(chord(KeyCode::Char('Q'), true, true), app.bindings()),
        Action::CloseTab,
        "the captured key is in force at once — no restart"
    );
}

/// A value the load refuses is **named on the status strip**
/// after *Apply* — the per-key fallback to the default does not pass in
/// silence. *Mutation:* drop the `refused` sentence → red.
#[test]
fn a_refused_binding_is_named_after_apply() {
    // The manual route writes a chord whose prefix is `split_vertical`'s
    // whole binding: the page's batch accepts the grammar, and it is the
    // **load** that refuses — the strip must say so.
    let (_dir, path, mut app) = app_with_seed("[terminal]\nsplit_vertical_key = \"ctrl+k\"\n");
    arm(&mut app, "terminal.close_tab_key");
    app.press(key(KeyCode::Escape)); // disarm — the manual route, on purpose
    for c in "ctrl+k t".chars() {
        app.press(key(KeyCode::Char(c)));
    }
    app.press(key(KeyCode::Enter));
    assert!(
        app.press_settings_button(PageButton::Apply),
        "the batch was written"
    );
    let text = std::fs::read_to_string(&path).expect("the file was written");
    assert!(
        text.contains("ctrl+k t"),
        "the value reached the file: {text}"
    );
    let note = app.note().to_string();
    assert!(
        note.contains("terminal.close_tab_key"),
        "and the refused binding is named on the strip: {note}"
    );
}
