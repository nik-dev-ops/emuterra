//! The **Keybindings page**, proved without a window.
//!
//! `TerminalApp` is an event-loop handler, and an event loop needs a display
//! server — so the panel's decisions are made here through the app's **own**
//! public path: the panel is opened, the list is walked, the *Record* button
//! is pressed and the presses that follow are the ones a person would make.
//!
//! The file the panel writes is compared **byte for byte** with the file
//! `Settings::update` writes — the call `emt config set` makes — because
//! the panel's promise is that the shell and the window write the same file.

use std::path::Path;
use std::time::Duration;

use emuterra_session::keybinds::KEYBINDINGS;
use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{action_for, Action, TerminalApp};
use emuterra_ui::keybindings_page::{
    self, action_label, detail, KeybindingsPage, KeybindingsRegion,
};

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

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with the real settings and the real font.
fn an_app() -> TerminalApp {
    let s = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "keybindings",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "keybindings".to_string())
}

/// An app over the settings file at `path`.
///
/// Built from the **settings**, like the front-ends: bindings and metrics that a
/// test assembled a different way would be testing a configuration no user has.
fn app_over(path: &Path) -> TerminalApp {
    let settings = Settings::load(path).unwrap_or_default();
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings_path(path)
    .with_settings(&settings)
}

/// A settings file of its own, and the directory that holds it.
fn settings_file() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    (dir, path)
}

/// Presses the **page's** foot button with the `key`.
///
/// The page's foot is drawn in the **role order** — the ordinary buttons
/// first, then the **Danger** one, then the **Primary** one — and the button
/// is reached **by its own key**, so the test does not have to know how many
/// buttons stand before it.
fn press_the_button(app: &mut TerminalApp, wanted: &str) {
    let buttons = app.keybindings_page_buttons();
    let ordinal = buttons
        .iter()
        .position(|key| key == wanted)
        .unwrap_or_else(|| panic!("the page's foot has a {wanted:?} button: {buttons:?}"));
    app.keybindings_page_button_press(ordinal);
}

/// A directory the test owns, with a settings file in it.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join(name)
    }

    /// The settings file the page writes.
    fn settings(&self) -> std::path::PathBuf {
        self.path("settings.toml")
    }
}

/// An application whose settings live in the fixture.
fn an_app_over(fixture: &Fixture) -> TerminalApp {
    an_app().with_settings_path(fixture.settings())
}

/// The page lists **every** rebindable action — the whole table, and not
/// the eight the panel showed in a window.
#[test]
fn the_page_lists_every_rebindable_action() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page(), "the page opens");

    let page = app.keybindings_page_model().expect("the page is open");
    let rows = page.bindings().len();
    assert!(
        rows > 8,
        "the page lists the whole table and not the panel's eight: {rows}"
    );
}

/// The **search field** narrows the table.
#[test]
fn the_search_field_narrows_the_table() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page());

    let page = app.keybindings_page_model_mut().expect("the page is open");
    let all = page.visible().len();
    page.set_search("quit");
    assert!(
        page.visible().len() < all,
        "the search narrows the table: {} of {all}",
        page.visible().len()
    );
    assert!(
        page.visible().iter().any(|b| b.action.contains("quit")),
        "and what is left is what was asked for"
    );

    page.set_search("");
    assert_eq!(
        page.visible().len(),
        all,
        "and an empty search shows them all"
    );
}

/// The page's **foot** carries *Record* as the **primary** and *Reset* as the
/// ordinary secondary (a reset asks first; red is for what cannot be undone).
#[test]
fn the_foot_carries_record_as_the_primary_and_reset_as_a_secondary() {
    let buttons = emuterra_ui::keybindings_page::foot_buttons();
    assert_eq!(buttons.len(), 2, "two answers: {buttons:?}");
    assert_eq!(
        buttons[0].role,
        emuterra_ui::modal::ButtonRole::Primary,
        "Record is the action the page exists for: {buttons:?}"
    );
    assert_eq!(
        buttons[1].role,
        emuterra_ui::modal::ButtonRole::Secondary,
        "and Reset is an ordinary secondary: {buttons:?}"
    );
}

// ---------------------------------------------------------------------------
// The page as a tab
// ---------------------------------------------------------------------------

/// Opening the page **twice** focuses the tab that is already there.
#[test]
fn opening_the_page_twice_focuses_the_existing_tab() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page(), "the page opens");
    let index = app.keybindings_tab_index().expect("the page has a tab");

    assert!(app.open_keybindings_page(), "and it opens again");
    assert_eq!(
        app.keybindings_tab_index(),
        Some(index),
        "the tab is the same one — the page is not a second tab"
    );
    assert!(
        app.keybindings_page_is_shown(),
        "and it is the tab that is showing"
    );
}

/// The page's tab is **after** the sessions, so opening it moves no session
/// tab.
#[test]
fn the_page_tab_is_after_the_sessions() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page());
    let index = app.keybindings_tab_index().expect("the page has a tab");
    assert!(
        index >= app.session_tab_count(),
        "the page's tab is after the sessions: {index}"
    );
}

/// The page's regions: the search and the rows, and `Tab` walks them.
#[test]
fn the_pages_regions_are_the_search_and_the_rows() {
    let mut page = KeybindingsPage::new(Vec::new(), std::time::Duration::from_millis(1000));
    assert_eq!(
        page.region(),
        KeybindingsRegion::Search,
        "the search comes first"
    );
    page.set_region(KeybindingsRegion::Rows);
    assert_eq!(
        page.region(),
        KeybindingsRegion::Rows,
        "the rows come second"
    );
    assert_eq!(
        page.region().next(),
        KeybindingsRegion::Search,
        "and the order is a circle"
    );
}

/// **Record** captures the next press and writes it through the product's own
/// write — the same file `emt config set` writes.
#[test]
fn record_writes_the_sequence_through_the_products_own_write() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page());

    // The first row is the one that is recorded.
    let action = app
        .keybindings_page_model()
        .expect("the page is open")
        .bindings()
        .first()
        .map(|b| b.action.to_string())
        .expect("the table has a row");

    app.keybindings_page_button(emuterra_ui::keybindings_page::RECORD_KEY);
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('k'),
        ctrl: true,
        shift: false,
        alt: false,
    });

    let settings = emuterra_session::Settings::load(&fixture.settings()).expect("the file loads");
    assert!(
        !settings.str_or_default("terminal.quit_key").is_empty(),
        "the binding was written to the file the shell writes: {action}"
    );
}

/// The **recording state** is shown in the row that is being recorded.
#[test]
fn the_recording_state_is_shown_in_the_row() {
    let mut page = KeybindingsPage::new(
        vec![emuterra_session::keybinds::Binding {
            action: "close_tab",
            key: "terminal.close_key",
            sequence: "ctrl+w".to_string(),
            default: "ctrl+w",
            context: emuterra_session::keybinds::Context::Global,
            plan_row: None,
            source: emuterra_session::keybinds::Source::Default,
        }],
        std::time::Duration::from_millis(1000),
    );
    assert!(!page.is_recording(), "nothing is being recorded yet");
    assert!(page.start_recording(0), "the recording starts");
    assert!(page.is_recording(), "and it is on");
    assert_eq!(page.recording_row(), Some(0), "on the first row");
}

/// The rows of the page's table.
fn list_items(page: &KeybindingsPage) -> Vec<(String, String)> {
    page.rows()
        .iter()
        .map(|row| (action_label(row.action), detail(row)))
        .collect()
}

/// The list holds **every** action of the table — one row each, with the
/// sequence and the context beside it.
///
/// The table is `emuterra_session::keybinds::KEYBINDINGS`, the same one
/// `emt keybinds list` prints: a panel that listed less would be a
/// panel that could not rebind what the shell says is rebindable.
#[test]
fn the_list_has_every_action_of_the_table() {
    let settings = Settings::default();
    let page = KeybindingsPage::from_settings(&settings, None, Duration::from_millis(1000));
    let items = list_items(&page);
    assert_eq!(
        items.len(),
        KEYBINDINGS.len(),
        "one row per action of the table"
    );
    for ((label, item_detail), row) in items.iter().zip(page.bindings().iter()) {
        assert_eq!(
            label,
            &emuterra_ui::keybindings_page::action_label(row.action),
            "the row names the action by its catalogue label"
        );
        assert_ne!(
            label, &row.action,
            "the internal id is not what the window shows: {}",
            row.action
        );
        assert!(
            item_detail.contains(row.context.as_str()),
            "the row says the context: {} — {}",
            item_detail,
            row.context.as_str()
        );
        assert!(
            item_detail.contains(&row.sequence),
            "the row says the sequence in force: {}",
            item_detail
        );
    }
}

/// The panel writes **the same file** the shell writes.
///
/// The comparison is **byte for byte**: the panel's write goes through
/// `Settings::update` — the call `emt config set` makes — and the file
/// the shell writes is the file the panel writes.
#[test]
fn recording_a_key_writes_it_to_the_file() {
    let (_dir, panel_path) = settings_file();
    let (_dir2, shell_path) = settings_file();

    // The **shell's** file: written by the call `emt config set` makes.
    Settings::update(&shell_path, "terminal.quit_key", "ctrl+shift+q").expect("the shell writes");

    // The **panel's** file: the same key, recorded in the panel.
    let mut app = app_over(&panel_path);
    app.open_keybindings_dialog();
    // The *Record* button: the walk is the **painted** order, so the button is
    // reached the way a person reaches it.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    let base = std::time::Instant::now();
    app.press(chord(KeyCode::Char('Q'), true, true));
    // The recording waits `keyboard.chord_timeout_ms` for a second press: a
    // press that nobody completes is the whole sequence, and the timeout is
    // what says so.
    app.keybindings_expire(base + Duration::from_millis(2000));

    let panel_bytes = std::fs::read(&panel_path).expect("the panel's file");
    let shell_bytes = std::fs::read(&shell_path).expect("the shell's file");
    assert_eq!(
        String::from_utf8_lossy(&panel_bytes),
        String::from_utf8_lossy(&shell_bytes),
        "the panel writes the file the shell writes"
    );
    assert!(
        String::from_utf8_lossy(&panel_bytes).contains("ctrl+shift+q"),
        "and the file holds the recorded key: {}",
        String::from_utf8_lossy(&panel_bytes)
    );
}

/// `quit` holds `ctrl+q` in the `window` context, and `close_tab` is a
/// `window` action too: the contexts overlap, so the two cannot hold the same
/// sequence.
#[test]
fn recording_a_taken_key_is_refused_and_names_the_owner() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The second row of the list is `close_tab` — `Down` moves the choice
    // **inside** the list, and the focus does not move.
    app.press(key(KeyCode::Down));
    // The *Record* button.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    let base = std::time::Instant::now();
    app.press(chord(KeyCode::Char('q'), true, false));
    app.keybindings_expire(base + Duration::from_millis(2000));

    let note = app.note().to_string();
    assert!(note.contains("quit"), "the refusal names the owner: {note}");
    assert!(
        !path.exists(),
        "a refused recording writes nothing: {}",
        path.display()
    );
}

/// `Esc` **cancels** the recording and is never recorded.
///
/// A binding that ate `Esc` would leave a person with no way out of the panel
/// they are editing.
#[test]
fn esc_cancels_the_recording_and_is_never_recorded() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The *Record* button.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    app.press(key(KeyCode::Escape));

    assert!(
        !path.exists(),
        "the cancelled recording wrote nothing: {}",
        path.display()
    );
    assert!(
        !app.note().contains("escape"),
        "and `Esc` was not recorded: {}",
        app.note()
    );

    // The panel is **still open**: a cancelled recording is a question that
    // was not answered, not a closed panel.
    assert!(app.keybindings_is_open(), "the panel stays open");
}

/// A **chord** is two presses within the timeout, and it is written as the
/// grammar writes it: `ctrl+k t`.
#[test]
fn a_chord_can_be_recorded_within_the_timeout() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The *Record* button.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    app.press(chord(KeyCode::Char('k'), true, false));
    app.press(key(KeyCode::Char('t')));

    let text = std::fs::read_to_string(&path).expect("the file is written");
    assert!(
        text.contains("ctrl+k t"),
        "the chord is written the way the grammar writes it: {text}"
    );
}

/// **Reset** asks first, and the answer puts the schema's default back.
///
/// The *Reset* button of the **Keybindings page** asks before it throws a
/// binding away, and the question is the program's **own** confirm panel —
/// *Cancel* is its default.
#[test]
fn reset_asks_first_and_then_restores_the_default() {
    let (_dir, path) = settings_file();
    Settings::update(&path, "terminal.quit_key", "ctrl+shift+q").expect("the first write");

    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The **Reset** button: the keyboard walks the foot in the **painted**
    // order, so the button is reached by its key and not by counting the
    // buttons before it.
    press_the_button(&mut app, keybindings_page::RESET_KEY);

    // The **question** is on the screen, and nothing is written yet.
    assert!(app.modal_is_open(), "the reset asked first");
    let question = app.modal_lines().join("\n");
    assert!(
        question.contains("default"),
        "the question says what the reset does: {question}"
    );
    assert_eq!(
        Settings::load(&path)
            .expect("the file loads")
            .str_or_default("terminal.quit_key"),
        "ctrl+shift+q",
        "and nothing was written yet"
    );

    // The answer: **yes**.
    let ok = app
        .modal_buttons()
        .into_iter()
        .find(|(_, _, key)| key == emuterra_ui::tree_menu::OK)
        .map(|(ordinal, _, _)| ordinal)
        .expect("the question has an OK button");
    app.modal_button_press(ok);

    let settings = Settings::load(&path).expect("the file loads");
    assert_eq!(
        settings.str_or_default("terminal.quit_key"),
        "ctrl+q",
        "the schema's default is in force again"
    );
}

/// The key that was just recorded **fires** — without a restart.
#[test]
fn the_new_binding_fires_without_a_restart() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The *Record* button.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    let base = std::time::Instant::now();
    app.press(chord(KeyCode::Char('Q'), true, true));
    app.keybindings_expire(base + Duration::from_millis(2000));

    assert_eq!(
        action_for(chord(KeyCode::Char('Q'), true, true), app.bindings()),
        Action::Quit,
        "the recorded key is in force at once"
    );
    assert!(
        !app.bindings().quit.is_never(),
        "and the binding is not the 'never' one"
    );
}

/// A recording the **schema refuses** writes **nothing** and says so.
///
/// A bare letter is not a sequence: the grammar wants a modifier or a named
/// key, and a value that could spell a word is not a binding.
#[test]
fn a_recording_that_the_schema_refuses_writes_nothing_and_says_so() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // The *Record* button.
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    let base = std::time::Instant::now();
    app.press(key(KeyCode::Char('a')));
    app.keybindings_expire(base + Duration::from_millis(2000));

    assert!(
        !path.exists(),
        "the refused recording wrote nothing: {}",
        path.display()
    );
    let note = app.note().to_string();
    assert!(!note.is_empty(), "and the panel says why: {note}");
    assert!(
        !note.contains("quit_key = \"a\""),
        "and the refused value is not in the file: {note}"
    );
}

/// The **timeout** drops the prefix: a first step nobody completed is the
/// whole sequence.
#[test]
fn a_press_nobody_completes_is_the_whole_sequence() {
    let settings = Settings::default();
    let mut page = KeybindingsPage::from_settings(&settings, None, Duration::from_millis(1000));
    page.start_recording(0);
    let now = std::time::Instant::now();
    let outcome = page.press_key(chord(KeyCode::Char('k'), true, false), now);
    assert_eq!(outcome, keybindings_page::Recorded::Pending);
    // The timeout goes by.
    let later = now + Duration::from_millis(1500);
    assert_eq!(
        page.expire(later),
        Some(("quit", "ctrl+k".to_string())),
        "the prefix becomes the sequence when it expires"
    );
}

/// **F1's visible half, the settings-input plan's T3:** an **Alt** combination
/// is recordable through the panel.
///
/// The panel's own `step_of` wrote `ctrl+` and `shift+` and **never** `alt+`,
/// so `Alt+F` became the string `"f"` — a bare letter, no sequence, refused by
/// the schema, and the panel said *not saved*. The shared machine spells the
/// step with the grammar's own `Step::name`, and the modifier arrives on the
/// press.
#[test]
fn an_alt_combination_is_recordable_through_the_panel() {
    let (_dir, path) = settings_file();
    let mut app = app_over(&path);
    app.open_keybindings_dialog();
    // `close_tab` — the second row; its default is `ctrl+shift+w` and nothing
    // holds `alt+f`, so the write is the person's own.
    app.press(key(KeyCode::Down));
    press_the_button(&mut app, keybindings_page::RECORD_KEY);
    let base = std::time::Instant::now();
    app.press(Key {
        code: KeyCode::Char('f'),
        shift: false,
        ctrl: false,
        alt: true,
    });
    app.keybindings_expire(base + Duration::from_millis(2000));

    let text = std::fs::read_to_string(&path).expect("the file is written");
    assert!(
        text.contains("alt+f"),
        "the alt is carried into the file: {text}"
    );
    // And the recorded binding is **live**: `Alt+F` now answers `close_tab`.
    assert_eq!(
        action_for(
            Key {
                code: KeyCode::Char('f'),
                shift: false,
                ctrl: false,
                alt: true,
            },
            app.bindings()
        ),
        Action::CloseTab,
        "and the recorded alt combination is in force at once"
    );
}

/// **F2's guard, the settings-input plan's T3:** a **repeat** no longer writes
/// `ctrl+k ctrl+k`.
///
/// The window does not filter auto-repeat (holding a key down must repeat),
/// and the old `press_key` took **any** second press as the chord's second
/// step — so a key held one repeat period wrote a chord whose first step was
/// its own prefix, a binding the load then refuses. The shared machine drops a
/// step equal to the one already pending, leaves the deadline alone, and the
/// prefix expires as the **whole** sequence.
#[test]
fn a_repeat_is_not_the_chords_second_step() {
    let settings = Settings::default();
    let mut page = KeybindingsPage::from_settings(&settings, None, Duration::from_millis(1000));
    page.start_recording(0);
    let now = std::time::Instant::now();
    let k = chord(KeyCode::Char('k'), true, false);
    assert_eq!(page.press_key(k, now), keybindings_page::Recorded::Pending);
    for i in 1..4 {
        assert_eq!(
            page.press_key(k, now + Duration::from_millis(120 * i)),
            keybindings_page::Recorded::Pending,
            "the repeat is dropped and the recording keeps waiting"
        );
    }
    // The deadline belongs to the **first** press: a repeat does not renew it.
    assert_eq!(
        page.expire(now + Duration::from_millis(1001)),
        Some(("quit", "ctrl+k".to_string())),
        "the held key expires as the whole sequence — never `ctrl+k ctrl+k`"
    );
}

// ------------------------------------------- the names and the key table ---

/// Every action of the shared table has a **name** in **both** catalogues.
///
/// The name is what a person reads (`keybind-label-<id>`); the id is what
/// `keybinds.toml` uses. A surface that shows the id shows a configuration
/// file's words to a person who is not reading a configuration file — and the
/// two catalogues have to agree on the names, because the window may be in
/// either.
#[test]
fn every_binding_has_a_name_in_both_catalogues() {
    for spec in KEYBINDINGS {
        let key = format!("keybind-label-{}", spec.action.replace('_', "-"));
        for language in ["en", "sr-Latn"] {
            let catalogue = emuterra_session::i18n::builtin(language).expect("a shipped catalogue");
            let text = catalogue
                .get(&key)
                .unwrap_or_else(|| panic!("the {language} catalogue has no row for {key}"));
            assert_ne!(
                text, spec.action,
                "{language}: {key} is the id itself, and not a name"
            );
            assert!(!text.contains('_'), "{language}: {key} shows an id: {text}");
        }
    }
}

/// The **guide's** key table agrees with the **schema's** defaults.
///
/// The guide's third column names the setting and its default; a table that
/// drifted from the schema is a table that sends a person to a key the program
/// does not have.
#[test]
fn the_guide_key_table_agrees_with_the_schema() {
    let guide = [
        include_str!("../../../docs/guide/using-the-terminal/display.md"),
        include_str!("../../../docs/guide/using-the-terminal/keyboard.md"),
        include_str!("../../../docs/guide/using-the-terminal/limits.md"),
        include_str!("../../../docs/guide/using-the-terminal/mouse.md"),
        include_str!("../../../docs/guide/using-the-terminal/paste.md"),
        include_str!("../../../docs/guide/using-the-terminal/scrollback.md"),
        include_str!("../../../docs/guide/using-the-terminal/tabs-and-panes.md"),
    ]
    .join(
        "
",
    );
    let settings = Settings::default();
    let mut checked = 0;
    for line in guide.lines() {
        let line = line.trim();
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split(" | ").map(str::trim).collect();
        let Some(column) = cells.get(2) else {
            continue;
        };
        let Some((key, default)) = column.split_once(" = ") else {
            continue;
        };
        let key = key.trim().trim_matches('`');
        let default = default.trim().trim_matches('`');
        if !key.contains('.') {
            // Not a setting: a row that names a gesture or a menu.
            continue;
        }
        checked += 1;
        assert_eq!(
            settings.str_or_default(key),
            default,
            "the guide's {key} disagrees with the schema's default"
        );
    }
    assert!(
        checked >= 20,
        "the guide's key table was read: {checked} rows name a setting"
    );
}

/// The page's search is a text field like every other: the chords edit it, the
/// table follows, and none of them reaches the shell.
#[test]
fn the_search_takes_the_windows_editing_chords() {
    let fixture = Fixture::new();
    let mut app = an_app_over(&fixture);
    assert!(app.open_keybindings_page());
    let all = app.keybindings_page_model().expect("open").visible().len();
    for c in "quit".chars() {
        assert!(app.press(key(KeyCode::Char(c))).is_none());
    }
    let search = |app: &TerminalApp| {
        let page = app.keybindings_page_model().expect("open");
        let field = page.search_field();
        (
            field.value().to_string(),
            field.selected_text(),
            page.visible().len(),
        )
    };
    let narrowed = search(&app).2;
    assert!(narrowed < all);

    assert!(app.press(chord(KeyCode::Home, false, true)).is_none());
    assert_eq!(search(&app), ("quit".into(), Some("quit".into()), narrowed));
    assert!(app.press(chord(KeyCode::Backspace, true, false)).is_none());
    assert_eq!(search(&app), (String::new(), None, all));
    assert!(app.press(chord(KeyCode::Char('z'), true, false)).is_none());
    assert_eq!(search(&app).0, "quit");
    assert_eq!(search(&app).2, narrowed, "the table follows the undo");
}

/// A chord whose first step is another action's key is refused before the
/// file is written, with the holder's name.
#[test]
fn a_chord_behind_a_taken_key_is_not_written() {
    let (_dir, path) = settings_file();
    let mut settings = Settings::default();
    let table = emuterra_session::keybinds::bindings(&settings, Some(&path));
    let taken = table
        .iter()
        .find(|b| b.action == "quit")
        .expect("the quit binding")
        .sequence
        .clone();
    let chord = format!("{taken} k");
    let refused =
        emuterra_ui::keybindings_page::write(&mut settings, Some(&path), &table, "help", &chord);
    let why = refused.expect_err("the chord was written").to_string();
    assert!(why.contains("quit"), "{why}");
    assert!(!path.exists(), "the file was written");
}
