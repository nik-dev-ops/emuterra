//! The window's display backend comes from **its own** settings.
//!
//! ## The defect this pins
//!
//! The setting was inert twice: nothing read it, and the mechanism set
//! `WINIT_UNIX_BACKEND`, which winit removed in 0.29. The app knows its own
//! path — `with_settings_path` is the one door `main.rs` uses — so the app
//! answers, and these tests use that door.
//!
//! No window and no event loop: the answer is a settings read, and a test that
//! needed a display to ask it would be a test of the display.

use emuterra_termgpu::pipeline::Faces;
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::window::DisplayBackend;
use emuterra_ui::TerminalApp;

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application running with `settings`, whose dialog writes `path`.
///
/// This is the shape `main.rs` builds: the settings are composed **before** the
/// app (the file, plus a profile when one was named) and handed over with
/// `with_settings`; the path is the separate answer the settings **dialog**
/// needs.
fn an_app_with(settings: &emuterra_session::Settings, path: &std::path::Path) -> TerminalApp {
    TerminalApp::new(
        "emuterra",
        "sh".into(),
        RenderMetrics::for_test(),
        Faces::single(font()),
        Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_settings(settings)
    .with_settings_path(path)
}

/// An application whose settings are the file at `path`, composed as `main.rs`
/// composes them.
fn an_app_at(path: &std::path::Path) -> TerminalApp {
    let settings = emuterra_session::Settings::load(path).unwrap_or_default();
    an_app_with(&settings, path)
}

#[test]
fn the_app_reads_the_backend_from_its_own_settings_file() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "ui.display_backend = \"x11\"\n").expect("the settings file");

    assert_eq!(
        an_app_at(&path).display_backend(),
        DisplayBackend::X11,
        "the app must honour the settings file it was given"
    );

    std::fs::write(&path, "ui.display_backend = \"wayland\"\n").expect("the settings file");
    assert_eq!(an_app_at(&path).display_backend(), DisplayBackend::Wayland);
}

#[test]
fn a_missing_settings_file_is_auto() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let missing = dir.path().join("absent.toml");
    assert_eq!(
        an_app_at(&missing).display_backend(),
        DisplayBackend::Auto,
        "the first run has no file, and the platform chooses"
    );
}

#[test]
fn a_settings_file_that_cannot_be_read_is_auto() {
    // A directory where the file should be: there, and not readable as a file.
    // A broken setting must not stop the window opening.
    let dir = tempfile::tempdir().expect("a temporary directory");
    assert_eq!(
        an_app_at(dir.path()).display_backend(),
        DisplayBackend::Auto
    );
}

#[test]
fn an_app_without_a_settings_path_is_auto() {
    let settings = emuterra_session::Settings::default();
    let app = TerminalApp::new(
        "emuterra",
        "sh".into(),
        RenderMetrics::for_test(),
        Faces::single(font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    assert_eq!(
        app.display_backend(),
        DisplayBackend::Auto,
        "no settings path means no application settings to honour"
    );
}

#[test]
fn a_profiles_display_backend_is_honoured() {
    // `main.rs` applies the profile **in memory** before it builds the app, so
    // the app's effective settings are the file's values with the profile's on
    // top. A door that re-reads the file loses the profile — the defect this
    // test pins.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "ui.display_backend = \"wayland\"\n\n[profiles.couch]\nui.display_backend = \"x11\"\n",
    )
    .expect("the settings file");

    let mut settings = emuterra_session::Settings::load(&path).expect("the settings load");
    assert_eq!(
        DisplayBackend::from_settings(&settings),
        DisplayBackend::Wayland,
        "the file's base value is the one without a profile"
    );
    settings
        .activate_profile("couch")
        .expect("the profile is in the file");

    assert_eq!(
        an_app_with(&settings, &path).display_backend(),
        DisplayBackend::X11,
        "the profile's `ui.display_backend` must reach the window it configured"
    );
}
