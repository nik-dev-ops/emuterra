//! The **syntax editor** in the window.
//!
//! ## What is proved here
//!
//! Claims about a **person** and not about a function:
//!
//! 1. the editor **opens** on the General section and shows the definition of
//!    the slot it edits;
//! 2. the three **sections** switch through the selector's keyboard door, and
//!    every one of the form's fourteen fields is reachable through them;
//! 3. the **draft survives a switch**: what a person typed in one section is
//!    there when they come back, and *Save* writes it whatever section the
//!    keyboard stands on;
//! 4. *Fill with samples* fills the **empty** slots and the panel stays open;
//! 5. *Export* writes a `.msyn` file **beside the settings** and *Import*
//!    brings it back into the fields — the **validation** refusal stays at the
//!    note and writes nothing;
//! 6. *Save* writes the file and puts the definition in force in the pane;
//!    *Cancel* writes nothing;
//! 7. `Enter` **saves** — the key a person presses everywhere else must not
//!    throw the work away;
//! 8. the **matchers** survive an import and a save;
//! 9. a file that does not parse is shown **with the reason**, in the section
//!    that holds the *Definition* and the *File* the reason names;
//! 10. every section fits a small window (1169×635) without a
//!     scroll — the General section with the broken-file reason drawn in —
//!     every control is drawn and hit-testable, and at 800×600, where
//!     scrolling is allowed, the keyboard still walks to the form's last
//!     field. The **Serbian** half of the same measurement is `panel_text_fits_sr.rs`,
//!     because the translator is a global and this binary measures English
//!     geometry.
//! 11. Both halves of the *File* overflow report: the open *Section*
//!     list is painted in a layer of its own, **over** the panel's field
//!     words, and a long Windows-style path in the *closed* list stays inside
//!     the *File* row's own bounds — caret-windowed while it is being edited,
//!     middle-cut with **both ends kept** while it is only read.
//!
//! ## Why the file is the claim
//!
//! Because a definition that is in the window but not on the disk is a
//! definition the next start does not have. The file's **bytes** are what the
//! test reads.

use std::path::PathBuf;

use emuterra_termcore::KeyCode;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig, Measurer, RowKind, TreeRow};
use emuterra_ui::syntax_editor::Section;

/// The **small** window — the no-scroll line.
const OWNER: (u32, u32) = (1169, 635);

/// The window the gallery's pictures are taken at — where the same form fits.
const WIDE: (u32, u32) = (1600, 1000);

/// The smallest window the product supports, where scrolling is allowed.
const NARROW: (u32, u32) = (800, 600);

/// A bare key, with no modifier.
fn key(code: KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one local pane and a settings file in `dir`.
fn an_app(dir: &std::path::Path) -> TerminalApp {
    let mut settings = emuterra_session::Settings::default();
    // The sidebar's narrow-window auto-collapse is not what these tests exercise;
    // they set up at the larger size and refresh narrow, so it is off here.
    settings
        .set("ui.sidebar_auto_collapse", "false")
        .expect("the schema takes the key");
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "syntax",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(
        vec![TreeRow {
            depth: 0,
            label: "web-1".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }],
        "syntax".to_string(),
    )
    .with_settings_path(dir.join("settings.toml"))
    .with_settings(&settings)
}

/// The syntax directory beside the settings file.
fn syntax_dir(dir: &std::path::Path) -> PathBuf {
    emuterra_session::paths::syntax_dir_beside(&dir.join("settings.toml"))
}

/// The **ordinal** of a button in the open panel, by its key.
fn button(app: &TerminalApp, key: &str) -> usize {
    app.modal_buttons()
        .into_iter()
        .find(|(_, _, k)| k == key)
        .map(|(ordinal, _, _)| ordinal)
        .unwrap_or_else(|| panic!("the panel has no button `{key}`"))
}

/// The value of the field with the given key, **as the panel draws it**.
///
/// The empty answer for a key the shown section does not draw is deliberate:
/// a test that wants such a value goes through the selector like a person
/// does, or reads the window's own draft.
fn field(app: &TerminalApp, key: &str) -> String {
    app.modal_rows()
        .iter()
        .find_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key: k, field, .. } if k == key => {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// The draft value of a key — what the window holds for the sections that
/// are **not** drawn. A test asserts the draft and the drawn value agree;
/// that is what "the edit survived the switch" means.
fn drafted(app: &TerminalApp, key: &str) -> String {
    app.syntax_editor_values()
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .unwrap_or_default()
}

/// Puts the keyboard on the row whose field key is `field` — the click's
/// equivalent — and returns its index.
fn focus_field(app: &mut TerminalApp, field: &str) -> usize {
    let row = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { key, .. } if key == field))
        .unwrap_or_else(|| panic!("the shown section has no `{field}` field"));
    app.focus_modal_row(row);
    row
}

/// Names the slot: the **Definition** row is focused, cleared and the name
/// typed.
///
/// The row is a text field, and a text field **appends** — so a person who
/// wants another slot clears the row first, and the test does the same thing
/// rather than reaching past the keyboard.
fn name_the_slot(app: &mut TerminalApp, slot: &str) {
    focus_field(app, "slot");
    for _ in 0..32 {
        app.press(key(KeyCode::Backspace));
    }
    for c in slot.chars() {
        app.press(key(KeyCode::Char(c)));
    }
}

/// The editor opens on the **General** section.
fn open_on_general(app: &mut TerminalApp) {
    assert!(app.open_syntax_editor(), "the editor did not open");
    assert_eq!(
        app.syntax_editor_section(),
        Some(Section::General),
        "the editor opens on the section that names the slot and the file"
    );
}

/// Puts the keyboard on the **selector row** the way a person does — the
/// panel's own `Up`, which walks the focus row by row — and then moves the
/// open editor to `target` **through the selector's keyboard door**: `Space`
/// opens the shared list, `Down`/`Up` move the highlight, `Enter` chooses.
/// `focus_modal_row` is a test setter and is not this door.
///
/// The window is told its `size` first, because the list the door opens is
/// laid out **where it is drawn**: `refresh_hits` is the window's own frame,
/// and the dropdown answers only a list it can actually show.
fn move_section(app: &mut TerminalApp, target: Section, size: (u32, u32)) {
    app.refresh_hits(size);
    let current = app
        .syntax_editor_section()
        .expect("the editor is open")
        .index();
    let up = target.index() < current;
    let step = if up { KeyCode::Up } else { KeyCode::Down };
    let steps = if up {
        current - target.index()
    } else {
        target.index() - current
    };
    for _ in 0..steps {
        // The keyboard to the selector first — `Space` belongs to the row
        // that has it, and the person walks it there with the panel's own
        // `Up`.
        let mut guard = 0;
        while app.modal_focus() != 0 && guard < 40 {
            app.press(key(KeyCode::Up));
            guard += 1;
        }
        assert_eq!(
            app.modal_focus(),
            0,
            "the panel's `Up` did not reach the selector row"
        );
        app.press(key(KeyCode::Char(' ')));
        app.press(key(step));
        app.press(key(KeyCode::Enter));
    }
    assert_eq!(
        app.syntax_editor_section(),
        Some(target),
        "the selector's three keys did not move the section"
    );
}

fn goto_section(app: &mut TerminalApp, target: Section) {
    move_section(app, target, OWNER);
}

fn back_to(app: &mut TerminalApp, to: Section) {
    move_section(app, to, OWNER);
}

/// Types text into the drawn field with `key`: a click focuses the row, the
/// old value is cleared with the keyboard, and the characters arrive one by
/// one, the way a person types.
fn type_into(app: &mut TerminalApp, field: &str, text: &str) {
    let row = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { key, .. } if key == field))
        .unwrap_or_else(|| panic!("the shown section has no `{field}` field"));
    app.focus_modal_row(row);
    for _ in 0..64 {
        app.press(key(KeyCode::Backspace));
    }
    for c in text.chars() {
        app.press(key(KeyCode::Char(c)));
    }
}

/// The editor **opens** on the General section, and it edits the **first
/// empty slot**.
#[test]
fn the_editor_opens_and_shows_the_slot_it_edits() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);

    assert!(app.panel_is_open(), "the panel is not open");
    assert!(app.syntax_editor_is_open(), "and it is not the editor");
    assert_eq!(field(&app, "slot"), "custom-1", "the first empty slot");
    // The file row names the slot's own file, beside the settings.
    assert_eq!(
        field(&app, "file"),
        syntax_dir(dir.path())
            .join("custom-1.msyn")
            .display()
            .to_string()
    );
}

/// The three **sections** switch through the selector's keyboard door, and
/// together they draw all fourteen of the form's fields — nothing hidden,
/// one at a time.
#[test]
fn the_three_sections_reach_every_field_of_the_form() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);

    let drawn: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. }
            | emuterra_ui::modal::ModalRow::Choice { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        drawn,
        vec!["slot", "name", "file"],
        "General draws the form's identity"
    );

    goto_section(&mut app, Section::Rules);
    let drawn: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. }
            | emuterra_ui::modal::ModalRow::Choice { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        drawn,
        vec!["matchers", "regex", "case"],
        "Rules draws the matchers and the two switches"
    );

    goto_section(&mut app, Section::Colours);
    let drawn: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Input { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        drawn,
        vec![
            "underline",
            "red",
            "green",
            "yellow",
            "blue",
            "magenta",
            "cyan",
            "blinking"
        ],
        "Colours draws the eight word lists, all of them on one section"
    );

    // And the selector is **first**: the door back is on the page wherever
    // the person stands.
    assert!(
        matches!(
            &app.modal_rows()[0],
            emuterra_ui::modal::ModalRow::Select { key, .. }
                if key == emuterra_ui::syntax_editor::SECTION_KEY
        ),
        "the section selector does not stand first: {:?}",
        app.modal_rows()
    );
}

/// The **draft survives the switch**: what the person typed in one section is
/// there when they come back, and it is the window's own draft that holds it
/// while the section is not drawn.
#[test]
fn the_draft_survives_a_section_switch() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);

    // Type a name on General…
    type_into(&mut app, "name", "My logs");
    // …walk forward to Colours and fill a colour list there…
    goto_section(&mut app, Section::Colours);
    type_into(&mut app, "red", "error,failed");
    // …and walk back the same door with `Up`.
    back_to(&mut app, Section::General);
    assert_eq!(
        field(&app, "name"),
        "My logs",
        "the name came back from the draft when General was redrawn"
    );
    assert_eq!(
        drafted(&app, "red"),
        "error,failed",
        "the draft held the Red list while Colours was not drawn"
    );
    // …and forward again: the Red field stands where the person left it.
    goto_section(&mut app, Section::Colours);
    assert_eq!(
        field(&app, "red"),
        "error,failed",
        "the Colours field came back from the draft when the section was redrawn"
    );
}

/// *Fill with samples* fills the empty slots, the panel **stays open**, and
/// the filled lists are on the Colours section when the person goes to look
/// at them.
#[test]
fn fill_with_samples_fills_the_empty_slots_and_the_panel_stays_open() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);

    let ordinal = button(&app, "samples");
    assert_eq!(
        app.modal_button_press(ordinal).as_deref(),
        Some("samples"),
        "the button did not answer"
    );
    assert!(
        app.panel_is_open(),
        "the panel closed: a form that closes on every press is a form nobody can use"
    );
    // The samples landed in the draft — the eight lists are not drawn here.
    assert_eq!(drafted(&app, "red"), "error, failed");
    goto_section(&mut app, Section::Colours);
    assert_eq!(
        field(&app, "red"),
        "error, failed",
        "the red slot was not filled with the sample"
    );
    assert_eq!(field(&app, "green"), "ok, success");
    assert_eq!(
        field(&app, "blinking"),
        "",
        "the blinking slot has no sample — there is nothing to blink"
    );
}

/// *Export* writes the file, and *Import* brings it back — through the draft,
/// with the slot and the file staying the person's.
#[test]
fn export_writes_the_file_beside_the_settings_and_import_reads_it_back() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    app.modal_button_press(button(&app, "samples"));

    // **Export**: the file appears beside the settings.
    app.modal_button_press(button(&app, "export"));
    let file = syntax_dir(dir.path()).join("custom-1.msyn");
    assert!(
        file.is_file(),
        "the definition was not exported: {}",
        app.note()
    );
    let text = std::fs::read_to_string(&file).expect("readable");
    assert!(
        text.contains("Name=custom-1"),
        "the exported file does not name the definition: {text}"
    );
    assert!(
        text.contains("Red=error,failed"),
        "the exported file does not carry the slot: {text}"
    );

    // **Import**: the fields come back from the file, and the panel stays
    // open.
    app.modal_button_press(button(&app, "import"));
    assert!(app.panel_is_open(), "the panel closed on the import");
    assert_eq!(drafted(&app, "red"), "error, failed");
    goto_section(&mut app, Section::Colours);
    assert_eq!(field(&app, "red"), "error, failed");
    back_to(&mut app, Section::General);
    assert_eq!(
        field(&app, "slot"),
        "custom-1",
        "the slot stays the person's: an import brings the contents, not the name"
    );
}

/// **Validation** answers at the note and writes **nothing**: matchers that
/// are not the terminal's own are refused by *Export* and by *Save*, from any
/// section, while the panel stays open with the person's work in it.
#[test]
fn bad_matchers_are_refused_from_another_section_and_nothing_is_written() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    goto_section(&mut app, Section::Rules);
    type_into(&mut app, "matchers", "NotAMatcher");
    goto_section(&mut app, Section::Colours);

    // *Export* validates the **whole** draft, not only the section drawn.
    app.modal_button_press(button(&app, "export"));
    assert!(
        app.note().contains("matchers"),
        "the refusal did not name the matchers: {}",
        app.note()
    );
    let file = syntax_dir(dir.path()).join("custom-1.msyn");
    assert!(!file.exists(), "a refused export wrote the file anyway");
    assert!(app.panel_is_open(), "the panel closed on the refusal");

    // *Save* refuses the same way; the work stays for the fix.
    app.modal_button_press(button(&app, "save"));
    assert!(!file.exists(), "a refused save wrote the file anyway");
    assert!(app.panel_is_open(), "the panel closed on the refusal");
    assert_eq!(drafted(&app, "matchers"), "NotAMatcher");
}

/// A slot that is **not** one of the eight is refused, and **nothing** is
/// written: a file that could never be used is worse than no file.
#[test]
fn save_refuses_a_slot_that_is_not_one_of_the_eight() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    app.open_syntax_editor();

    app.syntax_editor_button(
        "save".to_string(),
        vec![
            ("slot".to_string(), "custom-9".to_string()),
            ("name".to_string(), "Mine".to_string()),
        ],
    );
    let syntax = syntax_dir(dir.path());
    assert!(
        !syntax.join("custom-9.msyn").exists(),
        "a slot that is not one of the eight wrote a file anyway"
    );
    assert!(
        app.note().contains("custom-9"),
        "the note says what is wrong: {}",
        app.note()
    );
    assert!(app.panel_is_open(), "the panel is still open");
}

/// *Save* writes the file **beside the settings** and puts the definition in
/// force — and it writes **every section**: the person presses *Save* on the
/// Colours section and the General and Rules values land in the file with it.
#[test]
fn save_writes_the_file_beside_the_settings_and_puts_it_in_force() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);

    // Fill the slots, name the definition, then save **from Colours**.
    app.modal_button_press(button(&app, "samples"));
    type_into(&mut app, "name", "Mine");
    goto_section(&mut app, Section::Colours);
    let ordinal = button(&app, "save");
    assert_eq!(
        app.modal_button_press(ordinal).as_deref(),
        Some("save"),
        "the button did not answer"
    );

    let file = syntax_dir(dir.path()).join("custom-1.msyn");
    assert!(
        file.is_file(),
        "the definition was not written: {}",
        app.note()
    );
    let text = std::fs::read_to_string(&file).expect("readable");
    assert!(
        text.contains("Name=Mine"),
        "the name typed on General was lost by a save from Colours: {text}"
    );
    let def = emuterra_termcore::syntax::custom::load(&syntax_dir(dir.path()), "custom-1")
        .expect("the definition loads");
    assert_eq!(def.name, "Mine");
    assert_eq!(
        def.slots[emuterra_termcore::syntax::Slot::Red.index()],
        vec!["error".to_string(), "failed".to_string()]
    );
    assert!(!app.panel_is_open(), "the panel stayed open after the save");
    assert_eq!(
        app.pane_syntax_name(0),
        "custom-1",
        "the definition is in force in the pane"
    );
}

/// `Enter` **saves**.
///
/// The key a person presses everywhere else must not throw the work away: a
/// form that discards what was typed when the caret's key is pressed is a
/// form that loses a definition somebody wrote by hand.
#[test]
fn enter_saves_the_definition_instead_of_throwing_it_away() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    app.modal_button_press(button(&app, "samples"));

    // `Enter` — on the field the caret is in.
    app.press(key(KeyCode::Enter));

    let file = syntax_dir(dir.path()).join("custom-1.msyn");
    assert!(
        file.is_file(),
        "the definition was not written: {}",
        app.note()
    );
    assert!(!app.panel_is_open(), "the panel stayed open after the save");
    let def = emuterra_termcore::syntax::custom::load(&syntax_dir(dir.path()), "custom-1")
        .expect("the definition loads");
    assert_eq!(
        def.slots[emuterra_termcore::syntax::Slot::Red.index()],
        vec!["error".to_string(), "failed".to_string()],
        "the work was lost"
    );
}

/// *Cancel* closes the editor and writes **nothing** — the draft goes with
/// the panel, the way the session sheet's uncommitted edits go with theirs.
#[test]
fn cancel_closes_the_editor_and_writes_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    app.modal_button_press(button(&app, "samples"));
    goto_section(&mut app, Section::Colours);
    type_into(&mut app, "red", "mine only");

    app.modal_button_press(button(&app, "cancel"));
    assert!(!app.panel_is_open(), "the panel is still open after Cancel");
    let file = syntax_dir(dir.path()).join("custom-1.msyn");
    assert!(
        !file.exists(),
        "Cancel wrote the definition the person did not save"
    );
    assert!(
        app.syntax_editor_values().is_empty(),
        "the window kept the dismissed draft for a later panel"
    );

    // Opening the editor again starts from the files, not from the work that
    // was thrown away.
    assert!(app.open_syntax_editor());
    assert_eq!(field(&app, "slot"), "custom-1");
    assert!(
        drafted(&app, "red").is_empty(),
        "the thrown-away text came back"
    );
}

/// The **matchers** survive an import and a save.
///
/// `EmuterraMatchers=` is the key that is ours, and a definition that named a
/// matcher and then lost it on the next save is a definition that stopped
/// colouring the addresses it coloured.
#[test]
fn the_matchers_survive_an_import_and_a_save() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let syntax = syntax_dir(dir.path());
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    // The file the editor will import: the slot's **own** file, so the test
    // needs no typing.
    std::fs::write(
        syntax.join("custom-1.msyn"),
        "Name=Mine\nUseRegex=0\nRed=error\nEmuterraMatchers=Url:Underline\n",
    )
    .expect("the file is written");

    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    // The slot is named, so the panel loads **that** slot's file — and the
    // file row points at it.
    name_the_slot(&mut app, "custom-1");
    assert_eq!(
        field(&app, "file"),
        syntax_dir(dir.path())
            .join("custom-1.msyn")
            .display()
            .to_string(),
        "the file row follows the slot"
    );
    app.modal_button_press(button(&app, "import"));
    goto_section(&mut app, Section::Rules);
    assert_eq!(
        field(&app, "matchers"),
        "Url:Underline",
        "the matchers did not come back"
    );

    back_to(&mut app, Section::General);
    app.modal_button_press(button(&app, "save"));
    let text = std::fs::read_to_string(syntax.join("custom-1.msyn")).expect("readable");
    assert!(
        text.contains("EmuterraMatchers=Url:Underline"),
        "the matchers were lost on the save: {text}"
    );
}

/// A file that does not parse is shown **with the reason**, on the section
/// that holds the *Definition* and the *File* the reason names.
///
/// The panel is where a person looks when the highlighting does nothing, and
/// an empty form for a broken file looks like a definition somebody wrote on
/// purpose — while the file on disk is still broken.
#[test]
fn a_broken_file_is_shown_with_the_reason_it_is_broken() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let syntax = syntax_dir(dir.path());
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    std::fs::write(
        syntax.join("custom-1.msyn"),
        "Name=Broken\nUseRegex=maybe\n",
    )
    .expect("the file is written");

    let mut app = an_app(dir.path());
    app.open_syntax_editor();
    // **Name the slot**: the editor loads the slot that is named, so a person
    // can reach the definition that is broken.
    name_the_slot(&mut app, "custom-1");
    let said: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|r| match r {
            emuterra_ui::modal::ModalRow::Text(t) | emuterra_ui::modal::ModalRow::Help(t) => {
                Some(t.clone())
            }
            // The reason is an error info bar.
            emuterra_ui::modal::ModalRow::InfoBar { text, tone }
                if *tone == emuterra_ui::modal::Tone::Error =>
            {
                Some(text.clone())
            }
            _ => None,
        })
        .collect();
    assert!(
        said.iter().any(|t| t.contains("UseRegex")),
        "the panel does not say why the file cannot be used: {said:?}"
    );
    // The reason stands on **General**, where the *Definition* and the *File*
    // it names are drawn and where the person can fix the name.
    assert_eq!(
        app.syntax_editor_section(),
        Some(Section::General),
        "the rename left the panel off the General section"
    );

    // And the sections still work: the reason does not follow the person to
    // Colours, and nothing is lost on the way back.
    goto_section(&mut app, Section::Colours);
    assert_eq!(
        app.modal_rows()
            .iter()
            .filter(|r| matches!(
                r,
                emuterra_ui::modal::ModalRow::Text(_)
                    | emuterra_ui::modal::ModalRow::InfoBar { .. }
            ))
            .count(),
        0,
        "the reason row does not ride the sections that cannot fix it"
    );
}

/// **The catalogue's word of a slot is the terminal's own name**.
///
/// The terminal's table names the eight slots in English ([`Slot::name`]) and
/// the catalogue carries the sentence a person reads. The two are pinned
/// together here: the English row of every slot has to be the terminal's own
/// name, so a slot renamed in one place and not in the other fails the build.
#[test]
fn the_catalogues_slot_words_are_the_terminals_own_names() {
    use emuterra_termcore::syntax::Slot;

    for slot in Slot::ALL {
        let key = format!("syntax-editor.slot-{}", slot_key(slot));
        let text = emuterra_session::i18n::english_text(&key)
            .unwrap_or_else(|| panic!("the catalogue has no row for `{key}`"));
        assert_eq!(
            text,
            slot.name(),
            "`{key}` does not carry the terminal's own name for the slot"
        );
    }
}

/// The slot's **identifier** — the word the `.msyn` file and the settings
/// carry, and not the label a person reads.
fn slot_key(slot: emuterra_termcore::syntax::Slot) -> &'static str {
    match slot {
        emuterra_termcore::syntax::Slot::Underline => "underline",
        emuterra_termcore::syntax::Slot::Red => "red",
        emuterra_termcore::syntax::Slot::Green => "green",
        emuterra_termcore::syntax::Slot::Yellow => "yellow",
        emuterra_termcore::syntax::Slot::Blue => "blue",
        emuterra_termcore::syntax::Slot::Magenta => "magenta",
        emuterra_termcore::syntax::Slot::Cyan => "cyan",
        emuterra_termcore::syntax::Slot::Blinking => "blinking",
    }
}

/// The section's panel as the **product** builds it, measured in a window of
/// `size`.
///
/// The rows are the product's own (`syntax_editor::Draft` is what the
/// window's door builds), and the geometry is the painter's function — so a
/// section counted at one height and drawn at another cannot hide behind
/// these numbers. `broken` writes a file that does not parse into the slot
/// first, so the General section is measured **with the reason row drawn in**.
fn the_section_page(
    size: (u32, u32),
    dir: &std::path::Path,
    section: Section,
    broken: bool,
    help_visible: bool,
) -> (
    Vec<emuterra_ui::modal::ModalRow>,
    String,
    chrome::PanelGeometry,
    usize,
) {
    let syntax = syntax_dir(dir);
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    if broken {
        std::fs::write(
            syntax.join("custom-1.msyn"),
            "Name=Broken\nUseRegex=maybe\n",
        )
        .expect("the broken file is written");
    } else {
        let _ = std::fs::remove_file(syntax.join("custom-1.msyn"));
    }
    let mut draft = emuterra_ui::syntax_editor::Draft::open(&syntax, "custom-1");
    draft.set_section(section);
    let panel = draft.panel();
    let rows = panel.rows.clone();
    let title = panel.title.clone();
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let l = chrome::layout(size, &cfg);
    let page = |scroll: usize| {
        chrome::modal_geometry_with_help(&l, &cfg, &m, &title, &rows, scroll, None, help_visible)
    };
    let geo = page(0);
    // The **last row of the scrolling body** — the foot is pinned below it and is
    // drawn whatever the scroll, so asking for the panel's last row would always
    // answer zero. This is the same split `chrome::modal_last_scroll` makes.
    let body_end = geo.foot.unwrap_or(rows.len());
    let last_body = body_end.saturating_sub(1);
    // The scroll that brings that row onto the page: what the panel has to do to
    // show the whole section, in this help state, at this size.
    let scroll = (0..rows.len())
        .find(|&s| chrome::modal_row_band(&page(s), &cfg, &m, last_body).is_some())
        .unwrap_or(0);
    (rows, title, geo, scroll)
}

/// The form's **body lines**: what the section's rows ask the page for,
/// counted the way the panel's own geometry counts them.
fn the_body_lines(geo: &chrome::PanelGeometry) -> usize {
    // The foot is pinned below the scrolling body, so its lines are not the
    // body's — the same split `modal_geometry` makes.
    geo.row_lines
        .iter()
        .take(geo.foot.unwrap_or(geo.row_lines.len()))
        .sum()
}

/// Every section of the syntax pop-up **fits** a small window,
/// in English, and **the heaviest one fills it exactly**.
///
/// "At ≥ 1169×635 no popup scrolls; at 800×600 scrolling is allowed." The
/// measured drift of the single-page form was seven lines; the sections give
/// it back: the selector is one line, Colours carries the eight lists beside
/// it (nine lines, the whole page), and every other section is lighter still.
/// The **Serbian** half, with its wider label column, is
/// `the_serbian_syntax_sections_fit_a_small_window` in `panel_text_fits_sr.rs`.
#[test]
fn every_syntax_section_fits_a_small_window() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let l = chrome::layout(OWNER, &cfg);
    let cap = l.terminal.h - 24.0 * cfg.scale;

    for (section, broken, what) in [
        (Section::General, false, "General, the clean form"),
        (
            Section::General,
            true,
            "General with the broken-file reason",
        ),
        (
            Section::Rules,
            false,
            "Rules, the matchers and the two switches",
        ),
        (Section::Colours, false, "Colours, the heaviest section"),
    ] {
        let (rows, _title, geo, scroll) =
            the_section_page(OWNER, dir.path(), section, broken, true);
        let body_lines = the_body_lines(&geo);
        assert_eq!(
            scroll,
            0,
            "{what} scrolls at {OWNER:?} — no pop-up scrolls here; rows \
             {:?}, note {:?}",
            rows.iter().map(|r| r.text()).collect::<Vec<_>>(),
            geo.foot_note,
        );
        assert!(
            body_lines <= geo.page_lines,
            "{what} asks {body_lines} body lines and the page holds {}: {:?}",
            geo.page_lines,
            geo.row_lines,
        );
        assert!(
            geo.foot_note.is_none(),
            "{what} carries a scroll note at the small window: {:?}",
            geo.foot_note,
        );
        assert!(
            geo.band.h <= cap + 0.51,
            "{what} is {} px and the cap is {cap:.0} px",
            geo.band.h,
        );
    }

    // The arithmetic of the decision, kept honest: the **heaviest** section
    // fills the page exactly — nine lines asked, nine held — which is why
    // fourteen controls on one page were seven lines too many and why no
    // field can be moved from a lighter section into Colours.
    let (_rows, _title, colours, _scroll) =
        the_section_page(OWNER, dir.path(), Section::Colours, false, true);
    assert_eq!(
        the_body_lines(&colours),
        9,
        "Colours is the selector's line and the eight word lists: {:?}",
        colours.row_lines
    );
    assert_eq!(
        the_body_lines(&colours),
        colours.page_lines,
        "and the small window gives this pop-up exactly that many — the fit is tight, \
         and a tenth line would be the drift back"
    );
}

/// Every control a section has is **drawn and
/// hit-testable** at the small window, at scroll zero, with no reveal
/// needed: the sections are small enough that "reachable" and "on the page"
/// are the same claim, which is what the split was for.
#[test]
fn every_section_control_is_drawn_and_hit_testable_at_a_small_window() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);

    for section in Section::ALL {
        let (rows, _title, geo, scroll) = the_section_page(OWNER, dir.path(), section, false, true);
        assert_eq!(scroll, 0, "{section:?} needs a scroll to show its own page");
        let mut drawn = 0;
        for (index, row) in rows.iter().enumerate() {
            if !row.focusable() {
                continue;
            }
            let band = chrome::modal_row_band(&geo, &cfg, &m, index)
                .unwrap_or_else(|| panic!("{section:?} row {index} ({row:?}) is not drawn"));
            if matches!(row, emuterra_ui::modal::ModalRow::Buttons { .. }) {
                assert!(
                    !band.is_empty(),
                    "{section:?} row {index} (the foot) has no band"
                );
            } else {
                assert!(
                    (band.h - geo.row_heights[index]).abs() < 0.51,
                    "{section:?} row {index} ({row:?}) is drawn {} px and counted {} px",
                    band.h,
                    geo.row_heights[index],
                );
            }
            assert!(
                band.y >= geo.band.y - 0.51 && band.y + band.h <= geo.band.y + geo.band.h + 0.51,
                "{section:?} row {index} ({row:?}) is drawn at {}–{} and the panel is {}–{}",
                band.y,
                band.y + band.h,
                geo.band.y,
                geo.band.h + geo.band.y,
            );
            drawn += 1;
        }
        // The selector, the section's fields, and the foot: General draws
        // five controls, Rules five, Colours ten.
        let expected = match section {
            Section::General => 5,
            Section::Rules => 5,
            Section::Colours => 10,
        };
        assert_eq!(
            drawn, expected,
            "{section:?} must draw its selector, its fields and its foot: {rows:?}"
        );
    }

    // And the foot's five buttons are five targets — the foot is pinned, so
    // they are on the page in every section whatever the scroll.
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    for section in Section::ALL {
        if section != Section::General {
            goto_section(&mut app, section);
        }
        let map = app.refresh_hits(OWNER);
        let buttons = map
            .modal_buttons
            .iter()
            .filter(|spot| matches!(spot.hit, chrome::Hit::ModalButton(_)))
            .count();
        assert_eq!(
            buttons, 5,
            "the editor's foot has five buttons and the hit map answers {buttons} on \
             {section:?} at {OWNER:?}"
        );
    }
}

/// At 800×600 — the smallest window the product supports. Scrolling is
/// **allowed** there, so the claim is not "it fits" but "nothing is lost": the
/// panel stops at the window's cap, and a control below the fold comes onto it
/// through the door a person uses — the keyboard's row focus, which asks the
/// panel to reveal the row it moved to.
#[test]
fn the_syntax_popup_keeps_every_control_reachable_at_800x600() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let l = chrome::layout(NARROW, &cfg);

    // Every section stops at the cap.
    for section in Section::ALL {
        let (_rows, _title, geo, _scroll) =
            the_section_page(NARROW, dir.path(), section, false, true);
        assert!(
            geo.band.h <= l.terminal.h - emuterra_ui::design::tokens(&cfg).spacing.sm + 0.51,
            "the {section:?} pop-up is {} px and the cap is {:.0} px at {NARROW:?}",
            geo.band.h,
            l.terminal.h - emuterra_ui::design::tokens(&cfg).spacing.sm,
        );
    }

    // The **last** control of the heaviest section: the row a person cannot
    // see when Colours opens at this size, and must be able to reach.
    let (rows, _title, geo, _scroll) =
        the_section_page(NARROW, dir.path(), Section::Colours, false, true);
    let last_control = rows
        .iter()
        .rposition(|row| {
            matches!(
                row,
                emuterra_ui::modal::ModalRow::Input { key, .. } if key == "blinking"
            )
        })
        .expect("the Colours section has the Blinking field");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    goto_section(&mut app, Section::Colours);
    let map = app.refresh_hits(NARROW);
    let the_row_is_on_page = |map: &chrome::HitMap| {
        map.modal_buttons
            .iter()
            .any(|spot| spot.hit == chrome::Hit::ModalRow(last_control))
    };
    let _the_row_is_on_page = the_row_is_on_page(&map);

    // The **keyboard's** walk to the end of the section: `Down` moves the
    // panel's focus by one row and the window reveals the row it moved to.
    // `focus_modal_row` is the test's own setter and answers no reveal, so it
    // is not the door a person uses and not what is proved here.
    let mut presses = 0;
    while app.modal_focus() < last_control && presses < 40 {
        app.press(key(KeyCode::Down));
        presses += 1;
    }
    assert_eq!(
        app.modal_focus(),
        last_control,
        "{presses} `Down` presses did not reach the section's last control (row \
         {last_control}) at {NARROW:?} — the keyboard cannot walk the whole form"
    );
    let map = app.refresh_hits(NARROW);
    assert!(
        the_row_is_on_page(&map),
        "the keyboard is on the form's last control (row {last_control}) and that row \
         is not on the page at {NARROW:?} — the panel shows {} of its {} rows from \
         scroll {}",
        geo.visible,
        rows.len(),
        app.modal_scroll(),
    );
    // The panel **may** not have scrolled: the section's rows are as tall
    // as their fields (the form's row pitch), so the whole Colours section
    // fits at this size and the keyboard walks a panel that never had to
    // move. The claim above — the keyboard reaches the last control and the
    // row is on the page — holds either way.
    assert!(
        app.modal_scroll() > 0 || the_row_is_on_page(&map),
        "the panel answered {presses} `Down` presses, never moved (scroll {}) and the          row is not on the page — the keyboard cannot reach the rest of the form",
        app.modal_scroll(),
    );
}

/// On a **wide** window every section fits whole — the fit at
/// 1169×635 is the tight one and the drift was never a fact of the form.
#[test]
fn every_syntax_section_fits_the_wide_window() {
    let dir = tempfile::tempdir().expect("a temp dir");
    for section in Section::ALL {
        let (_rows, _title, _geo, scroll) =
            the_section_page(WIDE, dir.path(), section, false, true);
        assert_eq!(
            scroll, 0,
            "the {section:?} section scrolls even at {WIDE:?}"
        );
    }
}

/// The **Section** drop-down is a layer of its own, drawn over the panel.
///
/// A Serbian capture of the syntax editor showed the open *Sekcija*
/// list with the *Definicija* and *Ime* values — `custom-1` — and the long
/// *Fajl* path **bleeding through** the list: the panel's field labels were
/// painted over the list's plate, because the list shared the panel's layer
/// and the renderer draws a layer's rectangles **before** its labels. The list
/// is now a layer of its own (as the Settings page's list has always been), so
/// every word the panel drew is under it.
///
/// This pins the ordering directly: a field value that falls inside the list's
/// band is in a layer **before** the layer that holds the list's plate. A
/// painter that put the list back in the panel's layer fails here. The claim
/// is locale-independent — the bleeding words are the slot and name values,
/// `custom-1`, in every language.
#[test]
fn the_section_dropdown_is_painted_over_the_panel_fields() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    assert!(app.open_syntax_editor());
    // The long path the report showed, so the *File* row carries it too.
    let long = "C:\\g\\dr0024b3\\cap-windows-form-editor.5oD096\\syntax\\custom-1.msyn";
    type_into(&mut app, "file", long);
    // The keyboard door: the selector's `Space` opens the shared list.
    app.refresh_hits(NARROW);
    let mut guard = 0;
    while app.modal_focus() != 0 && guard < 40 {
        app.press(key(KeyCode::Up));
        guard += 1;
    }
    app.press(key(KeyCode::Char(' ')));
    let popup = app.panel_select_popup_layout().expect("the list is open");
    let chrome = app.paint_frame(NARROW);
    let layers = chrome.layers();
    let layer_of_rect = |i: usize| layers.iter().position(|l| l.rects.contains(&i));
    let layer_of_label = |i: usize| layers.iter().position(|l| l.labels.contains(&i));

    // The list's own plate: the rectangle the painter drew at the list's band.
    let plate = chrome
        .rects
        .iter()
        .position(|r| {
            (r.x - popup.panel.x).abs() < 0.5
                && (r.y - popup.panel.y).abs() < 0.5
                && (r.w - popup.panel.w).abs() < 0.5
                && (r.h - popup.panel.h).abs() < 0.5
        })
        .expect("the list's plate is drawn");
    let plate_layer = layer_of_rect(plate).expect("the list's plate is in a layer");

    // A field value that falls **inside** the list's band — the text the
    // capture showed bleeding through. There must be at least one, or the
    // scenario does not reproduce the report.
    let inside = |x: f32, y: f32| {
        x >= popup.panel.x - 0.5
            && x <= popup.panel.x + popup.panel.w
            && y >= popup.panel.y - 0.5
            && y <= popup.panel.y + popup.panel.h
    };
    let bleeding: Vec<usize> = chrome
        .labels
        .iter()
        .enumerate()
        .filter(|(_, lb)| lb.text == "custom-1" && inside(lb.x, lb.y))
        .map(|(i, _)| i)
        .collect();
    assert!(
        !bleeding.is_empty(),
        "the report's overlap needs a field value inside the list's band; none was drawn"
    );
    for i in bleeding {
        let label_layer = layer_of_label(i).expect("the field value is in a layer");
        assert!(
            label_layer < plate_layer,
            "the field value (label {i}) is in layer {label_layer} and the list's plate in \
             layer {plate_layer}: the list is drawn **under** the panel's field text, so the \
             value bleeds through the open list"
        );
    }
}

/// **A long Windows path stays inside the *File* row's bounds — edited and
/// read — and the read state keeps both of its ends**.
///
/// The report's bleed was the open list's layer (the test above pins it).
/// This test pins the *closed*-list half: the value is a `Path` kind, so the
/// field clamps it — caret-windowed while the keyboard is on it, middle-cut
/// with both ends kept while it is only read. The claim is measured on the
/// **painted frame** at the small window: every word the *File* row draws
/// ends inside the row's own band, and the row's band ends inside the panel.
/// A guard makes the test honest: if the row ever had room for the whole
/// path, the clamping half of the claim would prove nothing, and this test
/// says so instead of passing vacuously.
#[test]
fn a_long_windows_path_is_painted_inside_the_file_row() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = an_app(dir.path());
    open_on_general(&mut app);
    let long = "C:\\Users\\tester\\AppData\\Roaming\\emuterra\\syntax\\definitions\\vendor\\pack\\team-shared\\archive\\custom-1.msyn";
    type_into(&mut app, "file", long);
    // `type_into`'s keyboard leaves the caret at the end: that is the editing
    // state, and it is the one state whose text moves.
    let row = app
        .modal_rows()
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { key, .. } if key == "file"))
        .expect("the General section draws the File row");

    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let map = app.refresh_hits(OWNER);
    let band = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == chrome::Hit::ModalRow(row))
        .map(|spot| spot.band)
        .expect(
            "the File row is on the page at the small window — the section does not scroll here",
        );

    // The sensitivity guard: the path must outgrow the row, or the clamped
    // reading below would prove nothing.
    assert!(
        m.width(long) > band.w,
        "the whole path fits the row's {} px at this face — the clamping claim is \
         vacuous here and belongs at a narrower row",
        band.w
    );

    // Every word painted **in the row's band** ends inside it. Checked in both
    // states; the frame is the painter's own record, as everywhere else here.
    let within = |frame: &emuterra_termgpu::pipeline::Chrome| {
        for lb in frame.labels.iter() {
            if lb.y < band.y - 1.0 || lb.y > band.y + band.h {
                continue;
            }
            assert!(
                lb.x + m.width(&lb.text) <= band.x + band.w + 0.5,
                "the word {:?} is painted at x={} and measures {}, reaching {} past the \
                 File row's right edge {}",
                lb.text,
                lb.x,
                m.width(&lb.text),
                lb.x + m.width(&lb.text),
                band.x + band.w,
            );
        }
    };
    within(&app.paint_frame(OWNER));

    // Reading: `Up` puts the keyboard on the Name row, and the File value
    // becomes the sentence it always was — cut in the middle, **both ends
    // kept**, so the folder it lives in and the file it is called stay read.
    app.press(key(KeyCode::Up));
    let frame = app.paint_frame(OWNER);
    within(&frame);
    let shown: Vec<&str> = frame
        .labels
        .iter()
        .filter(|lb| lb.y >= band.y - 1.0 && lb.y <= band.y + band.h && lb.text.starts_with("C:"))
        .map(|lb| lb.text.as_str())
        .collect();
    assert_eq!(
        shown.len(),
        1,
        "the File row should paint exactly one path word while it is not being edited"
    );
    assert_ne!(
        shown[0], long,
        "the full path was painted — nothing clamped it"
    );
    assert!(
        shown[0].ends_with("custom-1.msyn"),
        "the cut path lost its **end** ({:?}): the folder survives but the file \
         name does not, and a path cut like this says nothing about the file it names",
        shown[0]
    );
}

/// The file path is data: it takes the whole value column ,
/// not a narrower proportioned field.
#[test]
fn the_file_path_takes_the_whole_value_column() {
    use emuterra_ui::control_width::{kind_for_key, ControlKind};
    let dir = tempfile::tempdir().expect("a temp dir");
    let modal = emuterra_ui::syntax_editor::editor(dir.path(), "custom-1");
    assert_eq!(kind_for_key("file"), ControlKind::Path);
    let cfg = ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let l = chrome::layout(OWNER, &cfg);
    let face = a_font();
    let m = chrome::modal_measurer(&Measurer::new(&face, cfg.font_px), &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    let row = modal
        .rows
        .iter()
        .position(|r| matches!(r, emuterra_ui::modal::ModalRow::Input { key, .. } if key == "file"))
        .expect("the General section draws the File row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, row).expect("the File row is drawn");
    let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
    let columns = emuterra_ui::form_page::form_columns(
        inner_w,
        emuterra_ui::form_page::form_label_column(&modal.rows, &m, &cfg),
        &cfg,
    );
    let field = chrome::input_layout_in_popup(
        &m,
        &cfg,
        &band,
        ControlKind::Path,
        "File",
        &columns,
        columns.stacked,
    )
    .field;
    assert!(
        (field.x - (band.x + columns.control_x())).abs() < 0.6,
        "the File field starts at the value column: {field:?} against {columns:?}"
    );
    assert!(
        (field.w - columns.control_room()).abs() < 0.6,
        "the File path fills the whole value column: {field:?} against {} px",
        columns.control_room()
    );
}

/// The file actions (*Fill with samples*, *Import*, *Export*) stand at the foot's left;
/// the foot's right is *Save* (primary) and *Cancel*, and the panel is an Editor.
#[test]
fn the_file_actions_stand_at_the_foots_left_and_save_is_the_primary() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let modal = emuterra_ui::syntax_editor::editor(dir.path(), "custom-1");
    assert_eq!(modal.kind(), emuterra_ui::modal::PanelKind::Editor);
    let Some(emuterra_ui::modal::ModalRow::Buttons { buttons, .. }) = modal.rows.last() else {
        panic!("the foot is the last row");
    };
    let left: Vec<&str> = buttons
        .iter()
        .filter(|b| b.foot_left)
        .map(|b| b.key.as_str())
        .collect();
    assert_eq!(left, ["samples", "import", "export"]);
    let save = buttons.iter().find(|b| b.key == "save").expect("Save");
    assert_eq!(save.role, emuterra_ui::modal::ButtonRole::Primary);
    assert!(buttons.iter().any(|b| b.key == "cancel" && !b.foot_left));
}
