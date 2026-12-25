//! A **theme change** empties the window's icon store, on the CPU path.
//!
//! ## The gap this file closes
//!
//! An icon is rasterised **with the theme's tint** and cached by `(use, px)`
//! (`Window::icon_resolver`). A settings change re-resolves the chrome's roles
//! (`TerminalApp::apply_setting`), which repaints every band with the new theme
//! — and, without this file's subject, left every **icon** in the old theme's
//! colours, on both paths. The GPU path had the same defect before the F0
//! slice; the CPU path inherited it.
//!
//! ## Why the count and not the picture
//!
//! `tests/software_icons.rs` proves the **pixels**: after `Window::clear_icons`
//! a handle from before the clear draws nothing, and the handle the resolver
//! gives afterwards draws again. That file hands the resolver **one** `TINT` on
//! both sides of the clear, so it proves the store was emptied and refilled,
//! not that a **changed** tint reaches the picture. The changed tint is this
//! file's premise — the six role tints asserted below — and its subject is that
//! the change reaches the clear. What an *application* test cannot do is
//! take that window back — `TerminalApp::with_window` takes ownership — so the
//! question this file asks is the one the defect was: did the theme change
//! **reach** `clear_icons` at all? `Window::icon_clears` is the instrument.
//!
//! The two claims are halves of one thing: this file proves the store is
//! emptied on a theme change (and only then), and `software_icons.rs` proves
//! what an emptied store means for the picture.
//!
//! ## The mutation
//!
//! Remove `w.clear_icons()` from `TerminalApp::apply_setting`'s `ui.theme` arm
//! and the third assertion is red with `0` — the tint the painter would hand
//! the resolver has changed, and the cached icons have not.

use emuterra_session::themes::Role;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::window::Window;

/// The six roles `icons::tint_of` resolves, so a theme change can be asked
/// about the whole tint rather than one icon that happened to move.
const ICON_ROLES: [Role; 6] = [
    Role::IconBlue,
    Role::IconGreen,
    Role::IconAmber,
    Role::IconRed,
    Role::IconViolet,
    Role::IconGrey,
];

#[path = "support/private_display.rs"]
mod private_display;

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The tint the painter would hand the resolver for every icon role.
fn tints(cfg: &ChromeConfig) -> Vec<[u8; 4]> {
    ICON_ROLES
        .iter()
        .map(|role| {
            emuterra_ui::icons::tint_of(cfg, Some(*role))
                .unwrap_or_else(|| panic!("{role} is an icon role and has a tint"))
        })
        .collect()
}

/// What the probe saw, carried out of the event loop.
struct Answer {
    clears_before: u64,
    clears_after_theme: u64,
    clears_after_other_key: u64,
    tints_before: Vec<[u8; 4]>,
    tints_after: Vec<[u8; 4]>,
    theme_applied: bool,
    other_applied: bool,
}

struct Probe {
    metrics: emuterra_termgpu::RenderMetrics,
    faces: emuterra_termgpu::Faces,
    settings_path: std::path::PathBuf,
    answer: Option<Answer>,
}

impl winit::application::ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let window = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
            .expect("the CPU-drawn window opens");
        let s = emuterra_session::Settings::default();
        let mut app = emuterra_ui::TerminalApp::with_session(
            "emuterra",
            emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
            self.metrics,
            self.faces.clone(),
            emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
            30,
            ChromeConfig::from_settings(&s),
        )
        .with_window(window)
        .with_settings(&s)
        .with_settings_path(self.settings_path.clone());

        let clears_before = app.icon_clears();
        let tints_before = tints(&app.chrome);

        // The setting the person changes. `emuterra-light`'s six icon roles all
        // differ from the default dark theme's, which is what makes a stale tint
        // a visible mistake rather than a coincidence.
        let theme_applied = app.apply_setting("ui.theme", "emuterra-light");
        let clears_after_theme = app.icon_clears();
        let tints_after = tints(&app.chrome);

        // A key that is **not** the theme must not empty the store: the rule is
        // about what the icons are tinted with, not a blanket clear on every
        // settings write.
        let other_applied = app.apply_setting("ui.scrollbar_width", "10");
        let clears_after_other_key = app.icon_clears();

        self.answer = Some(Answer {
            clears_before,
            clears_after_theme,
            clears_after_other_key,
            tints_before,
            tints_after,
            theme_applied,
            other_applied,
        });
        event_loop.exit();
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        _event: winit::event::WindowEvent,
    ) {
        // Nothing: the window is opened, asked and closed in `resumed`.
    }
}

#[test]
fn a_theme_change_empties_the_icon_store_and_another_key_does_not() {
    emuterra_ui::software::force_cpu_path("the test asks for the CPU path");

    let dir = tempfile::tempdir().expect("a temp dir");
    let mut probe = Probe {
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::Faces::single(face()),
        settings_path: dir.path().join("settings.toml"),
        answer: None,
    };
    // A private display: the test asks for X11, and a window manager is
    // entitled to re-place or lose a window on the person's own display.
    let _display = private_display::PrivateDisplay::start()
        .expect("the test needs an X server without a window manager: install Xvfb");
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::X11)
            .expect("the event loop");
    event_loop
        .run_app(&mut probe)
        .expect("the application runs on the CPU path");

    let answer = probe.answer.expect("the window was opened");
    assert!(
        answer.theme_applied,
        "the theme could not be written, so the case was never reached"
    );
    assert!(
        answer.other_applied,
        "the second setting could not be written, so the control case was never reached"
    );
    assert_eq!(
        answer.clears_before, 0,
        "a fresh window's store was already emptied: something clears icons before a theme \
         change and this test cannot tell why"
    );
    // The premise: the tint the painter resolves really did move, so a kept
    // cache would keep a colour the theme no longer chooses.
    assert_ne!(
        answer.tints_before, answer.tints_after,
        "the two themes give every icon role the same tint, so a stale icon would look right \
         and this test would prove nothing"
    );
    assert_eq!(
        answer.clears_after_theme, 1,
        "the theme change emptied the icon store {} times; one theme change is one clear, and \
         zero is the defect — the cached icons keep the previous theme's colours",
        answer.clears_after_theme
    );
    assert_eq!(
        answer.clears_after_other_key, 1,
        "a key that is not the theme emptied the store again ({} clears): the clear belongs to \
         `ui.theme`, because the icons' pixels are the theme's tint",
        answer.clears_after_other_key
    );
}
