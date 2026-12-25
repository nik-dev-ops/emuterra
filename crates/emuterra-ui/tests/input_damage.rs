//! **Every input asks for the frame that shows its result**.
//!
//! ## What went wrong, and why the terminal hid it
//!
//! The `10-budgets` change made drawing **damage-gated**: `about_to_wait` asks
//! for a frame only when the tick, a caret edge, a tooltip, an animation or a
//! proof has something to show. The window's `KeyboardInput` arm called
//! `press(key)` and **never asked for a frame**, so a key that edits the
//! window's own state — the quick-connect row, a panel's input — changed the
//! string and nothing repainted it. The character appeared on the next damage:
//! the status clock's second, or a program's output. A shell's typing kept
//! working because its output damages the grid, which is why the report reads
//! *"every text field freezes while typing (the terminal is fine)"*.
//!
//! ## The three properties, and the mutation each one kills
//!
//! * a character typed into the **quick-connect** row asks for one frame, and
//!   the row holds it;
//! * a character typed into a **panel's input** asks for one frame, and the
//!   field holds it;
//! * a click that **focuses** the quick-connect row asks for one frame — the
//!   mouse half of the same gap.
//!
//! The mutation for all three is the same edit: remove `self.request_redraw()`
//! from `TerminalApp::window_press` / `window_click`. Each test then reports a
//! request count of zero.
//!
//! ## Why `redraw_requests` and not `frames_drawn`
//!
//! A test has no window: `request_redraw` needs an `ActiveEventLoop` and a
//! display server. The window's **ask** is counted by the application
//! (`TerminalApp::request_redraw`) whether or not a window is attached, which
//! is what makes this a test of the event path rather than of winit.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::modal::ModalRow;

/// The size the window is at in these tests.
const SIZE: (u32, u32) = (816, 639);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "input",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Types `text` the way the window's keyboard arm does, one press each.
fn type_through_the_window(app: &mut TerminalApp, text: &str) {
    for c in text.chars() {
        app.window_press(key(KeyCode::Char(c)));
    }
}

/// The value of the panel's input row with `key`.
fn field_value(app: &TerminalApp, wanted: &str) -> String {
    app.modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. } if key == wanted => Some(field.value().to_string()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the panel has a `{wanted}` input row"))
}

#[test]
fn a_character_typed_into_quick_connect_asks_for_a_frame() {
    let mut app = an_app();
    app.focus_search_box();
    let before = app.redraw_requests();
    let text = "web-1.example";

    type_through_the_window(&mut app, text);

    assert_eq!(
        app.filter_field().value(),
        text,
        "the row did not keep the characters"
    );
    assert_eq!(
        app.redraw_requests() - before,
        text.chars().count() as u64,
        "a character that edits the quick-connect row did not ask for the frame that shows it: \
         the row would stay blank until something else damaged the window (a visible \
         freeze)"
    );
}

#[test]
fn a_character_typed_into_a_panel_field_asks_for_a_frame() {
    let mut app = an_app();
    assert!(app.open_connect_dialog(), "the Connect panel opens");
    let index = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == emuterra_ui::connect_dialog::HOST))
        .expect("the panel has a host field");
    app.focus_modal_row(index);
    let before = app.redraw_requests();
    let text = "db-1";

    type_through_the_window(&mut app, text);

    assert_eq!(
        field_value(&app, emuterra_ui::connect_dialog::HOST),
        text,
        "the panel's field did not keep the characters"
    );
    assert_eq!(
        app.redraw_requests() - before,
        text.chars().count() as u64,
        "a character that edits a panel's field did not ask for the frame that shows it: the \
         field would stay blank until the panel's fade or the status clock damaged the window"
    );
}

#[test]
fn a_click_that_focuses_the_search_box_asks_for_a_frame() {
    let mut app = an_app();
    let map = app.refresh_hits(SIZE);
    let spot = map
        .sidebar_filter
        .as_ref()
        .expect("the search box is a target");
    let at = (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    let before = app.redraw_requests();

    let hit = app.window_click(at);

    assert_eq!(
        hit,
        Hit::SidebarFilter,
        "the click did not land on the box the map drew"
    );
    assert!(
        app.focus() == emuterra_ui::app::Focus::Filter,
        "the click did not put the keyboard in the row"
    );
    assert_eq!(
        app.redraw_requests() - before,
        1,
        "a click that focuses a field did not ask for the frame that draws the caret and the \
         field's plate: the mouse half of the same gap"
    );
}
