//! The `.msyn` **writer**, the `¨` anchor marker, and the eight **user** definitions.
//!
//! ## What this file is the proof of
//!
//! | Claim | Test |
//! |---|---|
//! | a definition survives a round trip through a `.msyn` file | `a_definition_survives_a_round_trip_through_a_msyn_file` |
//! | — | `the_file_we_write_holds_the_formats_own_keys_in_the_formats_own_order` |
//! | an imported definition colours exactly what the preset it mirrors colours | `an_imported_definition_colours_exactly_what_the_preset_it_mirrors_colours` |
//! | the `¨` marker pins an entry to the start or the end of the row | `the_anchor_marker_pins_an_entry_to_the_start_of_the_row`, `..._to_the_end_...` |
//! | a custom definition is a file beside `settings.toml` | `a_custom_definition_is_a_file_beside_the_settings` |
//!
//! ## Why the round trip is checked with **spans** and not with the definition
//!
//! A definition that reads back equal is a definition that **parsed**; it says
//! nothing about whether it **colours** the same. The second
//! claim is what matters — "importing a definition produces the same spans as the built-in
//! preset it mirrors" — and that is what
//! `an_imported_definition_colours_exactly_what_the_preset_it_mirrors_colours`
//! asserts, over a row of real output.

use std::path::Path;

use emuterra_termcore::syntax::custom;
use emuterra_termcore::syntax::presets::{parse_msyn, preset, write_msyn};
use emuterra_termcore::syntax::{Highlighter, Slot, SyntaxDef};

/// A definition with something in every slot that has one, so the round trip
/// is over a definition and not over an empty one.
fn sample() -> SyntaxDef {
    let mut def = SyntaxDef::new("My logs");
    def.add(Slot::Red, "error");
    def.add(Slot::Red, "failed");
    def.add(Slot::Green, "ok");
    def.add(Slot::Yellow, "warning");
    def.add(Slot::Blue, "/dev/null");
    def.add(Slot::Magenta, "192.0.2.1");
    def.add(Slot::Cyan, "-v");
    def.add(Slot::Underline, "http://example.com");
    def.regex = false;
    def.case_sensitive = false;
    def.matchers
        .push((Slot::Underline, emuterra_termcore::syntax::Matcher::Url));
    def.matchers
        .push((Slot::Magenta, emuterra_termcore::syntax::Matcher::Ipv4));
    def
}

/// The definition a round trip has to give back.
#[test]
fn a_definition_survives_a_round_trip_through_a_msyn_file() {
    let def = sample();
    let text = write_msyn(&def).expect("the sample definition writes");
    let back = parse_msyn(&text).expect("what we wrote reads back");
    assert_eq!(
        back, def,
        "the definition that comes back is not the one that went in:\n{text}"
    );
}

/// The file we write is one **other clients** can read.
#[test]
fn the_file_we_write_holds_the_formats_own_keys_in_the_formats_own_order() {
    let text = write_msyn(&sample()).expect("the sample definition writes");

    let keys: Vec<&str> = text
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, _)| k))
        .collect();
    assert_eq!(
        keys,
        vec![
            "Name",
            "UseRegex",
            "Underline",
            "Red",
            "Green",
            "Yellow",
            "Blue",
            "Magenta",
            "Cyan",
            "Blinking",
            "CaseSensitive",
            "EmuterraMatchers",
        ],
        "the keys are the usual `.msyn` list in its own order, and ours last:\n{text}"
    );

    assert!(
        !text.lines().any(|l| l.trim_start().starts_with('#')),
        "the file we write carries no comment lines:\n{text}"
    );

    assert!(text.contains("\nUseRegex=0\n"), "{text}");
    assert!(text.contains("\nCaseSensitive=0\n"), "{text}");

    // Our key is written with the **slot**, so the file says what it means.
    assert!(
        text.contains("EmuterraMatchers=Url:Underline,Ipv4:Magenta"),
        "the matcher list carries the slot it lands in:\n{text}"
    );
}

/// A list is **comma-separated**, so an entry may not contain a comma.
///
/// The writer refuses such an entry rather than writing a file that reads back
/// as two entries — and the message names the slot and quotes the entry,
/// because "the file did not round-trip" sends a reader nowhere.
#[test]
fn an_entry_with_a_comma_is_refused_rather_than_written() {
    let mut def = SyntaxDef::new("A pattern");
    def.regex = true;
    def.add(Slot::Red, r"\d{1,3}");
    let err = write_msyn(&def).expect_err("a comma in an entry is refused");
    assert_eq!(err.slot, Some(Slot::Red));
    assert_eq!(err.entry, r"\d{1,3}");
    assert!(
        err.message.contains("comma"),
        "the message has to say what is wrong: {err}"
    );
}

/// The `¨` marker pins an entry to the **start** of the row.
#[test]
fn the_anchor_marker_pins_an_entry_to_the_start_of_the_row() {
    let mut def = SyntaxDef::new("Anchored");
    def.add(Slot::Red, "¨error");
    let hl = Highlighter::new(&def).expect("the definition compiles");

    assert!(
        hl.spans_for_text("it failed: error").is_empty(),
        "the word is at the end of the row, so the anchored entry does not match"
    );
    let spans = hl.spans_for_text("error: it failed");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!(spans[0].start, 0);
    assert_eq!(spans[0].end, 5);
    assert_eq!(spans[0].slot, Slot::Red);

    let spans = hl.spans_for_text("error");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!(spans[0].start, 0);
    assert_eq!(spans[0].end, 5);
    assert_eq!(spans[0].slot, Slot::Red);
}

/// The `¨` marker pins an entry to the **end** of the row.
///
/// The row is padded with spaces to the grid's width, so "the end of the row"
/// is the end of the **text** — a definition that meant the end of a hundred
/// empty columns would never match anything.
#[test]
fn the_anchor_marker_pins_an_entry_to_the_end_of_the_row() {
    let mut def = SyntaxDef::new("Anchored");
    def.add(Slot::Green, "done¨");
    let hl = Highlighter::new(&def).expect("the definition compiles");

    assert!(
        hl.spans_for_text("done and then some").is_empty(),
        "the word is in the middle of the row, so the anchored entry does not match"
    );
    let spans = hl.spans_for_text("all done");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!(spans[0].start, 4);
    assert_eq!(spans[0].end, 8);
    assert_eq!(spans[0].slot, Slot::Green);
}

/// An **anchored phrase** is anchored as a whole.
#[test]
fn an_anchored_phrase_is_anchored_as_a_whole() {
    let mut def = SyntaxDef::new("Anchored");
    def.add(Slot::Yellow, "¨could not");
    let hl = Highlighter::new(&def).expect("the definition compiles");

    assert!(
        hl.spans_for_text("it could not connect").is_empty(),
        "the phrase does not start the row"
    );
    let spans = hl.spans_for_text("could not connect");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!(spans[0].start, 0);
    assert_eq!(spans[0].end, 9);
    assert_eq!(spans[0].slot, Slot::Yellow);
}

/// A custom definition is **a file beside the settings**.
#[test]
fn a_custom_definition_is_a_file_beside_the_settings() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let syntax = dir.path().join("syntax");
    std::fs::create_dir_all(&syntax).expect("the syntax directory");

    // An empty slot is **not** an error: it is an empty slot.
    assert!(custom::present(&syntax).is_empty());
    let err = custom::load(&syntax, "custom-1").expect_err("the slot is empty");
    assert!(
        err.to_string().contains("no definition file"),
        "the message says the file is not there: {err}"
    );

    // A name that is not one of the eight is refused before a file is looked
    // for.
    let err = custom::load(&syntax, "custom-9").expect_err("not one of the eight");
    assert!(
        err.to_string().contains("not one of the eight"),
        "the message says what is wrong: {err}"
    );

    // Write one and read it back.
    let def = sample();
    std::fs::write(
        syntax.join("custom-1.msyn"),
        write_msyn(&def).expect("the sample definition writes"),
    )
    .expect("the file is written");
    assert_eq!(custom::present(&syntax), vec!["custom-1".to_string()]);
    let back = custom::load(&syntax, "custom-1").expect("the definition loads");
    assert_eq!(back, def);
}

/// **Importing a definition produces the same spans as
/// the built-in preset it mirrors**.
///
/// The definition is the `standard` preset written out and read back — which is
/// exactly what an import is — and the row is real output.
#[test]
fn an_imported_definition_colours_exactly_what_the_preset_it_mirrors_colours() {
    let built_in = preset("standard").expect("the standard preset");
    let text = write_msyn(&built_in).expect("the preset writes");
    let imported = parse_msyn(&text).expect("what we wrote reads back");

    let a = Highlighter::new(&built_in).expect("the preset compiles");
    let b = Highlighter::new(&imported).expect("the import compiles");

    let row = "systemd[1]: Started Session 42 of user 192.0.2.10 - error: connection refused";
    assert_eq!(
        b.spans_for_text(row),
        a.spans_for_text(row),
        "the imported definition colours the row exactly as the preset it mirrors does"
    );
    assert!(
        !a.spans_for_text(row).is_empty(),
        "the row is coloured at all — a comparison of two empty lists proves nothing"
    );
}

/// The file a custom definition lives in is named after the slot.
#[test]
fn the_file_a_custom_definition_lives_in_is_named_after_the_slot() {
    assert_eq!(
        custom::file_name("custom-3").as_deref(),
        Some("custom-3.msyn")
    );
    assert_eq!(custom::file_name("standard"), None);
    assert_eq!(custom::file_name("custom-9"), None);
    assert_eq!(
        custom::path_of(Path::new("/tmp/x"), "custom-1"),
        Some(Path::new("/tmp/x").join("custom-1.msyn"))
    );
}
