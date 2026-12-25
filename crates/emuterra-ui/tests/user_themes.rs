//! A theme from the user's `themes.toml` reaches the chrome.
//!
//! ## Why this test lives in the **one-thread** group
//!
//! The user's themes are **process-wide state**: `Settings::load` reads the
//! `themes.toml` beside the settings file and puts it into the process' one
//! user-theme slot ([`emuterra_session::themes::refresh_user_themes`]), and the
//! chrome resolves `ui.theme` out of that slot. Every other test that loads a
//! **settings file without a sibling `themes.toml`** empties the slot again
//! (`NotFound` → the slot is empty), so a test that runs beside them can lose
//! its own theme between the write and the read.
//!
//! That is not a hypothesis: the test failed **2 of 4** runs of the parallel
//! `model` group — once at the accent (the theme was not in force) and once at
//! the refusal note (the notes were not in force) — and passed alone every time.
//! The one-thread `serial` group is the project's own answer for a test that
//! needs a dedicated *schedule* (see `crates/emuterra-ui/tests/serial/main.rs`),
//! and it is where this file sits now.

use emuterra_session::Settings;
use emuterra_ui::chrome::{hex_to_rgba, ChromeConfig};

#[test]
fn the_window_draws_a_user_theme_and_a_refused_one_says_so() {
    let d = tempfile::tempdir().unwrap();
    let themes = d.path().join("themes.toml");
    let settings_file = d.path().join("settings.toml");
    std::fs::write(&settings_file, "ui.theme = \"harbor-ui-test\"\n").unwrap();

    // Accepted: the chrome's accent is the theme's.
    std::fs::write(&themes, "[harbor-ui-test]\n\"accent\" = \"#33ccaa\"\n").unwrap();
    let s = Settings::load(&settings_file).unwrap();
    let cfg = ChromeConfig::from_settings(&s);
    assert_eq!(cfg.theme_problem, None);
    assert_eq!(Some(cfg.accent), hex_to_rgba("#33ccaa"));

    // Refused for contrast: the window stays on the default theme and names the pair.
    std::fs::write(
        &themes,
        "[harbor-ui-test]\n\"text-primary\" = \"#202020\"\n\"surface-1\" = \"#1e1e1e\"\n",
    )
    .unwrap();
    let s = Settings::load(&settings_file).unwrap();
    let cfg = ChromeConfig::from_settings(&s);
    let note = cfg.theme_problem.expect("the strip names the failing pair");
    assert!(note.contains("text-primary"), "{note}");
    assert!(note.contains("harbor-ui-test"), "{note}");
}
