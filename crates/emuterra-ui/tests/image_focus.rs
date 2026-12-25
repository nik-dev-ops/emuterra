//! The design's "a click on an image → focus + `Enter` opens image actions",
//! proved without a window.
//!
//! ## What is tested here and what cannot be
//!
//! The **decisions**: which key opens the menu, when it must not, and what the
//! status strip says. What cannot be tested here is the *paint*.
//!
//! The hit test itself lives in `image_actions.rs` and is tested there with
//! fabricated `ImageId`s; what this file checks is that the application **calls**
//! it with the geometry the painter used, because a hit test that is right and is
//! handed the wrong origin is still wrong.

use emuterra_termcore::{Key, KeyCode};
use emuterra_termgpu::image::ImageId;
use emuterra_ui::app::{image_actions_key, TerminalApp};
use emuterra_ui::image_actions::{ImageAction, Request};

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn chord(code: KeyCode, ctrl: bool, shift: bool, alt: bool) -> Key {
    Key {
        code,
        shift,
        ctrl,
        alt,
    }
}

/// The bundled font, the same bytes the front-ends load.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An app with no session and no window — every decision this file asks about is
/// reachable without either.
///
/// Built from the **settings**, like the front-ends: bindings and metrics that a
/// test assembled a different way would be testing a configuration no user has.
fn app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

#[test]
fn enter_alone_is_the_key_that_opens_the_menu() {
    assert!(image_actions_key(&key(KeyCode::Enter)));
    assert!(!image_actions_key(&chord(
        KeyCode::Enter,
        true,
        false,
        false
    )));
    assert!(!image_actions_key(&chord(
        KeyCode::Enter,
        false,
        true,
        false
    )));
    assert!(!image_actions_key(&chord(
        KeyCode::Enter,
        false,
        false,
        true
    )));
    // And no other key opens it.
    for k in [
        KeyCode::Char(' '),
        KeyCode::Escape,
        KeyCode::Tab,
        KeyCode::Down,
    ] {
        assert!(
            !image_actions_key(&key(k)),
            "{k:?} must not open the image menu"
        );
    }
}

#[test]
fn enter_with_no_image_focused_is_a_shell_key_not_an_action() {
    // The property that keeps typing working: after `press`, `Enter` is still
    // whatever it would have been — a `CR` for the shell — because no image is
    // focused.
    let mut a = app();
    // A printable key is the shell's, and it comes back as `Write` carrying the
    // **encoded byte** — `e` is `101`, not the character. Asserting on the value
    // is also a check that `press` does not swallow it on the way past the image
    // branch, which is the thing that would silently break typing.
    assert_eq!(
        a.press(key(KeyCode::Char('e'))),
        Some(emuterra_ui::app::Action::Write(vec![b'e'])),
        "a letter is the shell's"
    );
    // `Enter` is `CR`, and that is what has to keep happening: without an image
    // focused there is nothing to open.
    match a.press(key(KeyCode::Enter)) {
        Some(emuterra_ui::app::Action::Write(b)) => assert_eq!(b, b"\r"),
        other => panic!("Enter with no image focused was {other:?}, expected CR for the shell"),
    }
}

#[test]
fn a_click_on_an_image_focuses_it_and_enter_then_opens_the_menu() {
    // A real end-to-end pass over the decision chain, with the image placed by
    // hand rather than by a server: `place_image` is the same field the
    // `drain_images` path fills, so the focus rule under test is the production
    // one and not a copy of it.
    let mut a = app();
    a.place_image_for_test(
        ImageId::from_slot(0).unwrap(),
        2.0,
        1.0,
        8.0,
        4.0,
        (100, 50),
    );

    let (origin, cell) = (
        a.grid_origin(),
        (a.metrics.cell_width, a.metrics.cell_height),
    );
    let inside = (origin.0 + 3.0 * cell.0, origin.1 + 2.0 * cell.1);
    assert!(
        a.click_image_at(inside.0, inside.1),
        "a click inside the image did not focus it"
    );
    assert_eq!(
        a.press(key(KeyCode::Enter)),
        Some(emuterra_ui::app::Action::ImageActions),
        "Enter on a focused image did not open the actions"
    );
}

#[test]
fn a_click_away_from_every_image_clears_the_focus_so_enter_goes_back_to_the_shell() {
    // The property that keeps typing working **after** a user has looked at an
    // image: a click that misses must not leave the focus behind, or every later
    // `Enter` would open a menu for an image nobody is looking at.
    let mut a = app();
    a.place_image_for_test(
        ImageId::from_slot(0).unwrap(),
        0.0,
        0.0,
        4.0,
        2.0,
        (100, 50),
    );
    let (origin, cell) = (
        a.grid_origin(),
        (a.metrics.cell_width, a.metrics.cell_height),
    );
    assert!(a.click_image_at(origin.0 + cell.0, origin.1 + cell.1));
    // Far to the right of a 4-column image.
    assert!(
        !a.click_image_at(origin.0 + 60.0 * cell.0, origin.1 + cell.1),
        "a click 60 columns to the right reported an image"
    );
    match a.press(key(KeyCode::Enter)) {
        Some(emuterra_ui::app::Action::Write(b)) => assert_eq!(b, b"\r"),
        other => panic!("after clicking away, Enter was {other:?}"),
    }
}

#[test]
fn images_actions_none_makes_enter_a_shell_key_even_with_an_image_focused() {
    // `images.actions = "none"` removes the rows; swallowing `Enter` anyway would
    // leave the user with a key that does nothing at all, which is worse than not
    // having the feature.
    let mut a = app();
    a.set_image_actions_for_test(false);
    a.place_image_for_test(
        ImageId::from_slot(0).unwrap(),
        0.0,
        0.0,
        4.0,
        2.0,
        (100, 50),
    );
    let (origin, cell) = (
        a.grid_origin(),
        (a.metrics.cell_width, a.metrics.cell_height),
    );
    assert!(a.click_image_at(origin.0 + cell.0, origin.1 + cell.1));
    match a.press(key(KeyCode::Enter)) {
        Some(emuterra_ui::app::Action::Write(b)) => assert_eq!(b, b"\r"),
        other => panic!("with actions = none, Enter was {other:?}"),
    }
}

#[test]
fn the_status_strip_names_the_four_actions_and_claims_no_menu() {
    let a = app();
    let note = a.image_actions_note();
    for label in ["Save as…", "Open with…", "Copy PNG", "Zoom"] {
        assert!(note.contains(label), "{label} is missing from: {note}");
    }
    assert!(
        !note.contains("menu"),
        "the strip must not claim a menu that does not exist: {note}"
    );
}

#[test]
fn with_actions_none_the_strip_says_why_instead_of_naming_a_menu() {
    let mut a = app();
    a.set_image_actions_for_test(false);
    let note = a.image_actions_note();
    assert!(note.contains("images.actions = none"), "{note}");
    assert!(
        !note.contains("Save as"),
        "it named rows that do not exist: {note}"
    );
}

#[test]
fn there_are_exactly_four_actions() {
    // This lives in `image_actions.rs` and is tested there; it is repeated here
    // because the **application** must offer the same four, and two tables that
    // can drift is the defect the table is meant to prevent.
    let items = emuterra_ui::image_actions::menu_items(
        &emuterra_ui::images::ImageConfig::from_settings(&emuterra_session::Settings::default()),
    );
    let actions: Vec<ImageAction> = items.iter().map(|i| i.action).collect();
    assert_eq!(
        actions,
        vec![
            ImageAction::SaveAs,
            ImageAction::OpenWith,
            ImageAction::CopyPng,
            ImageAction::Zoom
        ]
    );
}

#[test]
fn every_action_produces_a_request_carrying_the_focused_image() {
    let placed = emuterra_ui::image_actions::Placed {
        id: ImageId::from_slot(0).unwrap(),
        col: 0.0,
        row: 0.0,
        cols: 2.0,
        rows: 2.0,
        px: (20, 10),
    };
    let id = placed.id;
    for action in [
        ImageAction::SaveAs,
        ImageAction::OpenWith,
        ImageAction::CopyPng,
        ImageAction::Zoom,
    ] {
        let got = emuterra_ui::image_actions::apply(action, id, &placed, (80, 24), "/tmp/x.png")
            .unwrap_or_else(|| panic!("{action:?} produced no request"));
        let carries_id = match got {
            Request::SaveAs { id, .. }
            | Request::OpenWith { id, .. }
            | Request::CopyPng { id }
            | Request::Zoom { id, .. } => id == placed.id,
        };
        assert!(
            carries_id,
            "{action:?} produced a request about a different image: {got:?}"
        );
    }
}
