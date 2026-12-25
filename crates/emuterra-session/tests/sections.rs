//! The twelve settings sections, and the rule that puts every key of the schema
//! in exactly one of them.
//!
//! A key of a subsystem that is not built yet also reports when it is read.

use emuterra_session::defaults::{Kind, SPECS};
use emuterra_session::sections::{
    canonical_section, choices_of, is_chooseable, section_keys, section_of, SECTIONS,
};

/// The settings sections, in the order they are shown.
const EXPECTED_SECTIONS: [&str; 12] = [
    "General",
    "Appearance",
    "Terminal",
    "Mouse",
    "Keyboard",
    "Shell",
    "SSH",
    "Transfer",
    "Tunnels",
    "AI",
    "Search",
    "Advanced",
];

#[test]
fn the_twelve_sections_are_in_order() {
    assert_eq!(
        SECTIONS.to_vec(),
        EXPECTED_SECTIONS,
        "the sections or their order changed"
    );
}

/// Every key of the schema is in **exactly one** section, and the section's keys are
/// the union of its groups'.
#[test]
fn every_key_of_the_schema_is_in_exactly_one_section() {
    let mut held: Vec<&'static str> = Vec::new();
    for section in SECTIONS {
        for key in section_keys(section) {
            assert!(
                !held.contains(&key),
                "`{key}` is in two sections: it would be applied twice and read twice"
            );
            held.push(key);
        }
    }
    assert_eq!(held.len(), SPECS.len());
    for spec in SPECS {
        assert!(
            section_of(spec.key).is_some(),
            "`{}` is in no section: no pattern names it, so nobody would find it",
            spec.key
        );
        assert!(held.contains(&spec.key), "`{}` is in no section", spec.key);
    }
}

/// Spot checks of where a person looks for a key.
#[test]
fn the_taxonomy_places_the_keys_where_a_person_looks() {
    assert_eq!(section_of("terminal.font_size"), Some("Terminal"));
    assert_eq!(section_of("terminal.copy_on_select"), Some("Mouse"));
    assert_eq!(section_of("terminal.quit_key"), Some("Keyboard"));
    assert_eq!(section_of("sftp.copy_key"), Some("Keyboard"));
    assert_eq!(section_of("terminal.shell_login"), Some("Shell"));
    assert_eq!(section_of("ssh.max_auth_attempts"), Some("SSH"));
    assert_eq!(section_of("secrets.backend"), Some("SSH"));
    assert_eq!(section_of("transfer.verify"), Some("Transfer"));
    assert_eq!(section_of("tunnels.reconnect"), Some("Tunnels"));
    assert_eq!(section_of("ai.mcp.enabled"), Some("AI"));
    assert_eq!(section_of("ui.search_regex"), Some("Search"));
    assert_eq!(section_of("ui.filter_max_rows"), Some("Search"));
    assert_eq!(section_of("terminal.max_fps"), Some("Advanced"));
    assert_eq!(section_of("ui.menu_bar_height"), Some("Advanced"));
    assert_eq!(section_of("ui.theme"), Some("Appearance"));
    assert_eq!(section_of("no_such_section.some_key"), None);
    assert!(section_keys("Terminal").contains(&"terminal.font_size"));
    assert!(!section_keys("Advanced").contains(&"terminal.font_size"));
}

/// A **bool** and an **enum** are chosen from a list; everything else is typed.
///
/// The rule is the schema's own: a value out of a set the schema names is a
/// choice, and a number, a path and a font name are not.
#[test]
fn a_bool_and_an_enum_are_chooseable_and_the_rest_are_not() {
    for spec in SPECS {
        let want = match spec.kind {
            Kind::Bool => true,
            Kind::Str => spec.allowed.is_some(),
            _ => false,
        };
        assert_eq!(
            is_chooseable(spec.key),
            want,
            "`{}` is not chooseable the way its kind says",
            spec.key
        );
        if want {
            let choices = choices_of(spec.key).expect("a chooseable key has choices");
            assert!(
                !choices.is_empty(),
                "`{}` is chooseable and offers nothing",
                spec.key
            );
            if spec.kind == Kind::Bool {
                assert_eq!(choices, vec!["true", "false"], "`{}` is a bool", spec.key);
            }
        }
    }
}

/// The section's name is matched case-insensitively, with the longer spellings.
#[test]
fn a_section_name_is_matched_case_insensitively() {
    assert_eq!(canonical_section("ssh"), Some("SSH"));
    assert_eq!(canonical_section("SSH"), Some("SSH"));
    assert_eq!(canonical_section(" ssh "), Some("SSH"));
    assert_eq!(canonical_section("file transfer"), Some("Transfer"));
    assert_eq!(canonical_section("nosuchsection"), None);
}
