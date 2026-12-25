//! The settings categories: every key of the schema is in exactly one section
//! and is a row of the Settings page, and the sections keep their order.

use emuterra_session::defaults::SPECS;
use emuterra_session::sections::{section_keys, SECTIONS};
use emuterra_ui::settings_page::SettingsPage;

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

/// Every key of the schema is in exactly one section, and **every key is a row of
/// the page**.
///
/// The second half is the one that is easy to lose: a key that is in a section but
/// is not a row of the page is a key nobody can change in the window.
#[test]
fn every_key_of_the_schema_is_in_exactly_one_section() {
    let mut drawn: Vec<&str> = Vec::new();
    for section in SECTIONS {
        for key in section_keys(section) {
            assert!(
                !drawn.contains(&key),
                "`{key}` is in two sections: it would be applied twice and read twice"
            );
            drawn.push(key);
        }
    }
    assert_eq!(
        drawn.len(),
        SPECS.len(),
        "the twelve sections hold {} keys and the schema has {}",
        drawn.len(),
        SPECS.len()
    );
    // And every key is **a row of the page**: the page shows a whole category, so
    // the rows of a category are exactly its keys.
    let settings = emuterra_session::Settings::default();
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let section = emuterra_session::sections::section_of(spec.key)
            .expect("every key of the schema is in a section");
        let rows: Vec<&'static str> = SettingsPage::new()
            .rows(section, &settings)
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| row.key)
            .collect();
        assert!(
            rows.contains(&spec.key),
            "`{}` is in the section `{section}` and is not a row of it",
            spec.key
        );
    }
}

#[test]
fn the_twelve_sections_are_in_order() {
    assert_eq!(
        SECTIONS.to_vec(),
        EXPECTED_SECTIONS,
        "the sections or their order changed"
    );
}

/// The **Terminal** page's **Text** box holds the font choices, and the
/// glyph-decoration mechanics have their own box.
///
/// Every key keeps its **schema key**, its **default** and its **CLI route**:
/// only the **box** the key is drawn in changed.
#[test]
fn the_text_box_holds_the_font_and_the_decorations_have_their_own() {
    use emuterra_ui::setting_labels::group_box;

    // The font choices stay together — the family, the size and the line
    // height are one question.
    for key in [
        "terminal.font_family",
        "terminal.font_size",
        "terminal.line_height",
        "terminal.min_font_size",
        "terminal.max_font_size",
        "terminal.font_zoom_step",
    ] {
        assert_eq!(
            group_box(key),
            Some("text"),
            "`{key}` is not in the Text box any more"
        );
    }
    // The decoration mechanics have their own box.
    for key in [
        "terminal.bold_offset_px",
        "terminal.italic_slant",
        "terminal.underline_offset_px",
        "terminal.decor_thickness_px",
    ] {
        assert_eq!(
            group_box(key),
            Some("rendering"),
            "`{key}` is still beside the font choices"
        );
    }
}
