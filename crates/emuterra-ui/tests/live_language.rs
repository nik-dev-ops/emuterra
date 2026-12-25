//! K: a language written while the window runs reaches the words that were frozen the
//! first time they were read. Its own test binary, because the translator is a
//! process-wide global.

use emuterra_session::Settings;
use emuterra_ui::empty_states::{empty_state, ListId};

#[test]
fn the_empty_sidebar_speaks_the_language_installed_after_its_first_read() {
    let mut settings = Settings::default();
    settings.set("ui.language", "en").expect("en is a language");
    emuterra_session::i18n::install_from_settings(&settings, None);
    assert!(
        empty_state(ListId::SessionTree)
            .sentence
            .starts_with("No hosts yet"),
        "{}",
        empty_state(ListId::SessionTree).sentence
    );

    settings
        .set("ui.language", "sr-Latn")
        .expect("sr-Latn is a language");
    emuterra_session::i18n::install_from_settings(&settings, None);
    let after = empty_state(ListId::SessionTree).sentence;
    assert!(
        after.starts_with("Još nema hostova"),
        "the sidebar's empty state stayed in the first language: {after}"
    );
    // The toolbar's labels are rebuilt from the catalogue as well.
    let toolbar = emuterra_ui::chrome::toolbar_buttons();
    assert!(
        toolbar.iter().any(|b| b.label == "Sesija"),
        "the toolbar did not follow: {:?}",
        toolbar.iter().map(|b| &b.label).collect::<Vec<_>>()
    );
}
