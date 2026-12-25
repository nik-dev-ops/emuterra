//! **Journey 8** — the **Settings**, the way a person changes them.
//!
//! ## What the day looks like
//!
//! 1. the person opens the **Settings** page;
//! 2. **searches** for the font size and changes it;
//! 3. **searches** for the colour scheme and chooses another one;
//! 4. presses **OK** — the chrome is re-laid out and the **file** holds
//!    exactly the change;
//! 5. presses the row's **Reset**, and the default comes back;
//! 6. opens the page again, presses **OK**, and the file holds the default.
//!
//! ## What is measured
//!
//! The file is read back through the **settings loader** (the file the command
//! line reads too), and the chrome is measured on the **painted frame**.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{ChromeConfig, Hit};
use emuterra_ui::session::Session;
use emuterra_ui::settings_page::PageButton;

/// The size the window is drawn at.
const WINDOW: (u32, u32) = (1400, 900);

/// The font size the person types.
const FONT_SIZE: &str = "14";

/// The key of the font size's row.
const FONT_KEY: &str = "terminal.font_size";

/// The key of the colour scheme's row.
const THEME_KEY: &str = "ui.theme";

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window, its settings file and its settings.
fn a_window(path: &std::path::Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let mut app = TerminalApp::with_session(
        "hosts",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
    .with_settings_path(path);
    app.set_window_size(WINDOW);
    app.refresh_hits(WINDOW);
    app
}

/// A key, with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// A letter, as the field would receive it.
fn typed(character: char) -> Key {
    Key {
        code: KeyCode::Char(character),
        ctrl: false,
        shift: false,
        alt: false,
    }
}

/// Presses a key through the window's own door and carries out what it means.
///
/// The Settings page takes the keys it uses, so the press answers `None`: the
/// key went to the page and not to the shell behind it.
fn press(app: &mut TerminalApp, key: Key) {
    assert!(
        app.press(key).is_none(),
        "the key was not the page's: it would have reached the shell behind it"
    );
}

/// The centre of a hit of the Settings page, from the window's own hit map.
fn page_point(app: &mut TerminalApp, hit: Hit) -> (f32, f32) {
    let map = app.refresh_hits(WINDOW);
    let spot = map
        .settings_hits
        .iter()
        .find(|spot| spot.hit == hit)
        .unwrap_or_else(|| {
            panic!(
                "the page draws {hit:?}: {:?}",
                map.settings_hits
                    .iter()
                    .map(|spot| spot.hit)
                    .collect::<Vec<_>>()
            )
        });
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// Clicks a hit of the Settings page, and says what the click landed on.
fn click(app: &mut TerminalApp, hit: Hit) {
    let (x, y) = page_point(app, hit);
    assert_eq!(
        app.click_at(x, y),
        hit,
        "the click landed on another target"
    );
}

/// The colours the painted frame is filled with.
fn frame_colours(app: &mut TerminalApp) -> Vec<[f32; 4]> {
    app.paint_frame(WINDOW)
        .rects
        .iter()
        .map(|rect| rect.color)
        .collect()
}

/// The number of **settings** the file holds.
///
/// The file's own `schema` line is the version marker and not a setting a
/// person changed, so it does not count.
fn assignments(text: &str) -> usize {
    text.lines()
        .filter(|line| {
            let line = line.trim();
            !line.is_empty()
                && !line.starts_with('[')
                && line.contains(" = ")
                && !line.starts_with("schema")
        })
        .count()
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **the settings, the way a person changes them**.
#[test]
fn a_person_changes_the_settings_the_way_a_person_changes_them() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "").expect("the settings file is written");
    let mut app = a_window(&path);
    let mut step = 0;

    // -- 1. the person opens the Settings page -------------------------------
    step += 1;
    println!("STEP {step}: the person opens the Settings page");
    app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Menu, "Settings");
    let rows = app.open_menu_rows();
    let row = rows
        .iter()
        .position(|row| matches!(row.action, emuterra_ui::chrome::ChromeAction::ShowSettings))
        .expect("the Settings menu has a Preferences row");
    assert!(
        app.choose_menu_bar_row(row),
        "the row did not act (note: {:?})",
        app.note()
    );
    assert!(app.settings_page_is_shown(), "the page is not showing");

    // -- 2. searches for the font size ---------------------------------------
    step += 1;
    println!("STEP {step}: the person searches for the font size");
    click(&mut app, Hit::PageSearch);
    for character in "font_size".chars() {
        press(&mut app, typed(character));
    }
    let hits = app.settings_page_hits();
    assert!(
        hits.contains(&FONT_KEY),
        "the search does not find the font size: {hits:?}"
    );

    // -- 3. and changes it ----------------------------------------------------
    step += 1;
    println!("STEP {step}: the person changes the font size");
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        app.settings_page().selected_row,
        Some(FONT_KEY),
        "the jump did not select the font size's row"
    );
    press(&mut app, key(KeyCode::Enter, false, false));
    for character in FONT_SIZE.chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    let rows = app.settings_page_rows();
    let row = rows
        .iter()
        .find(|(key, _)| *key == FONT_KEY)
        .expect("the font size's row is drawn");
    assert!(
        row.1.contains(FONT_SIZE),
        "the row does not show the value the person typed: {:?}",
        row.1
    );

    // -- 4. searches for the colour scheme and chooses another ----------------
    step += 1;
    println!("STEP {step}: the person searches for the colour scheme");
    click(&mut app, Hit::PageSearch);
    for character in "theme".chars() {
        press(&mut app, typed(character));
    }
    let hits = app.settings_page_hits();
    assert!(
        hits.contains(&THEME_KEY),
        "the search does not find the colour scheme: {hits:?}"
    );
    press(&mut app, key(KeyCode::Enter, false, false));
    assert_eq!(
        app.settings_page().selected_row,
        Some(THEME_KEY),
        "the jump did not select the colour scheme's row"
    );
    // The drop-down opens, the arrow moves the highlight and `Enter` picks it.
    press(&mut app, key(KeyCode::Enter, false, false));
    press(&mut app, key(KeyCode::Down, false, false));
    press(&mut app, key(KeyCode::Enter, false, false));
    let names = emuterra_session::themes::ALL_THEME_NAMES;
    let chosen = names[1];
    let rows = app.settings_page_rows();
    let row = rows
        .iter()
        .find(|(key, _)| *key == THEME_KEY)
        .expect("the colour scheme's row is drawn");
    assert!(
        row.1.contains(chosen),
        "the row does not show the scheme the person chose: {:?}",
        row.1
    );

    // -- 5. the person presses OK -----------------------------------------
    step += 1;
    println!("STEP {step}: the person presses OK");
    let before = frame_colours(&mut app);
    click(&mut app, Hit::SettingsButton(PageButton::Ok));
    let after = frame_colours(&mut app);
    let written = std::fs::read_to_string(&path).expect("the settings file is readable");
    let on_disk = emuterra_session::Settings::load(&path).expect("the settings file is readable");
    assert_eq!(
        on_disk.num_or_default(FONT_KEY),
        14.0,
        "the file does not hold the font size the person typed: {written:?}"
    );
    assert_eq!(
        on_disk.str_or_default(THEME_KEY),
        chosen,
        "the file does not hold the colour scheme the person chose: {written:?}"
    );
    assert_eq!(
        assignments(&written),
        2,
        "the file holds more than the two changes: {written:?}"
    );

    // -- 6. the chrome is re-laid out ------------------------------------------
    step += 1;
    println!("STEP {step}: the chrome is re-laid out");
    let new_chrome = ChromeConfig::from_settings(&on_disk);
    let signatures = [
        new_chrome.surface_0,
        new_chrome.surface_1,
        new_chrome.surface_2,
        new_chrome.surface_3,
        new_chrome.accent,
        new_chrome.border,
        new_chrome.text_primary,
    ];
    assert!(
        signatures
            .iter()
            .any(|colour| after.contains(colour) && !before.contains(colour)),
        "the new theme's colours are not on the screen: the chrome was not re-laid out"
    );

    // -- 7. the person presses the row's Reset --------------------------------
    step += 1;
    println!("STEP {step}: the person presses the row's Reset");
    // OK closed the page; it is opened again, and the row is found the way the
    // person found it: through the search.
    assert!(app.show_settings_page(), "the page opens again");
    click(&mut app, Hit::PageSearch);
    for character in "font_size".chars() {
        press(&mut app, typed(character));
    }
    press(&mut app, key(KeyCode::Enter, false, false));
    let index = app
        .settings_page_rows()
        .iter()
        .position(|(key, _)| *key == FONT_KEY)
        .expect("the font size's row is drawn");
    click(&mut app, Hit::PageReset(index));
    let rows = app.settings_page_rows();
    let row = rows
        .iter()
        .find(|(key, _)| *key == FONT_KEY)
        .expect("the font size's row is drawn");
    let default = emuterra_session::defaults::spec_for(FONT_KEY)
        .expect("the font size is a key of the schema")
        .default;
    assert!(
        row.1.contains(default),
        "the row does not hold the default any more: {:?}",
        row.1
    );

    // -- 8. and presses OK again ------------------------------------------
    step += 1;
    println!("STEP {step}: and presses OK again");
    click(&mut app, Hit::SettingsButton(PageButton::Ok));
    let written = std::fs::read_to_string(&path).expect("the settings file is readable");
    let on_disk = emuterra_session::Settings::load(&path).expect("the settings file is readable");
    assert_eq!(
        on_disk.num_or_default(FONT_KEY),
        9.75,
        "the default did not come back: {written:?}"
    );
    assert_eq!(
        on_disk.str_or_default(THEME_KEY),
        chosen,
        "and the colour scheme the person chose is still there: {written:?}"
    );

    println!("JOURNEY 8: {step} steps, and the file holds what the person chose");
}
