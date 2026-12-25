//! **The catalogue's own gap is said, not silent**.
//!
//! ## What was wrong
//!
//! The guide promises that a key **no** catalogue has is never silent: the
//! program shows the key itself and **says so**, naming the key, so that a
//! missing translation is a fact a person can act on. The sentence existed
//! (`emuterra_session::i18n`'s `fallback_note`) and **no product surface
//! printed it** — a fallback was silent in the window and the command line.
//!
//! ## What is claimed
//!
//! With a catalogue that has a gap:
//!
//! * the **status strip** says the sentence, and the sentence **names the
//!   key**;
//! * the strip says it **once** — a later note about the work is not taken
//!   away by it.
//!
//! ## Its place in the layout
//!
//! This file installs a catalogue, so it is a module of the **language**
//! group: it takes the group's one process-wide language lock, and the guard
//! puts the previous catalogue back even when the test panics.

use emuterra_session::i18n::{self, Catalogue, Translator};

/// A translator whose **Serbian** catalogue holds one row: every other key
/// falls back to English, and the translator records the fallback.
fn a_catalogue_with_a_gap() -> Translator {
    let english = i18n::builtin("en").expect("the English catalogue").clone();
    let (serbian, _problems) = Catalogue::parse("menu-sessions = Sesije\n");
    Translator::from_catalogues("sr-Latn", serbian, english)
}

/// The window the strip belongs to — a headless one, with the bundled font.
fn a_window() -> emuterra_ui::app::TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::app::TerminalApp::new(
        "fallback-note",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// **The strip says the key no catalogue has.**
#[test]
fn the_status_strip_says_the_key_no_catalogue_has() {
    let _language = crate::language::hold();
    let _installed = _language.install(a_catalogue_with_a_gap());

    // The window reads a key the Serbian catalogue does not have.
    let _ = emuterra_session::tr!("a11y.scroll");

    let note = emuterra_ui::app::language_fallback_note().expect("the gap is said");
    assert!(
        note.contains("a11y.scroll"),
        "the sentence does not name the key: {note}"
    );

    let mut app = a_window();
    app.tick();
    assert!(
        app.note.contains("a11y.scroll"),
        "the status strip does not say the gap: {}",
        app.note
    );
}

/// **The strip says it once.**
///
/// A later note about the work is not taken away by the gap: the sentence is
/// said when it appears, and the note that follows is the person's.
#[test]
fn the_strip_says_the_gap_once() {
    let _language = crate::language::hold();
    let _installed = _language.install(a_catalogue_with_a_gap());

    let mut app = a_window();
    let _ = emuterra_session::tr!("a11y.scroll");
    app.tick();
    let said = app.note.clone();
    assert!(
        said.contains("a11y.scroll"),
        "the status strip does not say the gap: {said}"
    );

    // The work says something else.
    app.say_for("the work goes on");
    app.tick();
    assert_eq!(
        app.note, "the work goes on",
        "the gap took the note away from the work"
    );
}
