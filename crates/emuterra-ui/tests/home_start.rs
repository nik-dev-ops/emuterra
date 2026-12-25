//! The Home page's **start button** runs its action.
//!
//! ## What was broken
//!
//! The button was drawn, had a hit target, and reported `Hit::HomeStart` — and then
//! looked the action up under a name the table does not carry.
//!
//! `HOME_START_ACTION` was `"Session"`, while the toolbar's table is keyed by
//! `"toolbar.session"`. The lookup therefore found **nothing**, the window wrote
//! *"no action is defined for this button"* into the status strip, and the button
//! did nothing else: no local terminal, no tab, no refusal the person could act on.
//!
//! A button that reports a refusal is better than a button that fails silently, and
//! it is still a defect: the button says *Start local terminal* and does not start
//! one.
//!
//! ## The property pinned here
//!
//! **A click on the Home page's start button opens a local tab.** Not "the click was
//! reported", not "a note was set" — a *local tab* is the thing the button promises.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig, Hit};

const SIZE: (u32, u32) = (1400, 900);

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn bindings() -> emuterra_ui::app::Bindings {
    emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
        .expect("the default bindings parse")
}

/// A shell that exists on this platform: the button starts a real local tab, so
/// the program the window is given must be one the OS can run (`/bin/sh` does not
/// exist on Windows, where the product itself falls back to `%COMSPEC%`).
fn a_shell() -> std::ffi::OsString {
    #[cfg(windows)]
    {
        std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into())
    }
    #[cfg(not(windows))]
    {
        "/bin/sh".into()
    }
}

/// The window with the Home tab showing and **no** session behind it.
///
/// The Home tab is the pinned first tab (`ui.home_tab`), so a window with no panes
/// is showing Home — which is the state the button is drawn in.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::new(
        "emuterra",
        a_shell(),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        bindings(),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

/// The start button's **own** band, from the frame's own hit map.
///
/// The band's own centre, not a recomputed coordinate: the painter and the hit map
/// must agree, and the only way to ask "where is the button" is to read the answer
/// the window itself gives.
fn the_start_button(app: &mut TerminalApp) -> (f32, f32) {
    let map = app.refresh_hits(SIZE);
    let spot = map
        .home_start
        .expect("the Home page draws a start button, so it has a target");
    assert_eq!(spot.hit, Hit::HomeStart);
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// **A click on the Home page's start button opens a local tab.**
#[test]
fn the_home_pages_start_button_opens_a_local_tab() {
    let mut app = an_app();
    assert_eq!(app.pane_count(), 0, "the window starts with no session");

    let (x, y) = the_start_button(&mut app);
    assert_eq!(
        app.click_at(x, y),
        Hit::HomeStart,
        "the click did not land on the start button"
    );

    assert_eq!(
        app.pane_count(),
        1,
        "the start button did not open a local tab; the note says {:?}",
        app.shown_note()
    );
}

/// The button's **action** is the toolbar's *Session* action.
///
/// The Home button and the toolbar's *Session* button do the same thing, and they
/// do it through the **same table** — so a change to what "Session" means cannot
/// leave the Home button behind. This test pins that the two are one action and not
/// two copies of it.
#[test]
fn the_start_buttons_action_is_the_toolbars_session_action() {
    assert_eq!(
        emuterra_ui::app::HOME_START_ACTION,
        "toolbar.session",
        "the Home button's action name is not the key the toolbar's table carries"
    );
    // The table really has that key: the constant is not a name of nothing.
    assert!(
        chrome::TOOLBAR_ACTIONS
            .iter()
            .any(|(key, _, _)| *key == emuterra_ui::app::HOME_START_ACTION),
        "the toolbar's table has no row for {:?}",
        emuterra_ui::app::HOME_START_ACTION
    );
}
