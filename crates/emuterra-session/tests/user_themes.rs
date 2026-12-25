//! User themes from `<config dir>/themes.toml`.
//!
//! One slot of user themes is process-global (the last `themes.toml` read), so the tests
//! hold `LOCK` while they use it.

use std::sync::Mutex;

use emuterra_session::themes::{self, Role, ALL_THEMES};
use emuterra_session::Settings;

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A config dir holding `themes.toml` (when `themes` is `Some`) and a `settings.toml`.
fn dir_with(themes: Option<&str>, settings: &str) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    if let Some(t) = themes {
        std::fs::write(d.path().join("themes.toml"), t).unwrap();
    }
    std::fs::write(d.path().join("settings.toml"), settings).unwrap();
    d
}

fn load(d: &tempfile::TempDir) -> Settings {
    Settings::load(&d.path().join("settings.toml")).expect("settings load")
}

#[test]
fn the_generated_file_reads_back_as_the_built_in_themes() {
    let _g = lock();
    let parsed = themes::parse_user_themes(&themes::write_themes_toml());
    assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
    assert_eq!(parsed.themes.len(), ALL_THEMES.len());
    for built_in in ALL_THEMES {
        let read = parsed
            .themes
            .iter()
            .find(|t| t.name == built_in.name)
            .unwrap_or_else(|| panic!("{} did not read back", built_in.name));
        assert_eq!(read.hex, built_in.hex);
        assert_eq!(read.scrim_alpha, built_in.scrim_alpha);
    }
}

#[test]
fn a_user_theme_adds_a_name_and_inherits_missing_roles_from_the_default() {
    let _g = lock();
    let parsed = themes::parse_user_themes("[sunrise]\n\"accent\" = \"#ffaa33\"\n");
    assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
    let t = parsed.themes[0];
    assert_eq!(t.name, "sunrise");
    assert_eq!(t.hex_of(Role::Accent), "#ffaa33");
    assert_eq!(
        t.hex_of(Role::Surface0),
        themes::fallback().hex_of(Role::Surface0)
    );
}

#[test]
fn a_user_theme_overrides_a_built_in_name_and_inherits_from_that_built_in() {
    let _g = lock();
    let built_in = ALL_THEMES.iter().find(|t| t.name == "dracula").unwrap();
    let parsed = themes::parse_user_themes("[dracula]\n\"accent\" = \"#ff79c6\"\n");
    assert!(parsed.notes.is_empty(), "{:?}", parsed.notes);
    let t = parsed.themes[0];
    assert_eq!(t.hex_of(Role::Accent), "#ff79c6");
    assert_eq!(t.hex_of(Role::Surface1), built_in.hex_of(Role::Surface1));
}

#[test]
fn a_theme_that_fails_the_contrast_audit_is_refused_and_the_pair_is_named() {
    let _g = lock();
    let parsed = themes::parse_user_themes(
        "[murky]\n\"text-primary\" = \"#202020\"\n\"surface-1\" = \"#1e1e1e\"\n",
    );
    assert!(parsed.themes.is_empty(), "a failing theme must not apply");
    assert_eq!(parsed.notes.len(), 1, "{:?}", parsed.notes);
    let note = &parsed.notes[0];
    assert!(note.contains("murky"), "{note}");
    assert!(note.contains("text-primary"), "{note}");
}

#[test]
fn an_unknown_role_or_a_bad_hex_is_refused_with_the_key_named() {
    let _g = lock();
    let parsed = themes::parse_user_themes("[a]\n\"sky\" = \"#112233\"\n");
    assert!(parsed.themes.is_empty());
    assert!(parsed.notes[0].contains("sky"), "{:?}", parsed.notes);

    for bad in ["red", "#12345", "#fff", "#gg0000"] {
        let parsed = themes::parse_user_themes(&format!("[b]\n\"accent\" = \"{bad}\"\n"));
        assert!(parsed.themes.is_empty(), "{bad}");
        assert!(
            parsed.notes[0].contains("accent"),
            "{bad}: {:?}",
            parsed.notes
        );
    }
}

#[test]
fn one_bad_theme_does_not_take_the_good_ones_with_it() {
    let _g = lock();
    let parsed = themes::parse_user_themes(
        "[good]\n\"accent\" = \"#ffaa33\"\n\n[bad]\n\"nope\" = \"#000000\"\n",
    );
    assert_eq!(parsed.themes.len(), 1);
    assert_eq!(parsed.themes[0].name, "good");
    assert_eq!(parsed.notes.len(), 1);
}

#[test]
fn a_malformed_file_gives_the_built_ins_only_and_a_note() {
    let _g = lock();
    let parsed = themes::parse_user_themes("[unclosed\n accent = \n");
    assert!(parsed.themes.is_empty());
    assert_eq!(parsed.notes.len(), 1);
    assert!(
        parsed.notes[0].contains("themes.toml"),
        "{:?}",
        parsed.notes
    );
}

#[test]
fn ui_theme_accepts_a_name_themes_toml_defines_and_the_window_resolves_it() {
    let _g = lock();
    let d = dir_with(
        Some("[aurora-test]\n\"accent\" = \"#33ccaa\"\n"),
        "ui.theme = \"aurora-test\"\n",
    );
    let s = load(&d);
    assert!(s.warnings().is_empty(), "{:?}", s.warnings());
    assert_eq!(s.str_or_default("ui.theme"), "aurora-test");
    let r = themes::resolve("aurora-test");
    assert_eq!(r.problem, None);
    assert_eq!(r.theme.hex_of(Role::Accent), "#33ccaa");
    assert!(themes::selectable_names().contains(&"aurora-test"));
    assert!(themes::selectable_names().contains(&"emuterra-dark"));
    assert_eq!(themes::user_theme_notes_joined(), None);
}

#[test]
fn a_name_themes_toml_does_not_define_is_still_refused() {
    let _g = lock();
    let d = dir_with(None, "ui.theme = \"no-such-theme\"\n");
    let s = load(&d);
    assert!(!s.warnings().is_empty());
    assert_eq!(s.str_or_default("ui.theme"), "emuterra-dark");
    assert!(!themes::selectable_names().contains(&"aurora-test"));
}

#[test]
fn a_reload_picks_up_an_edited_file_and_forgets_a_removed_one() {
    let _g = lock();
    let d = dir_with(Some("[first-test]\n\"accent\" = \"#33ccaa\"\n"), "");
    load(&d);
    assert!(themes::selectable_names().contains(&"first-test"));
    std::fs::write(
        d.path().join("themes.toml"),
        "[second-test]\n\"accent\" = \"#33ccaa\"\n",
    )
    .unwrap();
    load(&d);
    assert!(!themes::selectable_names().contains(&"first-test"));
    assert!(themes::selectable_names().contains(&"second-test"));
    std::fs::remove_file(d.path().join("themes.toml")).unwrap();
    load(&d);
    assert!(!themes::selectable_names().contains(&"second-test"));
}

#[test]
fn a_refused_file_leaves_a_note_for_the_strip_and_keeps_the_built_ins() {
    let _g = lock();
    let d = dir_with(Some("[murky-test]\n\"text-primary\" = \"#202020\"\n"), "");
    load(&d);
    let note = themes::user_theme_notes_joined().expect("a note");
    assert!(note.contains("murky-test"), "{note}");
    assert_eq!(themes::resolve("murky-test").theme.name, "emuterra-dark");
}

#[test]
fn the_config_dir_resolver_names_themes_toml_beside_settings() {
    let p = emuterra_session::paths::Paths::portable(std::path::Path::new("/tmp/x"));
    assert_eq!(p.themes_file(), p.config.join("themes.toml"));
    assert_eq!(p.themes_file().parent(), p.settings_file().parent());
}
