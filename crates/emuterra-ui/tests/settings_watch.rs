//! K: `emt config set ui.theme …` against a **running** window reaches it without a
//! restart. The watch compares the file with the file as it was last read, so only a key
//! somebody changed in the file is applied.

use std::time::{Duration, Instant};

use emuterra_ui::app::SettingsFileWatch;

fn write(path: &std::path::Path, theme: &str, size: &str, extra: &str) {
    std::fs::write(
        path,
        format!(
            "schema = 1\n\n[ui]\ntheme = \"{theme}\"\n{extra}\n[terminal]\nfont_size = {size}\n"
        ),
    )
    .expect("the settings file is written");
}

#[test]
fn a_key_changed_in_the_file_is_reported_once_and_the_first_read_reports_nothing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let themes = emuterra_session::themes::ALL_THEME_NAMES;
    let (first, second) = (themes[0], themes[1]);
    write(&path, first, "12", "");
    let mut watch = SettingsFileWatch::default();
    let t0 = Instant::now();
    assert!(
        watch.poll(t0, &path).is_empty(),
        "the first read is the baseline"
    );

    std::thread::sleep(Duration::from_millis(30));
    write(&path, second, "12", "");
    // Looked at too soon: the watch only looks every SettingsFileWatch::EVERY.
    assert!(watch.poll(t0 + Duration::from_millis(10), &path).is_empty());
    let later = t0 + SettingsFileWatch::EVERY * 2;
    let changed = watch.poll(later, &path);
    assert_eq!(changed, vec![("ui.theme", second.to_string())]);
    assert!(
        watch
            .poll(later + SettingsFileWatch::EVERY * 2, &path)
            .is_empty(),
        "the same change is not reported twice"
    );

    std::thread::sleep(Duration::from_millis(30));
    write(&path, second, "15", "");
    let changed = watch.poll(later + SettingsFileWatch::EVERY * 4, &path);
    assert_eq!(changed, vec![("terminal.font_size", "15.0".to_string())]);
}

/// A key read only at start (`defaults::APPLIES_AFTER_RESTART`) is left to the
/// next start: `config set` already told the person so.
#[test]
fn a_key_that_needs_a_restart_is_left_to_the_next_start() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let theme = emuterra_session::themes::ALL_THEME_NAMES[0];
    write(&path, theme, "12", "");
    let mut watch = SettingsFileWatch::default();
    let t0 = Instant::now();
    let _ = watch.poll(t0, &path);
    std::thread::sleep(Duration::from_millis(30));
    write(&path, theme, "12", "renderer = \"cpu\"\n");
    assert!(watch
        .poll(t0 + SettingsFileWatch::EVERY * 2, &path)
        .is_empty());
}

/// Every other key reaches the running window: before, only seven keys were
/// watched and `config set ui.sidebar_sort` waited for a restart.
#[test]
fn any_live_key_changed_in_the_file_is_reported() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let theme = emuterra_session::themes::ALL_THEME_NAMES[0];
    write(&path, theme, "12", "");
    let mut watch = SettingsFileWatch::default();
    let t0 = Instant::now();
    let _ = watch.poll(t0, &path);
    std::thread::sleep(Duration::from_millis(30));
    write(&path, theme, "12", "sidebar_sort = \"name\"\n");
    assert_eq!(
        watch.poll(t0 + SettingsFileWatch::EVERY * 2, &path),
        vec![("ui.sidebar_sort", "name".to_string())]
    );
}

/// `update.url` set by `emt config set` reaches the running
/// window — the updater's panel reads the window's image, which this watch keeps current.
#[test]
fn update_url_changed_in_the_file_is_reported_like_a_theme() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let theme = emuterra_session::themes::ALL_THEME_NAMES[0];
    write(&path, theme, "12", "");
    let mut watch = SettingsFileWatch::default();
    let t0 = Instant::now();
    let _ = watch.poll(t0, &path);
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(
        &path,
        format!(
            "schema = 1\n\n[ui]\ntheme = \"{theme}\"\n\n[terminal]\nfont_size = 12\n\n[update]\nurl = \"https://updates.example.invalid/\"\n"
        ),
    )
    .unwrap();
    let changed = watch.poll(t0 + SettingsFileWatch::EVERY * 2, &path);
    assert_eq!(
        changed,
        vec![("update.url", "https://updates.example.invalid/".to_string())]
    );
}
