//! **The override catalogues' problems are said in the window's language**.
//!
//! ## What this file proves
//!
//! An **override** file is a file *a person wrote* to correct a translation,
//! and a line they got wrong is a line they have to fix. The window says so
//! on the **status strip** (`emuterra_ui::app::override_problem_notes`), in
//! the language the window speaks — the catalogue's, not an English literal.
//!
//! It is a binary of its own because the translator is **global**: a test that
//! installs one inside a binary full of other tests would change their
//! language half way through, and the harness runs them in parallel.

use emuterra_session::i18n::{self, Translator};

/// Installs the shipped Serbian catalogue **once** in this binary.
fn speak_serbian() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| i18n::install(Translator::for_language("sr-Latn")));
}

/// **A Serbian locale says the override's problem in Serbian.**
///
/// The sentence names the **file** and the **line** — that is what the person
/// has to fix — and it is the catalogue's sentence, so it is Serbian here.
#[test]
fn a_serbian_locale_says_the_override_problem_in_serbian() {
    speak_serbian();

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sr-Latn.ftl"),
        "menu-sessions = Sessions (my own)\nthis line has no equals sign\n",
    )
    .unwrap();

    let translator = Translator::with_overrides("sr-Latn", dir.path());
    let notes = emuterra_ui::app::override_problem_notes(&translator);

    assert_eq!(notes.len(), 1, "one broken line, one note: {notes:?}");
    let note = &notes[0];
    assert!(
        note.contains("nadogradnjeni katalog"),
        "the note is not the Serbian catalogue's: {note}"
    );
    assert!(
        !note.contains("override catalogue"),
        "the window drew an English literal: {note}"
    );
    assert!(
        note.contains("2"),
        "the note does not name the line: {note}"
    );
    assert!(
        note.contains("sr-Latn.ftl"),
        "the note does not name the file: {note}"
    );
}

/// **A clean override file raises nothing** — the status strip stays clear.
#[test]
fn a_clean_override_raises_no_note() {
    speak_serbian();

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sr-Latn.ftl"),
        "menu-sessions = Sessions (my own)\n",
    )
    .unwrap();

    let translator = Translator::with_overrides("sr-Latn", dir.path());
    assert!(
        emuterra_ui::app::override_problem_notes(&translator).is_empty(),
        "a good file raised a note"
    );
}
