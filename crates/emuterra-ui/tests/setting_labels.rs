//! A setting's **name and description**, and the curated **box** each one is
//! drawn in.
//!
//! ## What is proved here, and where the page's own half lives
//!
//! 1. **A name is not a key.** Every key of the schema has a non-empty name that
//!    is not the raw key and not a `settings-label-…` id, and a description that
//!    comes from the schema's own `doc`.
//! 2. **A key with no catalogue entry still has a name.** The fallback is
//!    exercised by taking the entry away, because the failure mode
//!    is a row that shows an id or nothing.
//! 3. **Every key is in exactly one box**, the forty boxes are the curated
//!    table's, and a box's word is the catalogue's.
//!
//! It used to prove the same three things **on the panel's rows** — the
//! `Default:` line, the restart note, the section's groups, the transient *Show
//! setting keys* toggle and *Copy key*.

use emuterra_session::defaults::SPECS;
use emuterra_session::i18n::{self, Catalogue, Translator};
use emuterra_session::sections::section_of;
use emuterra_ui::setting_labels::{
    catalogue_key, description_for, generated_label, group_box, group_title, label_for, GROUP_BOXES,
};

#[test]
fn a_key_without_a_catalogue_label_gets_a_generated_name() {
    let _language = crate::language::hold();
    let id = catalogue_key("ui.dark_title_bar");
    let shipped = i18n::current();
    assert!(
        shipped.has(&id),
        "the shipped catalogue names `ui.dark_title_bar`: {id}"
    );

    // **The entry is taken away**, which is the state a key added to the schema
    // before its name is written is in. The row still has to read as English.
    let (empty, problems) = Catalogue::parse("");
    assert!(problems.is_empty(), "an empty catalogue has no problems");
    let without = Translator::from_catalogues("en", empty.clone(), empty);
    let said = {
        // The guard puts the shipped catalogue back when the block ends, and it
        // is put back on a panic too — a test that left it stripped would
        // change every other test in this binary.
        let _without = _language.install(without);
        label_for("ui.dark_title_bar")
    };

    assert_eq!(
        said, "Dark title bar",
        "the generated name is not the words"
    );
    assert!(
        !said.contains("settings-label-"),
        "a row shows the catalogue id: {said}"
    );
    assert_ne!(said, "ui.dark_title_bar", "a row shows the raw key: {said}");
    assert!(!said.is_empty(), "a row shows nothing");
    assert_eq!(generated_label("ui.dark_title_bar"), said);
}

#[test]
fn a_catalogued_key_uses_its_english_label() {
    let _language = crate::language::hold();
    assert_eq!(label_for("ui.dark_title_bar"), "Dark title bar");
    assert_eq!(
        label_for("ssh.max_auth_attempts"),
        "Maximum authentication attempts"
    );
    assert_eq!(label_for("ui.theme"), "Theme");
    // And the id the lookup is made with is the catalogue's own spelling.
    assert_eq!(
        i18n::translate(&catalogue_key("ssh.max_auth_attempts")),
        "Maximum authentication attempts"
    );
}

#[test]
fn every_schema_key_has_a_name_and_a_description() {
    let _language = crate::language::hold();
    for spec in SPECS {
        let name = label_for(spec.key);
        assert!(
            !name.trim().is_empty(),
            "`{}` has no name, so the dialog shows a blank row",
            spec.key
        );
        assert!(
            !name.contains("settings-label-"),
            "`{}` is shown as the catalogue id: {name}",
            spec.key
        );
        assert_ne!(name, spec.key, "`{}` is shown as the raw key", spec.key);
        assert!(
            description_for(spec.key).is_some_and(|doc| !doc.trim().is_empty()),
            "`{}` has no description, so the row does not say what it does",
            spec.key
        );
    }
    // A key that is not in the schema has neither, and that is the honest answer
    // rather than a made-up sentence.
    assert_eq!(description_for("ui.no_such_key"), None);
    assert_eq!(label_for("ui.no_such_key"), "No such key");
}

// -- the curated group boxes ---------------------------------------

/// **Every** key of the schema is in **exactly one** box, and the boxes of the
/// table (twelve sections, fifty-three boxes) are exactly the ones the schema's
/// keys produce.
///
/// The walk is over `defaults::SPECS`, not a list written out here: a key added
/// tomorrow is checked the day it is added, and a key that falls out of the
/// table is **named** — there is no catch-all box to hide it.
#[test]
fn every_key_of_the_schema_is_in_exactly_one_box() {
    let _language = crate::language::hold();
    assert_eq!(
        GROUP_BOXES.len(),
        53,
        "the table is fifty-three boxes across the twelve sections; \
         `ssh.host_key_changed` made the SSH **Security** box the \
         fifty-second and the Terminal **Rendering** box (the glyph decorations \
             of their own) the fifty-third"
    );

    let mut produced: Vec<(&str, &str)> = Vec::new();
    for spec in SPECS {
        let category = section_of(spec.key)
            .unwrap_or_else(|| panic!("`{}` is in no section, so no box can claim it", spec.key));
        let id = group_box(spec.key).unwrap_or_else(|| {
            panic!(
                "`{}` is in no box: the curated table has a gap, and there is no \
                 catch-all to hide it",
                spec.key
            )
        });

        // The most specific claim wins, and the winner is **one** box: a tie is
        // two answers to "which box", the defect this table removes.
        let claims = emuterra_session::sections::claims_on(spec.key);
        let best = claims
            .iter()
            .map(|(_, rank)| *rank)
            .max()
            .expect("`group_box` answered, so there is at least one claim");
        let winners: Vec<&str> = claims
            .iter()
            .filter(|(_, rank)| *rank == best)
            .map(|(index, _)| GROUP_BOXES[*index].1)
            .collect();
        assert_eq!(
            winners,
            vec![id],
            "`{}` is claimed equally by more than one box",
            spec.key
        );

        if !produced.contains(&(category, id)) {
            produced.push((category, id));
        }
    }

    // The boxes the keys produce are the table's, each holding at least one key,
    // and no box of the table is empty.
    let mut expected: Vec<(&str, &str)> = GROUP_BOXES
        .iter()
        .map(|(category, id, _)| (*category, *id))
        .collect();
    produced.sort_unstable();
    expected.sort_unstable();
    assert_eq!(
        produced, expected,
        "the schema's keys produce boxes the table does not name, or the table has an empty box"
    );
}

/// A key no rule knows answers `None` — the strict answer is what lets the test
/// above name a key that fell out of the table.
#[test]
fn a_key_no_rule_knows_is_named() {
    let _language = crate::language::hold();
    assert_eq!(group_box("no.such.key"), None);
    assert_eq!(group_box("terminal.no_such_thing"), None);
    assert!(section_of("terminal.no_such_thing").is_none());
}

/// A key that matches a broad pattern and a narrow one is in the **narrow** one's
/// box: an exact key beats a `*_key` family, which beats a namespace.
#[test]
fn the_most_specific_pattern_wins() {
    let _language = crate::language::hold();
    assert_eq!(group_box("terminal.paste_key"), Some("terminal-shortcuts"));
    assert_eq!(group_box("terminal.paste_checks"), Some("clipboard"));
    assert_eq!(group_box("ui.search_key"), Some("search"));
    assert_eq!(group_box("ui.tree_row_height"), Some("sidebar"));
    assert_eq!(group_box("ui.menu_bar_height"), Some("metrics"));
    assert_eq!(group_box("ui.status_bar_bg"), Some("chrome-colours"));
    assert_eq!(group_box("keyboard.paste_warning_kb"), Some("clipboard"));
    assert_eq!(group_box("keyboard.chord_timeout_ms"), Some("behaviour"));
}

/// The box's word is the catalogue's, in **both** catalogues, and a language
/// with no row reads the humanised box id.
#[test]
fn the_boxs_word_is_the_catalogues() {
    let _language = crate::language::hold();

    // The shipped English words, spelled here so the row ids are proved to name
    // the words a person reads.
    assert_eq!(group_title("Advanced", "cli"), "CLI");
    assert_eq!(group_title("SSH", "authentication"), "Authentication");
    assert_eq!(group_title("SSH", "credentials"), "Credentials");
    assert_eq!(
        group_title("Keyboard", "terminal-shortcuts"),
        "Terminal shortcuts"
    );
    assert_eq!(group_title("Appearance", "sidebar"), "Sidebar & tree");

    for language in ["en", "sr-Latn"] {
        let catalogue = Translator::for_language(language);
        let _installed = _language.install(catalogue.clone());
        for (category, id, _) in GROUP_BOXES {
            let row = format!(
                "settings-page.group-{}-{id}",
                category.to_lowercase().replace(' ', "-")
            );
            assert!(
                catalogue.has(&row),
                "the {language} catalogue has no `{row}`, so the box reads an id"
            );
            assert_eq!(
                group_title(category, id),
                catalogue.t(&row),
                "the `{id}` box does not read `{row}`"
            );
        }
    }
}

/// A language with **no** row reads the humanised box id, never the catalogue
/// id — the same fallback `category_title` has.
#[test]
fn a_language_with_no_row_reads_the_humanised_box_id() {
    let _language = crate::language::hold();
    let (empty, problems) = Catalogue::parse("");
    assert!(problems.is_empty(), "an empty catalogue has no problems");
    let said = {
        // The guard puts the shipped catalogue back when the block ends, and it
        // is put back on a panic too.
        let _empty = _language.install(Translator::from_catalogues("en", empty.clone(), empty));
        group_title("SSH", "credentials")
    };

    assert_eq!(
        said, "Credentials",
        "the fallback is not the box id's words"
    );
    assert!(
        !said.contains("settings-page"),
        "a box shows the catalogue id: {said}"
    );
}
