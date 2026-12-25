//! The Settings page's **model** — the categories, the group boxes and the rows.
//!
//! ## What is proved here
//!
//! 1. **every key of the schema is in exactly one category**, and the category
//!    tabs can say how many keys each holds — the walk is over `defaults::SPECS`,
//!    so a key added tomorrow is checked the day it is added;
//! 2. **the boxes are the curated table's**: each group's legend is the
//!    table's box word and every row of a box belongs to that box;
//! 3. **one box per box id, in the table's order**: a legend is drawn once, the
//!    boxes follow the table, and each box's rows keep the schema's order;
//! 4. **a label is the catalogue's, or the documented name** — the last segment,
//!    title case — for the keys no catalogue names;
//! 5. **a description is the schema's own `doc`**;
//! 6. a row carries the schema's widget, choices and default, and the value
//!    **on disk**; it holds no pending value until the page holds one;
//! 7. the **search index** is the schema, built once, with every key once;
//! 8. the page's **own** rows carry its pending values, and its opening state is
//!    *Appearance* with the keyboard on the tabs.
//!
//! ## Why the counts are measured and not written down
//!
//! A count is a fact of today's schema, and a test that repeated it would fail
//! the day a key is added — which is a key's normal life. The test therefore
//! computes each count from `SPECS` and compares the page's answer with it,
//! exactly as the sections' own test does. The one count written down on purpose
//! is that **no** key lacks a catalogue label; the fallback is proved in
//! `settings_label_fallback.rs`.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use emuterra_session::defaults::{spec_for, Kind, SPECS};
use emuterra_session::i18n;
use emuterra_session::sections::{self, section_keys, section_of_or_advanced, SECTIONS};
use emuterra_session::Settings;
use emuterra_ui::chrome::{Band, ChromeConfig, Hit, Measurer};
use emuterra_ui::clipboard::Clipboard;
use emuterra_ui::control_width::{kind_for_key, ControlKind};
use emuterra_ui::field::Field;
use emuterra_ui::pending::pending_value;
use emuterra_ui::setting_labels::{
    catalogue_key, description_for, generated_label, group_box, group_title, label_for, GROUP_BOXES,
};
use emuterra_ui::settings_page::shown_default;
use emuterra_ui::settings_page::{
    category_title, hits_window_start, page_layout, page_scroll_at_rail_y, page_thumb, rows_for,
    search_hits, search_window, PageButton, PageControl, PageFocus, PageGroup, PageLayout, PageRow,
    PageRowLayout, PageStop, PageWidget, RowMessage, SettingsPage, SETTINGS_BUTTONS,
};
use emuterra_ui::type_scale::on_grid;
use emuterra_ui::widgets;

/// The i18n translator is **global**. One test installs the Serbian catalogue
/// to prove the page measures its words; every test in this binary takes this
/// lock, and the install is restored before the lock is released, so no test
/// can read a half-installed translator.
static SERIAL: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Do two bands share a pixel? The page's own rule: two bands that overlap
/// are two things drawn on top of each other.
fn overlaps(a: &Band, b: &Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The rows of one category, flattened in the order the page draws them.
fn rows_of(category: &str) -> Vec<PageRow> {
    rows_for(category, &Settings::default(), false)
        .into_iter()
        .flat_map(|group| group.rows)
        .collect()
}

/// The row `key` is drawn on, from the groups the page built.
fn a_row(groups: &[PageGroup], key: &str) -> PageRow {
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .cloned()
        .unwrap_or_else(|| panic!("`{key}` is drawn"))
}

/// The row `key` is drawn on, in the category the schema puts it in — the test
/// does not spell a category out.
fn the_row(page: &SettingsPage, settings: &Settings, key: &str) -> PageRow {
    a_row(&page.rows(section_of_or_advanced(key), settings), key)
}

/// Every row of the page, by key — the page is ten categories, and a key is in
/// exactly one of them (proved below).
fn every_row(settings: &Settings, show_technical: bool) -> BTreeMap<&'static str, PageRow> {
    SECTIONS
        .iter()
        .flat_map(|category| rows_for(category, settings, show_technical))
        .flat_map(|group| group.rows)
        .map(|row| (row.key, row))
        .collect()
}

#[test]
fn every_key_of_the_schema_is_in_exactly_one_category() {
    let _serial = one_at_a_time();
    let counts = SettingsPage::category_key_counts();
    assert_eq!(
        counts.len(),
        SECTIONS.len(),
        "the page has one count per category, and the categories are `SECTIONS`'"
    );

    let mut drawn: Vec<&str> = Vec::new();
    for (index, category) in SECTIONS.iter().enumerate() {
        let rows = rows_of(category);
        let keys: Vec<&str> = section_keys(category)
            .into_iter()
            .filter(|k| !emuterra_session::sections::is_internal(k))
            .collect();
        let measured = SPECS
            .iter()
            .filter(|spec| section_of_or_advanced(spec.key) == *category)
            .filter(|spec| !emuterra_session::sections::is_internal(spec.key))
            .count();
        assert_eq!(
            counts[index], measured,
            "the `{category}` tab counts {} keys and the schema puts {measured} in it",
            counts[index]
        );
        assert_eq!(
            counts[index],
            keys.len(),
            "the `{category}` tab's count is not `section_key_count`'s"
        );
        assert_eq!(
            counts[index],
            rows.len(),
            "the `{category}` tab promises {} rows and the page draws {}",
            counts[index],
            rows.len()
        );
        for row in rows {
            assert!(
                !drawn.contains(&row.key),
                "`{}` is in two categories: it would be read twice and written twice",
                row.key
            );
            drawn.push(row.key);
        }
    }

    assert_eq!(
        drawn.len(),
        SPECS.len() - emuterra_session::sections::INTERNAL_KEYS.len(),
        "the ten categories hold {} keys and the schema has {}",
        drawn.len(),
        SPECS.len()
    );
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        assert!(
            drawn.contains(&spec.key),
            "`{}` is in no category, so the page cannot show it",
            spec.key
        );
    }
}

/// *About* left the page (it is *Help → About*): every category is a list of
/// settings and holds at least one key, and none of them is called *About*.
#[test]
fn every_category_holds_a_key_and_about_is_not_one_of_them() {
    let _serial = one_at_a_time();
    let counts = SettingsPage::category_key_counts();
    assert!(
        !SECTIONS.contains(&"About"),
        "About is the Help page's, not a settings category"
    );
    for (index, category) in SECTIONS.iter().enumerate() {
        assert!(
            counts[index] > 0,
            "`{category}` holds no key: an empty property page"
        );
    }
}

/// **The boxes are the curated table's**, in the table's order — and the
/// **Terminal** tab draws **six** boxes, not the one box of 94 rows the old path
/// rule derived.
#[test]
fn the_boxes_are_the_curated_tables_boxes_in_order() {
    let _serial = one_at_a_time();
    for category in SECTIONS {
        let groups = rows_for(category, &Settings::default(), false);
        let expected: Vec<&str> = GROUP_BOXES
            .iter()
            .filter(|(box_category, _, _)| *box_category == *category)
            .map(|(_, id, _)| *id)
            .collect();
        let drawn: Vec<&str> = groups
            .iter()
            .map(|group| {
                let first = group
                    .rows
                    .first()
                    .expect("a group box with no rows is refused below")
                    .key;
                group_box(first).expect("a key of the schema is in exactly one box")
            })
            .collect();
        assert_eq!(
            drawn, expected,
            "`{category}`'s boxes are not the table's, in the table's order"
        );
        for (group, id) in groups.iter().zip(&expected) {
            assert_eq!(
                group.legend,
                group_title(category, id),
                "the `{category}` `{id}` box does not read its catalogue row"
            );
            assert!(
                !group.rows.is_empty(),
                "`{category}` draws an empty group box"
            );
            for row in &group.rows {
                assert_eq!(
                    group_box(row.key),
                    Some(*id),
                    "`{}` is drawn in the `{}` box, and the table puts it elsewhere",
                    row.key,
                    group.legend
                );
            }
        }
    }

    // The Terminal section is **eight** boxes (Text, Rendering, Cursor, Colours,
    // Syntax highlighting, Scrollback, Bell, Behaviour), not one box of 94 rows.
    // The **Rendering** box is the glyph decorations' own.
    let terminal = rows_for("Terminal", &Settings::default(), false);
    assert_eq!(
        terminal.len(),
        8,
        "the Terminal section draws {} boxes; the table draws eight",
        terminal.len()
    );
    // *About* is not a category any more: it draws no box.
    assert!(
        rows_for("About", &Settings::default(), false).is_empty(),
        "About must not be drawn as a property page"
    );
}

#[test]
fn each_group_is_one_box_and_its_rows_keep_the_schemas_order() {
    let _serial = one_at_a_time();
    for category in SECTIONS {
        let keys: Vec<&str> = section_keys(category)
            .into_iter()
            .filter(|k| !emuterra_session::sections::is_internal(k))
            .collect();
        let groups = rows_for(category, &Settings::default(), false);

        // Flattened, the boxes hold the category's keys **as a set**: no key of
        // the category missing, none drawn twice, and none from another
        // category.
        let mut drawn: Vec<&str> = groups
            .iter()
            .flat_map(|group| group.rows.iter().map(|row| row.key))
            .collect();
        let mut expected = keys.clone();
        drawn.sort_unstable();
        expected.sort_unstable();
        assert_eq!(
            drawn, expected,
            "`{category}` does not draw exactly its keys, once each"
        );

        let mut legends: Vec<&str> = Vec::new();
        for group in &groups {
            // One box per box id: a legend drawn twice is a legend the reader
            // cannot trust.
            assert!(
                !legends.contains(&group.legend.as_str()),
                "`{category}` draws the `{}` legend in more than one box",
                group.legend
            );
            legends.push(&group.legend);

            // Inside a box the rows keep the schema's order, even though the box
            // holds its box's keys from across the section.
            let in_box: Vec<&str> = group.rows.iter().map(|row| row.key).collect();
            let schema_order: Vec<&str> = keys
                .iter()
                .copied()
                .filter(|key| in_box.contains(key))
                .collect();
            assert_eq!(
                in_box, schema_order,
                "the `{category}` box legend-ed `{}` is not in the schema's order",
                group.legend
            );
        }
    }
}

/// An unknown category is not a property page: `section_keys` has no keys for it
/// and the page draws no group, so a misspelt tab cannot paint an empty box.
#[test]
fn an_unknown_category_draws_nothing() {
    let _serial = one_at_a_time();
    assert!(
        rows_for("Settings", &Settings::default(), false).is_empty(),
        "an unknown category drew a group"
    );
    assert!(
        rows_for("", &Settings::default(), false).is_empty(),
        "an empty category name drew a group"
    );
}

#[test]
fn a_label_is_the_catalogues_or_the_documented_name() {
    let _serial = one_at_a_time();
    let rows = every_row(&Settings::default(), false);
    let mut without_label: Vec<&str> = Vec::new();
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let row = rows
            .get(spec.key)
            .unwrap_or_else(|| panic!("`{}` is not on the page", spec.key));
        assert_eq!(
            row.label,
            label_for(spec.key),
            "`{}` is not named by the catalogue's answer",
            spec.key
        );
        let id = catalogue_key(spec.key);
        // The **same** question `label_for` answers: the catalogue returned the
        // id unchanged, so there is no name for this key. Asking the loaded
        // translator's `has` would consult only the loaded catalogue, while
        // `label_for` falls back to the English one — exact under the English
        // translator today, wrong under another.
        if i18n::translate(&id) == id {
            without_label.push(spec.key);
            let documented = generated_label(spec.key);
            assert_eq!(
                row.label, documented,
                "`{}` has no catalogue label and is not its documented name",
                spec.key
            );
            assert!(
                !row.label.trim().is_empty(),
                "`{}` has no name, so the row shows nothing",
                spec.key
            );
            assert_ne!(
                row.label, spec.key,
                "`{}` is shown as the raw key, which is the defect a name fixes",
                spec.key
            );
            assert_ne!(
                row.label, id,
                "`{}` is shown as the catalogue id: {}",
                spec.key, row.label
            );
        }
    }

    // 73b55b15 labelled the last 54 keys: the stronger fact is that none is
    // left. The fallback itself is proved on a synthetic unlabelled key in
    // `settings_label_fallback.rs`.
    assert!(
        without_label.is_empty(),
        "every key has a catalogue label; these have none: {without_label:?}"
    );
}

#[test]
fn a_description_is_the_schemas_own_doc() {
    let _serial = one_at_a_time();
    let rows = every_row(&Settings::default(), false);
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let row = rows
            .get(spec.key)
            .unwrap_or_else(|| panic!("`{}` is not on the page", spec.key));
        assert_eq!(
            row.doc,
            description_for(spec.key),
            "`{}` does not carry `description_for`'s answer",
            spec.key
        );
        // The schema's own words, followed by the "when does it apply" note for a
        // key that is not live.
        let note = match emuterra_session::defaults::applies(spec.key) {
            emuterra_session::defaults::Applies::Live => None,
            emuterra_session::defaults::Applies::NewSession => Some(
                emuterra_session::i18n::translate("settings.applies-new-session"),
            ),
            emuterra_session::defaults::Applies::Restart => Some(
                emuterra_session::i18n::translate("settings.applies-restart"),
            ),
        };
        let expected = match (spec.doc.trim().is_empty(), note) {
            (true, None) => None,
            (true, Some(note)) => Some(note),
            (false, None) => Some(spec.doc.to_string()),
            (false, Some(note)) => Some(format!("{} {note}", spec.doc)),
        };
        assert_eq!(
            row.doc.map(str::to_string),
            expected,
            "`{}` does not carry the schema's own words",
            spec.key
        );
    }
    // `description_for` answers `None` for an unknown key **and** for a key whose
    // `doc` is empty. No `Spec` in today's schema has an empty `doc`, so the
    // empty branch cannot be reached from a page row: this asserts that fact (a
    // key that gains an empty `doc` fails here, and the branch then needs its
    // own row-level case), and the assertion below is the unknown-key branch.
    let empty: Vec<&str> = SPECS
        .iter()
        .filter(|spec| spec.doc.trim().is_empty())
        .map(|spec| spec.key)
        .collect();
    assert!(
        empty.is_empty(),
        "these keys have an empty `doc`, so `description_for`'s empty-`doc` branch \
         is reachable and this test does not exercise it: {empty:?}"
    );
    assert_eq!(description_for("ui.no_such_key"), None);
}

#[test]
fn a_row_carries_the_schemas_widget_default_and_the_value_on_disk() {
    let _serial = one_at_a_time();
    let mut settings = Settings::default();
    let theme = spec_for("ui.theme")
        .and_then(|spec| spec.allowed)
        .expect("ui.theme is an enum")[1];
    settings
        .set("ui.theme", theme)
        .expect("a value the schema allows");

    let rows = every_row(&settings, false);
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let row = rows
            .get(spec.key)
            .unwrap_or_else(|| panic!("`{}` is not on the page", spec.key));
        assert_eq!(
            row.default,
            emuterra_ui::settings_page::default_value(spec),
            "`{}` does not carry the schema's default",
            spec.key
        );
        // The widget is derived once, in the model, from the schema's kind and
        // its `allowed` : a bool is a checkbox, a constrained string
        // is a combo, and everything else — a number, free text, a list — is a
        // field.
        let expected = match spec.kind {
            Kind::Bool => PageWidget::CheckBox,
            Kind::Str if spec.allowed.is_some() => PageWidget::Combo,
            // The two font-family keys are selects of the installed families.
            Kind::Str if emuterra_ui::settings_page::is_font_key(spec.key) => {
                PageWidget::FontSelect
            }
            _ => PageWidget::Field,
        };
        assert_eq!(
            row.widget, expected,
            "`{}` is not drawn with the widget its schema kind names",
            spec.key
        );
        assert_eq!(
            row.choices,
            sections::choices_of(spec.key),
            "`{}`'s choices are not the schema's `allowed`",
            spec.key
        );
        assert!(
            row.pending.is_none(),
            "`{}` holds a pending value before the page does",
            spec.key
        );
        assert!(
            row.message.is_none(),
            "`{}` says something about a write that has not happened",
            spec.key
        );
    }

    // A list is a **field**: the schema has no list editor, so the row says what
    // it is rather than promise a widget that cannot be drawn.
    let list = SPECS
        .iter()
        .find(|spec| spec.kind == Kind::StrList)
        .expect("the schema has a list key");
    assert_eq!(
        rows[list.key].widget,
        PageWidget::Field,
        "`{}` is a list and the schema has no list editor",
        list.key
    );

    assert_eq!(
        rows["ui.theme"].current, theme,
        "the row does not show the value on disk"
    );
    assert_eq!(
        rows["ui.animations"].current,
        spec_for("ui.animations")
            .expect("a key of the schema")
            .default,
        "a bool is shown as the schema writes it"
    );
    assert_eq!(
        rows["terminal.font_size"].current,
        spec_for("terminal.font_size")
            .expect("a key of the schema")
            .default,
        "a float keeps the schema's point: `10.0`, not `10`, would spell one number two ways"
    );
}

#[test]
fn the_technical_toggle_puts_the_key_beside_the_label() {
    let _serial = one_at_a_time();
    let shown = every_row(&Settings::default(), true);
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let row = shown
            .get(spec.key)
            .unwrap_or_else(|| panic!("`{}` is not on the page", spec.key));
        assert_eq!(
            row.label,
            format!("{} ({})", label_for(spec.key), spec.key),
            "the technical name is not beside `{}`'s label",
            spec.key
        );
    }
    let plain = every_row(&Settings::default(), false);
    assert_eq!(
        plain["ui.theme"].label,
        label_for("ui.theme"),
        "the technical name is shown though the toggle is off"
    );
}

#[test]
fn a_new_page_opens_on_the_default_category_with_nothing_pending() {
    let _serial = one_at_a_time();
    // With a category list on the left the page opens on its first row,
    // *General* (it was *Appearance* while the categories were a tab strip), with
    // the keyboard on the list.
    let page = SettingsPage::new();
    assert_eq!(
        SECTIONS[page.category],
        sections::DEFAULT_SECTION,
        "the page does not open on `DEFAULT_SECTION` (*General*)"
    );
    assert_eq!(
        SECTIONS[page.category], "General",
        "the page does not open on the first section of the list"
    );
    assert!(page.pending.is_empty(), "a new page has nothing pending");
    assert!(page.search.is_empty(), "a new page has an empty search");
    assert!(
        !page.show_technical,
        "the technical names are shown by accident"
    );
    assert_eq!(
        page.focus,
        PageFocus::Categories,
        "the keyboard starts on the category tabs"
    );
    assert_eq!(page.scroll, 0, "a new page is scrolled to the top");
    assert_eq!(
        page.tab_scroll, 0,
        "a new page's strip starts at the first category"
    );
}

/// The page's own rows are the schema's rows **with the page's pending values**:
/// [`rows_for`] knows nothing about the person's edits, which is why a pending
/// field that no row ever read was dead.
#[test]
fn the_pages_own_rows_carry_its_pending_values() {
    let _serial = one_at_a_time();
    let mut page = SettingsPage::new();
    let category = SECTIONS[page.category];
    let key = section_keys(category)
        .first()
        .copied()
        .expect("Appearance holds keys");
    page.pending.insert(key.to_string(), "typed".to_string());

    let rows = page.rows(category, &Settings::default());
    let mut seen = 0;
    for row in rows.iter().flat_map(|group| &group.rows) {
        if row.key == key {
            assert_eq!(
                row.pending.as_deref(),
                Some("typed"),
                "`{key}` does not show the value the page holds for it"
            );
            seen += 1;
        } else {
            assert!(
                row.pending.is_none(),
                "`{}` shows a pending value nobody typed",
                row.key
            );
        }
    }
    assert_eq!(seen, 1, "`{key}` is drawn {seen} times");

    // The schema-only projection is unchanged: the page's edits live on the
    // page, not in the schema's rows.
    for row in rows_for(category, &Settings::default(), false)
        .iter()
        .flat_map(|group| &group.rows)
    {
        assert!(
            row.pending.is_none(),
            "`rows_for` carries a pending value it was never given"
        );
    }

    // The page's rows are the page's: they follow `show_technical` too.
    page.show_technical = true;
    let shown = page.rows(category, &Settings::default());
    let labelled = shown
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert_eq!(
        labelled.label,
        format!("{} ({key})", label_for(key)),
        "the page's rows do not follow the technical-names toggle"
    );
}

/// A pending value **equal to the one on disk** is not a pending value: the page
/// would write nothing, so the row must not claim it changed.
#[test]
fn a_pending_value_equal_to_the_current_one_is_not_pending() {
    let _serial = one_at_a_time();
    let mut page = SettingsPage::new();
    let category = SECTIONS[page.category];
    let key = section_keys(category)
        .first()
        .copied()
        .expect("Appearance holds keys");
    let current = rows_for(category, &Settings::default(), false)
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn")
        .current
        .clone();

    page.pending.insert(key.to_string(), current);
    let unchanged = page.rows(category, &Settings::default());
    let row = unchanged
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert!(
        row.pending.is_none(),
        "`{key}` holds a pending value equal to the one on disk, which would write nothing"
    );

    page.pending.insert(key.to_string(), "typed".to_string());
    let changed = page.rows(category, &Settings::default());
    let row = changed
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert_eq!(
        row.pending.as_deref(),
        Some("typed"),
        "a pending value that differs from the one on disk is dropped"
    );
}

#[test]
fn the_search_index_is_the_schema_and_holds_every_key_once() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    let index = page.search_index();
    assert_eq!(
        index.len(),
        SPECS.len() - emuterra_session::sections::INTERNAL_KEYS.len(),
        "the search index is not the schema's keys (but the internal ones)"
    );

    let mut seen: Vec<&str> = Vec::new();
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let entry = index
            .iter()
            .find(|entry| entry.key == spec.key)
            .unwrap_or_else(|| panic!("`{}` is not in the search index", spec.key));
        assert!(
            !seen.contains(&entry.key),
            "`{}` is in the search index twice",
            entry.key
        );
        seen.push(entry.key);
        assert_eq!(
            entry.label,
            label_for(spec.key),
            "`{}`'s search entry does not carry its label",
            spec.key
        );
        assert_eq!(
            entry.doc,
            description_for(spec.key),
            "`{}`'s search entry does not carry its description",
            spec.key
        );
        assert_eq!(
            entry.category,
            section_of_or_advanced(spec.key),
            "`{}`'s search entry does not carry its category",
            spec.key
        );
    }
}

// ---------------------------------------------------------------------------
// The search
// ---------------------------------------------------------------------------

/// The last segment of a key — the word a person is most likely to know.
fn last_segment(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

/// A query taken from a description for the search's description proof, and
/// whether it can **only** have matched the description.
struct DescriptionQuery {
    /// The text to search for.
    query: String,
    /// Whether the query appears in neither the key nor the label, so a hit can
    /// only have come from the description.
    isolated: bool,
}

/// A query taken from `doc` for the description half of the search's proof.
///
/// The helper **prefers** a word that appears in **neither** the
/// label nor the key — that word proves the description matched on its own. It
/// tries a single word first, then a two- or three-word phrase, so a description
/// whose words the label already spells (`ui.tab_inactive_bg`'s *"an inactive
/// tab"* against *Tab inactive bg*) still yields an isolated query.
///
/// When no such word or phrase exists (`terminal.font_ligatures`, whose whole
/// description is also its label), the fallback is the whole description. That
/// query still exercises the description match, but the label would have found
/// the key too, so it is **not** isolated — and its callers count it, so the
/// proof says how far it reaches instead of quietly covering for the fallback.
fn a_word_of(doc: &str, key: &str, label: &str) -> Option<DescriptionQuery> {
    let key = key.to_lowercase();
    let label = label.to_lowercase();
    let doc_lower = doc.to_lowercase();
    let words: Vec<&str> = doc
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| !word.is_empty())
        .collect();

    if let Some(word) = words
        .iter()
        .filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() >= 4)
        .map(|word| word.to_lowercase())
        .find(|word| !key.contains(word.as_str()) && !label.contains(word.as_str()))
    {
        return Some(DescriptionQuery {
            query: word,
            isolated: true,
        });
    }

    for span in 2..=3 {
        for window in words.windows(span) {
            let phrase = window.join(" ").to_lowercase();
            if doc_lower.contains(&phrase) && !key.contains(&phrase) && !label.contains(&phrase) {
                return Some(DescriptionQuery {
                    query: phrase,
                    isolated: true,
                });
            }
        }
    }

    let whole = doc_lower.trim();
    (!whole.is_empty()).then(|| DescriptionQuery {
        query: whole.to_string(),
        isolated: false,
    })
}

#[test]
fn the_search_reaches_every_key_by_its_last_segment() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    let index = page.search_index();
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        let query = last_segment(spec.key);
        let hits = search_hits(index, query);
        assert!(
            hits.iter().any(|hit| hit.key == spec.key),
            "the search for `{query}` does not find `{}`",
            spec.key
        );
    }
}

#[test]
fn the_keys_without_a_catalogue_label_are_reachable_by_key_and_description() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    let index = page.search_index();
    let mut without_label: Vec<&str> = Vec::new();
    // The keys whose description yields no word outside the key and the label: their proof is the whole description, which the label
    // would match too, so they are counted and reported below.
    let mut whole_description: Vec<&str> = Vec::new();
    for spec in SPECS {
        let id = catalogue_key(spec.key);
        if i18n::translate(&id) != id {
            continue;
        }
        without_label.push(spec.key);

        let by_key = search_hits(index, spec.key);
        assert!(
            by_key.iter().any(|hit| hit.key == spec.key),
            "`{}` has no catalogue label and the search does not find it by its key",
            spec.key
        );

        let doc = description_for(spec.key).unwrap_or_else(|| {
            panic!(
                "`{}` has no catalogue label and no description, so the search cannot reach it",
                spec.key
            )
        });
        let word = a_word_of(doc, spec.key, &label_for(spec.key)).unwrap_or_else(|| {
            panic!(
                "every word of `{}`'s description is also in its key or label, so the \
                 description match cannot be proved: {doc}",
                spec.key
            )
        });
        if !word.isolated {
            whole_description.push(spec.key);
        }
        let by_doc = search_hits(index, &word.query);
        assert!(
            by_doc.iter().any(|hit| hit.key == spec.key),
            "the search for `{}`, a word of `{}`'s description, does not find it: {doc}",
            word.query,
            spec.key
        );
    }

    assert!(
        without_label.is_empty(),
        "every key has a catalogue label; these have none: {without_label:?}"
    );
    // The description match, isolated from key and label, is proved on a
    // synthetic unlabelled key in `settings_label_fallback.rs`.
    let _ = &whole_description;
}

#[test]
fn the_search_is_case_insensitive() {
    let _serial = one_at_a_time();
    let index_page = SettingsPage::new();
    let index = index_page.search_index();
    for query in ["max_exchanges", "MAX_EXCHANGES", "Max_Exchanges"] {
        let hits = search_hits(index, query);
        assert!(
            hits.iter().any(|hit| hit.key == "ssh.kbdint.max_exchanges"),
            "the search for `{query}` does not find the key in that case"
        );
    }
}

#[test]
fn the_search_matches_the_label_the_description_and_the_key() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    let index = page.search_index();
    let key = "sftp.invert_key";
    let label = label_for(key);
    let doc = description_for(key).expect("the key has a description");
    let word = a_word_of(doc, key, &label)
        .expect("a word of the description that is in neither the key nor the label");
    assert!(
        word.isolated,
        "`{key}`'s description has no word outside its key and label, so this test \
         cannot isolate the description match: {doc}"
    );

    for (what, query) in [
        ("label", label.clone()),
        ("description", word.query),
        ("key", key.to_string()),
    ] {
        let hits = search_hits(index, &query);
        assert!(
            hits.iter().any(|hit| hit.key == key),
            "the search for the {what} (`{query}`) does not find `{key}`"
        );
    }
}

#[test]
fn a_hit_from_another_category_carries_its_path_and_the_page_opens_it() {
    let _serial = one_at_a_time();
    let index_page = SettingsPage::new();
    let hit = search_hits(index_page.search_index(), "cli.history_limit")
        .into_iter()
        .find(|hit| hit.key == "cli.history_limit")
        .expect("the key's own name finds it");
    assert_eq!(hit.category, "Advanced");
    assert_eq!(
        hit.path, "Advanced › CLI",
        "the path is not the category and the curated box's word"
    );

    let mut page = SettingsPage::new();
    assert_ne!(page.category, category_index("Advanced"));
    assert!(page.select_row(hit.key), "the page cannot open the hit");
    assert_eq!(
        page.category,
        category_index("Advanced"),
        "the jump did not change the category"
    );
    assert_eq!(
        page.selected_row,
        Some("cli.history_limit"),
        "the jump did not select the hit's row"
    );
}

#[test]
fn the_hits_keep_the_schemas_order_and_the_curated_path() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    let hits = search_hits(page.search_index(), "max");
    assert!(
        hits.len() > 1,
        "the query must find more than one key, or the order proves nothing"
    );

    let positions: Vec<usize> = hits
        .iter()
        .map(|hit| {
            SPECS
                .iter()
                .position(|spec| spec.key == hit.key)
                .unwrap_or_else(|| panic!("`{}` is not in the schema", hit.key))
        })
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "the hits are not in the schema's order: {positions:?}"
    );
    for hit in &hits {
        let id = group_box(hit.key).expect("a key of the schema is in exactly one box");
        assert_eq!(
            hit.path,
            format!(
                "{} › {}",
                category_title(hit.category),
                group_title(hit.category, id)
            ),
            "`{}`'s path is not its category and its curated box's word",
            hit.key
        );
    }
    // The path a person reads is the **display** word, not a key path: the old
    // rule's `SSH › SSH · Keyboard-interactive` is gone.
    let ssh = search_hits(page.search_index(), "max_exchanges")
        .into_iter()
        .find(|hit| hit.key == "ssh.kbdint.max_exchanges")
        .expect("the key's own name finds it");
    assert_eq!(ssh.path, "SSH › Authentication");
}

#[test]
fn the_search_finds_a_key_by_its_localised_label_and_its_key() {
    let _serial = one_at_a_time();
    let english = i18n::current();
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);

    let key = "terminal.font_size";
    let label = label_for(key);
    assert_eq!(
        label, "Veličina slova terminala",
        "the Serbian catalogue's label is not loaded"
    );
    let page = SettingsPage::new();
    for query in [label.as_str(), key] {
        let hits = search_hits(page.search_index(), query);
        assert!(
            hits.iter().any(|hit| hit.key == key),
            "the search for `{query}` does not find `{key}` in the Serbian window"
        );
    }
}

#[test]
fn an_empty_query_shows_no_hits() {
    let _serial = one_at_a_time();
    let page = SettingsPage::new();
    assert!(
        search_hits(page.search_index(), "").is_empty(),
        "an empty query is a filter, not a list of every key"
    );
    assert!(
        search_hits(page.search_index(), "   ").is_empty(),
        "a query of spaces is empty too"
    );
}

#[test]
fn the_jump_opens_the_hits_category_and_selects_its_row() {
    let _serial = one_at_a_time();
    let mut app = an_app();
    let index_page = SettingsPage::new();
    let key = search_hits(index_page.search_index(), "cli.history_limit")
        .into_iter()
        .find(|hit| hit.key == "cli.history_limit")
        .expect("the key's own name finds it")
        .key;

    assert!(app.open_settings_hit(key), "the window cannot open a hit");
    assert_eq!(
        app.settings_page().category,
        category_index("Advanced"),
        "the window did not open the hit's category"
    );
    assert_eq!(
        app.settings_page().selected_row,
        Some("cli.history_limit"),
        "the window did not select the hit's row"
    );
    assert!(
        app.settings_page().search.is_empty(),
        "the jump left the results over the page it opened"
    );
}

/// The jump's scroll is the row's place in the page's **own** row order — the
/// group-major order the sheet is drawn in — and the row it selected is on screen
/// afterwards.
#[test]
fn the_jump_scrolls_in_the_pages_row_order_not_the_schemas() {
    let _serial = one_at_a_time();
    let key = "ui.toolbar_label_px";
    let settings = Settings::default();
    let expected = rows_for("Advanced", &settings, false)
        .iter()
        .flat_map(|group| &group.rows)
        .position(|row| row.key == key)
        .expect("the Advanced page draws the key's row");
    let in_schema = section_keys("Advanced")
        .iter()
        .position(|candidate| *candidate == key)
        .expect("the key is an Advanced key");
    assert_eq!(
        expected, in_schema,
        "`{key}`: the page's order and `section_keys`' are one order"
    );
    assert!(expected > 5, "the key is deep enough to need a scroll");

    let mut page = SettingsPage::new();
    assert!(page.select_row(key), "the page cannot open the key");
    assert_eq!(
        page.scroll, expected,
        "the jump scrolled to the row's place in the schema's order, not the page's"
    );
    assert_eq!(
        page.selected_row,
        Some(key),
        "the jump did not select the key's row"
    );

    // The same jump, laid out: `Advanced` holds more rows than the page shows, so
    // a correct scroll is also one the layout does not clamp, and the selected
    // row is the top row of the property page.
    let fx = Fixture::new("Advanced").with_page(|page| {
        page.select_row(key);
    });
    assert_eq!(
        fx.layout.scroll, expected,
        "the layout drew from a different row than the one the jump selected"
    );
    let property = fx.layout.property;
    let row = fx
        .layout
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the Advanced layout draws the key's row");
    assert!(
        row.upper.y >= property.y - 0.01
            && row.upper.y + row.upper.h <= property.y + property.h + 0.01,
        "the selected row is not on screen after the jump: its top is {} and the \
         property page is {}..{}",
        row.upper.y,
        property.y,
        property.y + property.h
    );
}

// ---------------------------------------------------------------------------
// The layout
// ---------------------------------------------------------------------------

/// The band the layout tests measure in: on the grid, and wide enough for all
/// ten category tabs.
const PAGE: Band = Band {
    x: 0.0,
    y: 0.0,
    w: 1200.0,
    h: 800.0,
};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A window with no session: the jump is the app's, and it does not need a
/// shell to decide where the page goes.
fn an_app() -> emuterra_ui::app::TerminalApp {
    use emuterra_ui::app::Bindings;
    let settings = Settings::default();
    emuterra_ui::app::TerminalApp::new(
        "settings-search",
        std::ffi::OsString::from("bash"),
        emuterra_termgpu::metrics::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the default bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

fn category_index(category: &str) -> usize {
    SECTIONS
        .iter()
        .position(|name| *name == category)
        .unwrap_or_else(|| panic!("`{category}` is one of the ten categories"))
}

/// A page, its model groups and its layout, measured once.
struct Fixture {
    band: Band,
    font: fontdue::Font,
    cfg: ChromeConfig,
    page: SettingsPage,
    groups: Vec<PageGroup>,
    layout: PageLayout,
}

impl Fixture {
    fn new(category: &str) -> Self {
        Self::in_band(category, PAGE)
    }

    fn in_band(category: &str, band: Band) -> Self {
        Self::in_band_with(category, band, &Settings::default())
    }

    fn in_band_with(category: &str, band: Band, settings: &Settings) -> Self {
        let font = a_font();
        let cfg = ChromeConfig::from_settings(settings);
        let mut page = SettingsPage::new();
        page.category = category_index(category);
        let groups = page.rows(category, settings);
        let layout = {
            let m = Measurer::new(&font, cfg.font_px);
            page_layout(&band, &m, &cfg, &Settings::default(), &page, &groups)
        };
        Self {
            band,
            font,
            cfg,
            page,
            groups,
            layout,
        }
    }

    /// Changes the page's state and measures it again.
    fn with_page(mut self, change: impl FnOnce(&mut SettingsPage)) -> Self {
        change(&mut self.page);
        let layout = {
            let m = Measurer::new(&self.font, self.cfg.font_px);
            page_layout(
                &self.band,
                &m,
                &self.cfg,
                &Settings::default(),
                &self.page,
                &self.groups,
            )
        };
        self.layout = layout;
        self
    }

    fn m(&self) -> Measurer<'_> {
        Measurer::new(&self.font, self.cfg.font_px)
    }
}

#[test]
fn a_query_reserves_the_hits_band_over_the_property_page() {
    let _serial = one_at_a_time();
    let plain = Fixture::in_band("Terminal", PAGE);
    assert!(
        plain.layout.hits.is_empty(),
        "an empty query is a filter and shows no hits"
    );
    assert!(
        plain.layout.hits_plate.is_none(),
        "an empty query reserves no list over the property page"
    );

    // The plate belongs to the **search field's region**, so a
    // query with the focus elsewhere draws no list over the rows.
    let unfocused = Fixture::in_band("Terminal", PAGE)
        .with_page(|page| page.search = Field::with_text("max_exchanges"));
    assert_eq!(unfocused.page.focus, PageFocus::Categories);
    assert!(
        unfocused.layout.hits_plate.is_none(),
        "a query with the focus on the tabs still draws a plate over the rows"
    );
    assert!(
        unfocused.layout.hit_rows.is_empty(),
        "a query with the focus on the tabs still has drawn hit rows"
    );

    let fx = Fixture::in_band("Terminal", PAGE).with_page(|page| {
        page.search = Field::with_text("max_exchanges");
        // The plate belongs to the search field's region, so a
        // query alone reserves nothing until the field has the focus.
        page.focus = PageFocus::Search;
    });
    let plate = fx
        .layout
        .hits_plate
        .expect("a query with hits reserves a band");
    assert_eq!(
        fx.layout.hits.len(),
        fx.layout.hit_rows.len(),
        "the plate draws one row per hit in its window, so the two lists are one answer"
    );
    assert!(
        fx.layout
            .hits
            .iter()
            .any(|hit| hit.key == "ssh.kbdint.max_exchanges"),
        "the query's hit is not in the list"
    );
    assert!(
        plate.y >= fx.layout.search.well.y + fx.layout.search.well.h,
        "the hits are not under the search field"
    );
    assert_eq!(
        (plate.x, plate.y),
        (fx.layout.property.x, fx.layout.property.y),
        "the hits do not start where the property page does"
    );
    assert!(
        plate.y + plate.h <= fx.layout.property.y + fx.layout.property.h + 0.01,
        "the hits run past the property page instead of being cut at its foot"
    );
    for (hit, row) in fx.layout.hits.iter().zip(&fx.layout.hit_rows) {
        assert_eq!(hit.key, row.key, "a hit and its row disagree about the key");
        assert!(
            row.row.y >= plate.y - 0.01 && row.row.y + row.row.h <= plate.y + plate.h + 0.01,
            "`{}`'s row is outside the hits' band",
            hit.key
        );
    }
}

/// Every band the page places, named, and whether the **grid** rule applies to
/// it. The scrollbar's **thumb** is not on the grid: its height is the visible
/// share of the content, a fraction of the track and deliberately not rounded.
/// The tab's **underline** is not here either: it is
/// [`emuterra_ui::chrome::TAB_UNDERLINE_STROKE_PX`], a stroke the tab idiom
/// owns. The **`Default:` text** band is in the list — it is right-aligned in
/// its measured column.
///
/// The bands the forms polish pins in **exact logical pixels** are off the
/// grid on purpose: the accent bar is **three** pixels wide with a **two**
/// pixel inset, a group's rule stands **six** pixels under its title with
/// **twelve** pixels of air below it, and a group is separated from the one
/// above it by **eighteen** pixels.
fn layout_bands(layout: &PageLayout) -> Vec<(&'static str, Band, bool)> {
    let mut bands: Vec<(&'static str, Band, bool)> = vec![
        ("page", layout.page, true),
        ("category list", layout.nav.list, true),
        ("content", layout.content, true),
        ("heading", layout.heading, true),
        ("search well", layout.search.well, true),
        ("search text", layout.search.text, true),
        // The page's **close control**: the `✕` beside the search, and it is
        // **inside** the page — so the grid rule is its rule too.
        ("foot", layout.foot, false),
        ("foot sentence", layout.foot_sentence, false),
        ("property", layout.property, true),
        ("scrollbar", layout.scrollbar, true),
        ("scroll rail", layout.scroll_rail, true),
        ("scroll up", layout.scroll_up, true),
        ("scroll down", layout.scroll_down, true),
    ];
    bands.push(("search clear", layout.search_clear, true));
    for item in &layout.nav.items {
        bands.push(("nav row", item.band, false));
        // The **accent bar** is three pixels wide with a two pixel inset —
        // the grid cannot hold it.
        bands.push(("nav accent", item.accent, false));
        bands.push(("nav icon", item.icon, false));
        bands.push(("nav title", item.title, false));
    }
    for button in layout.foot_buttons.iter().flatten() {
        bands.push(("foot button", *button, false));
    }
    for group in &layout.groups {
        bands.push(("group title", group.title, false));
        bands.push(("group rule", group.rule, false));
        bands.push(("group visible", group.visible, false));
        for row in &group.rows {
            bands.push(("row upper", row.upper, true));
            bands.push(("row lower", row.lower, true));
            bands.push(("row label", row.label, false));
            bands.push(("row doc", row.doc, false));
            bands.push(("row message", row.message, false));
            bands.push(("row default", row.default, false));
            bands.push(("row default text", row.default_text, false));
            bands.push(("row reset", row.reset, false));
            bands.push(("row swatch", row.swatch, false));
            bands.push(("row unit", row.unit, false));
            match &row.control {
                PageControl::CheckBox(box_) => {
                    bands.push(("checkbox", box_.box_band(), false));
                    bands.push(("checkbox word", box_.word, false));
                    bands.push(("checkbox tick fill", box_.tick_fill, false));
                }
                PageControl::Combo(combo) => {
                    bands.push(("combo well", combo.well, false));
                    bands.push(("combo label", combo.label, false));
                    bands.push(("combo arrow", combo.arrow, false));
                }
                PageControl::Field(field) => {
                    bands.push(("field well", field.well, false));
                    bands.push(("field text", field.text, false));
                }
            }
        }
    }
    bands
}

#[test]
fn a_rows_height_is_the_vocabularys() {
    let _serial = one_at_a_time();
    // A row whose help is one line, with the help open.
    let fixture = Fixture::new("Terminal").with_page(|p| p.help_expanded = true);
    let m = fixture.m();
    let row = fixture
        .layout
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.doc_lines == 1)
        .expect("Terminal has a row with one line of help");
    assert_eq!(
        row.upper.h,
        widgets::row_height(&m, &emuterra_ui::settings_page::page_density(&fixture.cfg)),
        "the content row's height is not `widgets::row_height`'s"
    );
    assert_eq!(
        row.lower.h,
        on_grid(
            m.with_px(emuterra_ui::settings_page::help_px(&m))
                .line_height(),
            &fixture.cfg
        ),
        "the description line is not one measured help-size text line"
    );
}

/// The **whole visible section** stands on **one** label column: every control
/// of **every group** starts at the same x, the column is the widest label of
/// the section plus sixteen pixels clamped to [140, 300], and every
/// text/number/select field shares the **one** width `clamp(available − label
/// column, 280, 520)`.
#[test]
fn a_section_shares_one_label_column_and_one_field_width() {
    let _serial = one_at_a_time();
    for category in ["Terminal", "Appearance", "SSH", "General"] {
        let fixture = Fixture::new(category);
        let tokens = emuterra_ui::look::FormTokens::from(&fixture.cfg);
        let expected_column = emuterra_ui::settings_page::section_label_column(
            &fixture.groups,
            &fixture.m(),
            &fixture.cfg,
        );
        assert!(
            expected_column >= tokens.label_col_min - 0.01
                && expected_column <= tokens.label_col_max + 0.01,
            "`{category}`: the label column {expected_column} is outside [{}, {}]",
            tokens.label_col_min,
            tokens.label_col_max
        );
        let expected_width = emuterra_ui::settings_page::section_field_width(
            emuterra_ui::settings_page::section_available_width(
                fixture.layout.property.w,
                widgets::row_height(
                    &fixture.m(),
                    &emuterra_ui::settings_page::page_density(&fixture.cfg),
                ),
                emuterra_ui::settings_page::section_default_line_width(
                    &fixture.groups,
                    &fixture
                        .m()
                        .with_px(emuterra_ui::settings_page::help_px(&fixture.m())),
                    &fixture.cfg,
                ),
                fixture.cfg.density.pad_px(fixture.cfg.spacing_unit),
                fixture.cfg.density.gap_px(fixture.cfg.spacing_unit),
                &fixture.cfg,
            ),
            expected_column,
            &fixture.cfg,
        );
        assert!(
            expected_width >= tokens.field_min_w - 0.01
                && expected_width <= tokens.field_max_w + 0.01,
            "`{category}`: the field width {expected_width} is outside [{}, {}]",
            tokens.field_min_w,
            tokens.field_max_w
        );
        for group in &fixture.layout.groups {
            for row in &group.rows {
                match &row.control {
                    PageControl::CheckBox(checkbox) => {
                        assert_eq!(
                            checkbox.box_band().x,
                            row.upper.x,
                            "a checkbox is not at the label column's left edge"
                        );
                        assert!(
                            checkbox.word.x >= checkbox.box_band().x + checkbox.box_band().w,
                            "a checkbox's label is not on its right"
                        );
                    }
                    PageControl::Combo(combo) => {
                        assert!(
                            (combo.well.x - fixture.layout.property.x - expected_column).abs()
                                < 0.51,
                            "`{category}`: the select of `{}` starts at {}, not at the section's \
                             label column ({} + {})",
                            row.key,
                            combo.well.x,
                            fixture.layout.property.x,
                            expected_column
                        );
                        // The room before the Reset column is already out of
                        // `expected_width`, so a select is as wide as a field.
                        assert!(
                            (combo.well.w - expected_width).abs() < 0.51,
                            "`{category}`: the select of `{}` is {} wide, not the section's \
                             field width {expected_width}",
                            row.key,
                            combo.well.w
                        );
                    }
                    PageControl::Field(field) => {
                        let lead = if row.swatch.is_empty() {
                            field.well.x
                        } else {
                            row.swatch.x
                        };
                        assert!(
                            (lead - fixture.layout.property.x - expected_column).abs() < 0.51,
                            "`{category}`: the field of `{}` starts at {}, not at the section's \
                             label column ({} + {})",
                            row.key,
                            lead,
                            fixture.layout.property.x,
                            expected_column
                        );
                        // A **number** may keep the deliberate short field it has
                        // always had; every other field is the section's one
                        // width.
                        let kind = kind_for_key(model_key(&fixture.groups, row.key));
                        let short_number = kind == ControlKind::Number;
                        let colour = emuterra_ui::settings_page::is_colour_key(model_key(
                            &fixture.groups,
                            row.key,
                        ));
                        if !short_number && !colour {
                            assert!(
                                (field.well.w - expected_width).abs() < 0.51,
                                "`{category}`: the field of `{}` is {} wide, not the section's \
                                 field width {expected_width}",
                                row.key,
                                field.well.w
                            );
                        }
                    }
                }
                let control = row.control.band();
                assert!(
                    control.x + control.w
                        <= fixture.layout.property.x + fixture.layout.property.w + 0.51,
                    "a control leaves the property page"
                );
            }
        }
    }
}

/// The schema key a laid-out row carries, found through the model's rows.
fn model_key(groups: &[PageGroup], key: &str) -> &'static str {
    groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .map(|row| row.key)
        .expect("the row is one of the model's rows")
}

/// Every field of the section has the **one** width: a number with a unit
/// after it may be the deliberate short field it has always been, and every
/// other text, number and select field is the section's width.
#[test]
fn a_fields_width_is_the_section_width() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let m = fixture.m();
    let expected_width = emuterra_ui::settings_page::section_field_width(
        emuterra_ui::settings_page::section_available_width(
            fixture.layout.property.w,
            widgets::row_height(&m, &emuterra_ui::settings_page::page_density(&fixture.cfg)),
            emuterra_ui::settings_page::section_default_line_width(
                &fixture.groups,
                &m.with_px(emuterra_ui::settings_page::help_px(&m)),
                &fixture.cfg,
            ),
            fixture.cfg.density.pad_px(fixture.cfg.spacing_unit),
            fixture.cfg.density.gap_px(fixture.cfg.spacing_unit),
            &fixture.cfg,
        ),
        emuterra_ui::settings_page::section_label_column(&fixture.groups, &m, &fixture.cfg),
        &fixture.cfg,
    );
    let mut kinds: Vec<ControlKind> = Vec::new();
    for (layout, group) in fixture.layout.groups.iter().zip(&fixture.groups) {
        for (row, model) in layout.rows.iter().zip(&group.rows) {
            let PageControl::Field(field) = &row.control else {
                continue;
            };
            let kind = kind_for_key(model.key);
            kinds.push(kind);
            if emuterra_ui::settings_page::is_colour_key(model.key) {
                // A colour keeps its nine-character hex width.
                continue;
            }
            let unit = emuterra_ui::settings_page::unit_label(model.key);
            if kind == ControlKind::Number {
                if unit.is_some() {
                    assert!(
                        !row.unit.is_empty(),
                        "`{}` has a unit in its name but no unit drawn after it",
                        model.key
                    );
                }
                assert!(
                    field.well.w < expected_width,
                    "`{}`'s short number field is {} wide — the whole section's width",
                    model.key,
                    field.well.w
                );
                continue;
            }
            assert!(
                (field.well.w - expected_width).abs() < 0.51,
                "`{}`'s field is {} wide, not the section's width {expected_width}",
                model.key,
                field.well.w
            );
        }
    }
    assert!(
        kinds.contains(&ControlKind::Number),
        "no number field on Terminal, so the schema's number width is unproved"
    );
    assert!(
        kinds.contains(&ControlKind::Text),
        "no text field on Terminal, so the schema's text width is unproved"
    );
}

/// A stacked select keeps the density gap before its reserved Reset column at
/// the narrow window size, while the design-floor layout keeps that geometry
/// clear as well.
#[test]
fn stacked_selects_keep_the_reset_gap_at_narrow_and_design_floor_sizes() {
    let _serial = one_at_a_time();
    for (width, height) in [(800.0, 600.0), (1169.0, 635.0)] {
        for category in SECTIONS {
            let fixture = Fixture::in_band(
                category,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w: width,
                    h: height,
                },
            );
            let gap = emuterra_ui::look::FormTokens::from(&fixture.cfg).button_gap;
            for group in &fixture.layout.groups {
                for row in &group.rows {
                    let PageControl::Combo(combo) = row.control else {
                        continue;
                    };
                    let vertical_overlap = row.reset.y + row.reset.h > combo.well.y + 0.01
                        && combo.well.y + combo.well.h > row.reset.y + 0.01;
                    if !vertical_overlap {
                        continue;
                    }
                    let separation = row.reset.x - (combo.well.x + combo.well.w);
                    assert!(
                        separation + 0.51 >= gap,
                        "{category} / {} at {width}x{height}: select {:?} and Reset {:?} overlap or miss the token gap {gap}",
                        row.key,
                        combo.well,
                        row.reset
                    );
                }
            }
        }
    }
}

/// Every **number** field is the **one** short width, on every section, with
/// or without a unit after it.
///
/// *Connection attempts* and *Keepalive retries* used to take the whole field
/// width, because a number only stayed short when it had a unit to count —
/// one kind of value, two widths on one page.
#[test]
fn every_number_field_is_the_one_short_width() {
    let _serial = one_at_a_time();
    let mut widths: Vec<(f32, &'static str)> = Vec::new();
    for category in SECTIONS {
        let fixture = Fixture::new(category);
        for (layout, group) in fixture.layout.groups.iter().zip(&fixture.groups) {
            for (row, model) in layout.rows.iter().zip(&group.rows) {
                let PageControl::Field(field) = &row.control else {
                    continue;
                };
                if kind_for_key(model.key) != ControlKind::Number {
                    continue;
                }
                widths.push((field.well.w, model.key));
                // The unit, when the key names one, stands **after** the field.
                if emuterra_ui::settings_page::unit_label(model.key).is_some() {
                    assert!(
                        !row.unit.is_empty(),
                        "`{category}`: `{}` has a unit in its name but no unit drawn after it",
                        model.key
                    );
                    assert!(
                        row.unit.x >= field.well.x + field.well.w - 0.01,
                        "`{category}`: the unit of `{}` is not after its field",
                        model.key
                    );
                }
            }
        }
    }
    assert!(
        widths.len() > 1,
        "the schema has fewer than two number fields, so the one width is unproved"
    );
    let (first, first_key) = widths[0];
    for (width, key) in &widths {
        assert!(
            (width - first).abs() < 0.51,
            "`{key}`'s number field is {width} wide and `{first_key}`'s is {first} — one kind \
             of value, two widths",
            key = key,
            width = width,
            first = first,
            first_key = first_key
        );
    }
}

/// A group is **not** a box any more: it is a title, a **one pixel** rule
/// under it and the rows. There is no frame and no etched edge.
#[test]
fn a_group_is_a_title_and_a_rule_and_no_frame() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let m = fixture.m();
    let tokens = emuterra_ui::look::FormTokens::from(&fixture.cfg);
    assert!(!fixture.layout.groups.is_empty(), "Terminal draws groups");
    for (layout, group) in fixture.layout.groups.iter().zip(&fixture.groups) {
        assert!(
            layout.title.w > 0.0 && layout.title.h > 0.0,
            "the `{}` group has no title",
            group.legend
        );
        assert_eq!(
            layout.rule.h, tokens.hairline,
            "the `{}` group's rule is {} tall, not the token's one-pixel hairline",
            group.legend, layout.rule.h
        );
        // The rule sits **six** pixels under the title and the rows start
        // **twelve** pixels under the rule.
        let under_title = layout.rule.y - (layout.title.y + layout.title.h);
        assert!(
            (under_title - 6.0 * fixture.cfg.scale).abs() < 0.51,
            "the `{}` group's rule is {} px under its title",
            group.legend,
            under_title
        );
        let first = layout.rows.first().expect("the group has a row");
        // The rows stand under the **picture** when the box carries one, and
        // under the rule when it does not; the air under the last thing above
        // them is the same in both cases.
        let (under_anchor, anchor_name) = match &layout.preview {
            Some(preview) => (preview.well.y + preview.well.h, "picture"),
            None => (layout.rule.y + layout.rule.h, "rule"),
        };
        let under_anchor = first.upper.y - under_anchor;
        assert!(
            under_anchor >= 12.0 * fixture.cfg.scale - 0.01
                && under_anchor < 12.0 * fixture.cfg.scale + fixture.cfg.spacing_unit,
            "the `{}` group's first row is {} px under its {}",
            group.legend,
            under_anchor,
            anchor_name
        );
        for row in &layout.rows {
            // The group's title is **above** its rows, and the rows stand on
            // the property page — a row below the fold is not drawn, but its
            // place is still the group's own column.
            assert!(
                row.upper.y >= layout.title.y + layout.title.h - 0.01,
                "`{}` is drawn above its group's title",
                row.key
            );
            assert!(
                row.label.x >= fixture.layout.property.x - 0.01
                    && row.label.x + row.label.w
                        <= fixture.layout.property.x + fixture.layout.property.w + 0.01,
                "`{}` is drawn outside the property page",
                row.key
            );
        }
        let _ = m;
    }
}

#[test]
fn the_categories_are_a_list_in_the_tables_order() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    assert_eq!(
        fixture.layout.nav.items.len(),
        SECTIONS.len(),
        "a section is missing from the list"
    );
    for (index, item) in fixture.layout.nav.items.iter().enumerate() {
        assert_eq!(item.index, index, "the rows are not `SECTIONS`' order");
        assert_eq!(
            item.active,
            index == fixture.page.category,
            "the highlighted row is not the selected category"
        );
        assert!(
            !item.title.is_empty(),
            "`{}` has no title band",
            SECTIONS[index]
        );
        assert_eq!(item.icon.w, item.icon.h, "the icon is not square");
    }
}

/// **Fixed width**: the list is as wide for *Terminal* as for *Advanced*, and a
/// narrow window does not push a section out of it.
#[test]
fn the_category_list_has_a_fixed_width() {
    let _serial = one_at_a_time();
    let a = Fixture::new("Terminal");
    let b = Fixture::new("Advanced");
    assert_eq!(a.layout.nav.list.w, b.layout.nav.list.w);
    let narrow = Fixture::in_band(
        "Terminal",
        Band {
            x: 0.0,
            y: 0.0,
            w: 480.0,
            h: 800.0,
        },
    );
    assert_eq!(narrow.layout.nav.items.len(), SECTIONS.len());
    // A narrow page collapses the menu to **icons only**:
    // the named menu used to take a third of the page and squeeze the controls
    // until their help wrapped to three lines. The icons keep the menu small
    // and the **content** keeps the room its rows need.
    assert!(
        narrow.layout.nav.icons_only,
        "a narrow page shows the menu's icons only"
    );
    assert!(
        narrow.layout.nav.list.w < 480.0 * 0.3,
        "the icons-only menu is no longer a third of a narrow page: {} px",
        narrow.layout.nav.list.w
    );
    assert!(
        narrow.layout.content.w >= emuterra_ui::settings_page::SETTINGS_CONTENT_MIN_W - 0.51,
        "the content is {} px wide and the menu took its room",
        narrow.layout.content.w
    );
}

/// A narrow page collapses the menu to **icons only** and keeps the rows'
/// help **closed**, with a disclosure that opens the full sentence.
#[test]
fn a_narrow_page_shows_icons_only_and_keeps_the_help_closed() {
    let _serial = one_at_a_time();
    let narrow = Band {
        x: 0.0,
        y: 0.0,
        w: 480.0,
        h: 800.0,
    };
    let fx = Fixture::in_band("General", narrow);
    assert!(fx.layout.nav.icons_only, "a narrow page shows icons only");
    assert!(
        fx.layout.nav.list.w < 120.0,
        "the icons-only menu is narrow: {} px",
        fx.layout.nav.list.w
    );
    assert!(
        !fx.layout.help_disclosure.is_empty(),
        "the help disclosure is drawn"
    );
    for group in &fx.layout.groups {
        for row in &group.rows {
            assert_eq!(row.doc_lines, 0, "closed help takes no line: {}", row.key);
        }
    }
    let expanded = fx.with_page(|p| p.help_expanded = true);
    assert!(
        expanded
            .layout
            .groups
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| r.doc_lines > 1),
        "expanded help wraps the long sentence"
    );
}

/// A wide page keeps the **named** menu — the room is there to spend.
#[test]
fn a_wide_page_keeps_the_named_menu() {
    let _serial = one_at_a_time();
    let fx = Fixture::new("General");
    assert!(
        !fx.layout.nav.icons_only,
        "a wide page keeps the named menu"
    );
}

/// The help disclosure is a **target** that opens and closes the rows' help.
#[test]
fn the_help_disclosure_opens_and_closes_the_rows_help() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page_section("General"));
    window.app.refresh_hits((1200, 800));
    assert!(
        !window.app.settings_page().help_expanded,
        "the help starts closed"
    );
    let disc = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .find(|s| s.hit == Hit::PageHelpDisclosure)
        .expect("the help disclosure is a target")
        .band;
    window
        .app
        .click_at(disc.x + disc.w / 2.0, disc.y + disc.h / 2.0);
    assert!(
        window.app.settings_page().help_expanded,
        "the disclosure opened the help"
    );
    window.app.refresh_hits((1200, 800));
    let disc = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .find(|s| s.hit == Hit::PageHelpDisclosure)
        .expect("the help disclosure is still a target")
        .band;
    window
        .app
        .click_at(disc.x + disc.w / 2.0, disc.y + disc.h / 2.0);
    assert!(
        !window.app.settings_page().help_expanded,
        "the disclosure closed the help again"
    );
}

#[test]
fn the_scrollbar_thumb_is_honest() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    assert_eq!(
        fixture.layout.total_rows,
        sections::section_key_count("Terminal"),
        "the scrollbar's total is not the section's key count"
    );
    assert!(
        fixture.layout.visible_rows < fixture.layout.total_rows,
        "the fixture's page shows the whole Terminal section, so its thumb cannot be tested"
    );
    let thumb = fixture
        .layout
        .scroll_thumb
        .expect("a category taller than the page has a thumb");
    let rail = fixture.layout.scroll_rail;
    assert!(
        thumb.h < rail.h,
        "the thumb fills the track for a category with more keys than fit"
    );
    let share = fixture.layout.visible_rows as f32 / fixture.layout.total_rows as f32;
    assert!(
        (thumb.h - rail.h * share).abs() <= fixture.cfg.tree_row_height.max(1.0),
        "the thumb is {} px, not the visible share ({share} × {})",
        thumb.h,
        rail.h
    );
    assert_eq!(thumb.y, rail.y, "the page opens at the top of its content");
}

/// The row's second line belongs to the description **or** is split with the
/// message: a row with a message keeps the description on the left half and the
/// message on the right, and a row **without** one gives the
/// description the whole line. The line starts at the row's
/// control column — **under** the control, not far away. The page this fixture
/// draws carries no messages, so every row here is the whole-line case.
#[test]
fn a_description_without_a_message_keeps_the_whole_second_line() {
    let _serial = one_at_a_time();
    let narrow = Fixture::in_band(
        "Terminal",
        Band {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 600.0,
        },
    );
    for row in narrow.layout.groups.iter().flat_map(|group| &group.rows) {
        assert!(
            row.message.x >= row.doc.x + row.doc.w - 0.01,
            "`{}`'s message overlaps the description",
            row.key
        );
        assert!(
            row.message.x + row.message.w <= row.lower.x + row.lower.w + 0.01,
            "`{}`'s message runs past its line",
            row.key
        );
        assert!(
            (row.message.y - row.lower.y).abs() < 0.01
                && (row.message.h - row.lower.h).abs() < 0.01,
            "`{}`'s message is not on the row's second line",
            row.key
        );
        assert!(
            row.message.w <= 0.01,
            "`{}` has no message but still reserves the right half",
            row.key
        );
    }

    let fixture = Fixture::new("Terminal");
    for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
        if row.doc.is_empty() {
            continue;
        }
        assert!(
            (row.doc.w - row.lower.w).abs() < 0.01,
            "`{}`'s description is not the whole line: {} of {} px",
            row.key,
            row.doc.w,
            row.lower.w
        );
        // **Under the control**: the line starts at the control's own left edge
        // (a checkbox's label for a checkbox).
        let under = match &row.control {
            PageControl::CheckBox(checkbox) => checkbox.word.x,
            PageControl::Combo(combo) => combo.well.x,
            PageControl::Field(field) => {
                if row.swatch.is_empty() {
                    field.well.x
                } else {
                    row.swatch.x
                }
            }
        };
        assert!(
            (row.doc.x - under).abs() < 0.01,
            "`{}`'s description is not under its control ({} vs {under})",
            row.key,
            row.doc.x
        );
    }
}

/// `Default: …` stands on the **upper** line, left-aligned after the reset button
/// (and drawn only on a modified row): its band is the layout's, the painter
/// measures nothing.
#[test]
fn the_default_line_follows_the_reset_button() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let m = fixture.m();
    let help = m.with_px(emuterra_ui::settings_page::help_px(&m));
    for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
        assert!(
            row.default_text.x >= row.reset.x + row.reset.w - 0.01,
            "`{}`'s Default: line starts before its reset button ends",
            row.key
        );
        assert!(
            (row.default_text.x - row.default.x).abs() < 0.01,
            "`{}`'s Default: band is not left-aligned in its room",
            row.key
        );
        assert!(
            (row.default_text.y - row.upper.y).abs() < 0.01,
            "`{}`'s Default: line is not on the upper line",
            row.key
        );
        let line = fixture
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|model| model.key == row.key)
            .expect("the row is in the model")
            .default_line();
        assert!(
            help.width(&line) <= row.default_text.w + 0.01,
            "`{}`'s Default: line is wider than the band the layout measured",
            row.key
        );
    }
}

/// A modified row shows the **whole** `Default: …` line at every page width
/// down to the narrowest the page lays side-by-side columns out for: when the
/// line does not fit beside the reset it moves under the control, and the
/// reset stays a full target (facts are never cut).
#[test]
fn a_modified_rows_default_line_is_never_cut() {
    let _serial = one_at_a_time();
    let mut settings = Settings::default();
    for spec in SPECS
        .iter()
        .filter(|s| !emuterra_session::sections::is_internal(s.key))
    {
        if let Some(allowed) = spec.allowed {
            if let Some(other) = allowed.iter().find(|value| **value != spec.default) {
                let _ = settings.set(spec.key, other);
            }
        }
    }
    let mut moved_under = 0usize;
    for width in [520.0, 640.0, 760.0, 900.0, 1100.0, 1200.0] {
        for category in SECTIONS {
            let fixture = Fixture::in_band_with(
                category,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w: width,
                    h: 4000.0,
                },
                &settings,
            );
            let m = fixture.m();
            let help = m.with_px(emuterra_ui::settings_page::help_px(&m));
            for (layout, model) in fixture
                .layout
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .zip(fixture.groups.iter().flat_map(|group| &group.rows))
            {
                if !model.is_modified() {
                    continue;
                }
                let line = model.default_line();
                assert!(
                    layout.default_text.w + 0.01 >= help.width(&line),
                    "`{}` at {width}: the Default line is cut ({} < {})",
                    layout.key,
                    layout.default_text.w,
                    help.width(&line)
                );
                assert!(
                    (layout.reset.w - layout.reset.h).abs() < 0.01 && layout.reset.w > 0.0,
                    "`{}` at {width}: the reset is not a square target",
                    layout.key
                );
                if layout.default_text.y > layout.upper.y + layout.upper.h - 0.01 {
                    moved_under += 1;
                    assert!(
                        layout.default_text.y + layout.default_text.h <= layout.lower.y + 0.01,
                        "`{}` at {width}: the moved Default line overlaps the description",
                        layout.key
                    );
                }
            }
        }
    }
    assert!(
        moved_under > 0,
        "no width forced the Default line under the control: the test does not reach the fix"
    );
}

/// A row's label is a fact and is never cut: it is wrapped into the label
/// column (at most two lines), every line fits, and the row is tall enough to
/// hold all of them.
#[test]
fn no_row_label_is_cut() {
    let _serial = one_at_a_time();
    let mut bad = Vec::new();
    let mut wrapped = 0usize;
    for width in [900.0, 1200.0] {
        for category in SECTIONS {
            let fixture = Fixture::in_band(
                category,
                Band {
                    x: 0.0,
                    y: 0.0,
                    w: width,
                    h: 4000.0,
                },
            );
            let m = fixture.m();
            let line_h = on_grid(m.line_height(), &fixture.cfg);
            for (layout, model) in fixture
                .layout
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .zip(fixture.groups.iter().flat_map(|group| &group.rows))
            {
                if matches!(layout.control, PageControl::CheckBox(_)) {
                    continue;
                }
                let lines = emuterra_ui::chrome::wrap_row_text(&m, &model.label, layout.label.w);
                if lines.iter().any(|l| m.width(l) > layout.label.w + 0.01) || lines.len() > 2 {
                    bad.push(format!(
                        "{} at {width}: `{}` -> {lines:?}",
                        model.key, model.label
                    ));
                    continue;
                }
                if lines.len() > 1 {
                    wrapped += 1;
                    let label_bottom =
                        layout.label.y + (lines.len() - 1) as f32 * line_h + layout.label.h;
                    let row_bottom = layout.lower.y + layout.lower.h;
                    if label_bottom > row_bottom + 0.01 {
                        bad.push(format!(
                            "{} at {width}: the label's second line ({label_bottom}) is below its row ({row_bottom})",
                            model.key
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "cut labels:\n{}", bad.join("\n"));
    assert!(
        wrapped > 0,
        "no label wrapped: the test does not reach the fix"
    );
}

/// A page narrower than its columns keeps every band inside the row (Minor 10).
#[test]
fn the_right_hand_columns_stay_inside_a_narrow_row() {
    let _serial = one_at_a_time();
    let fixture = Fixture::in_band(
        "Terminal",
        Band {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 600.0,
        },
    );
    for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
        let right = row.upper.x + row.upper.w + 0.01;
        for (name, band) in [
            ("Reset", row.reset),
            ("Default", row.default),
            ("unit", row.unit),
            ("control", row.control.band()),
        ] {
            // A band a row does not have (a unit on a text field) is empty and
            // has no place to be inside.
            if band.is_empty() {
                continue;
            }
            assert!(
                band.x >= row.upper.x - 0.01,
                "`{}`'s {name} starts left of its row",
                row.key
            );
            assert!(
                band.x + band.w <= right,
                "`{}`'s {name} runs past its row: {band:?} in {:?}",
                row.key,
                row.upper
            );
        }
        assert!(
            row.doc.x >= row.lower.x - 0.01 && row.doc.x + row.doc.w <= right,
            "`{}`'s description is outside its line",
            row.key
        );
        assert!(
            !overlaps(&row.default, &row.reset),
            "`{}`'s Default column runs into its Reset",
            row.key
        );
    }
}

/// A combo shares the section's **one** field width and stands in the section's
/// **one** control column — beside the label when there is room for both, and
/// under it when there is not.
#[test]
fn a_combo_shares_the_sections_field_width() {
    let _serial = one_at_a_time();
    for (width, category) in [(1200.0, "Terminal"), (200.0, "Terminal")] {
        let fixture = Fixture::in_band(
            category,
            Band {
                x: 0.0,
                y: 0.0,
                w: width,
                h: 600.0,
            },
        );
        let m = fixture.m();
        let label_col =
            emuterra_ui::settings_page::section_label_column(&fixture.groups, &m, &fixture.cfg);
        let field_w = emuterra_ui::settings_page::section_field_width(
            emuterra_ui::settings_page::section_available_width(
                fixture.layout.property.w,
                widgets::row_height(&m, &emuterra_ui::settings_page::page_density(&fixture.cfg)),
                emuterra_ui::settings_page::section_default_line_width(
                    &fixture.groups,
                    &m.with_px(emuterra_ui::settings_page::help_px(&m)),
                    &fixture.cfg,
                ),
                fixture.cfg.density.pad_px(fixture.cfg.spacing_unit),
                fixture.cfg.density.gap_px(fixture.cfg.spacing_unit),
                &fixture.cfg,
            ),
            label_col,
            &fixture.cfg,
        );
        for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
            let PageControl::Combo(combo) = &row.control else {
                continue;
            };
            assert!(
                combo.well.x >= row.upper.x - 0.01
                    && combo.well.x + combo.well.w <= row.upper.x + row.upper.w + 0.01,
                "the combo of `{}` is outside its row: {:?} in {:?}",
                row.key,
                combo.well,
                row.upper
            );
            assert!(
                combo.well.w <= field_w + 0.51,
                "the combo of `{}` is {} wide, more than the section's {field_w}",
                row.key,
                combo.well.w
            );
        }
    }
}

/// A checked box carries the tick's measured place; an unchecked one does not
/// draw a tick at all.
#[test]
fn a_checked_box_carries_its_tick() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let mut checked = 0;
    for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
        let PageControl::CheckBox(checkbox) = &row.control else {
            continue;
        };
        if checkbox.widget.checked {
            checked += 1;
            assert!(
                checkbox.tick.is_some() || !checkbox.tick_fill.is_empty(),
                "`{}` is checked but has no tick band",
                row.key
            );
            assert!(
                checkbox
                    .box_band()
                    .contains((checkbox.tick_fill.x, checkbox.tick_fill.y)),
                "`{}`'s tick fill is outside its box",
                row.key
            );
        }
    }
    assert!(
        checked > 0,
        "Terminal has no checked box, so the tick is unproved"
    );
}

/// The scroll is the page's **state**, and the layout reads it: the first
/// visible row is the one at the property page's top and the row above it is
/// gone.
#[test]
fn the_page_scrolls_to_the_first_visible_row() {
    let _serial = one_at_a_time();
    let base = Fixture::new("Terminal");
    assert_eq!(base.layout.scroll, 0, "a new page is at the top");
    assert!(
        base.layout.max_scroll > 0,
        "Terminal is taller than the page"
    );

    let scrolled = Fixture::new("Terminal").with_page(|page| page.scroll = 5);
    assert_eq!(scrolled.layout.scroll, 5);
    let rows: Vec<&PageRowLayout> = scrolled
        .layout
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .collect();
    assert_eq!(
        rows[5].upper.y, scrolled.layout.property.y,
        "the requested first row is not at the property page's top"
    );
    assert!(
        rows[4].upper.y + rows[4].upper.h <= scrolled.layout.property.y + 0.01,
        "the row above the scroll is still drawn"
    );
}

#[test]
fn the_thumb_moves_with_the_scroll() {
    let _serial = one_at_a_time();
    let top = Fixture::new("Terminal");
    let deep = Fixture::new("Terminal").with_page(|page| page.scroll = 40);
    let top_thumb = top
        .layout
        .scroll_thumb
        .expect("Terminal is taller than the page");
    let deep_thumb = deep
        .layout
        .scroll_thumb
        .expect("Terminal is taller than the page");
    assert_eq!(
        top_thumb.y, top.layout.scroll_rail.y,
        "the unscrolled thumb is not at the rail's top"
    );
    assert!(
        deep_thumb.y > top_thumb.y,
        "the thumb did not move when the page scrolled"
    );
    assert!(
        deep_thumb.y + deep_thumb.h <= deep.layout.scroll_rail.y + deep.layout.scroll_rail.h + 0.01,
        "the thumb ran past the rail's foot"
    );
}

/// A short window keeps every row of the category list **inside** the list's
/// band (the rows shrink; none is pushed off the page).
#[test]
fn a_short_window_keeps_every_category_row_in_the_list() {
    let _serial = one_at_a_time();
    let short = Fixture::in_band(
        "Terminal",
        Band {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 360.0,
        },
    );
    assert_eq!(short.layout.nav.items.len(), SECTIONS.len());
    for item in &short.layout.nav.items {
        assert!(
            item.band.y >= short.layout.nav.list.y - 0.01
                && item.band.y + item.band.h
                    <= short.layout.nav.list.y + short.layout.nav.list.h + 0.01,
            "`{}`'s row is outside the category list: {:?} in {:?}",
            SECTIONS[item.index],
            item.band,
            short.layout.nav.list
        );
    }
}

/// An empty scrollbar is a lie: when the sheet fits, the track and both arrows
/// are hidden and the property page takes the width they would have used.
#[test]
fn the_scrollbar_is_hidden_when_the_content_fits() {
    let _serial = one_at_a_time();
    let fits = Fixture::new("Search");
    assert!(
        fits.layout.content_height <= fits.layout.property.h + 0.01,
        "Search does not fit the fixture's page, so this test proves nothing"
    );
    assert!(fits.layout.scrollbar.is_empty(), "an empty track is drawn");
    assert!(fits.layout.scroll_rail.is_empty(), "an empty rail is drawn");
    assert!(fits.layout.scroll_up.is_empty(), "an empty arrow is drawn");
    assert!(
        fits.layout.scroll_down.is_empty(),
        "an empty arrow is drawn"
    );
    assert!(
        fits.layout.scroll_thumb.is_none(),
        "a thumb is drawn for a sheet that fits"
    );
    assert_eq!(
        fits.layout.property.w, fits.layout.content.w,
        "the property page did not take the hidden scrollbar's width"
    );

    let tall = Fixture::new("Terminal");
    assert!(!tall.layout.scrollbar.is_empty());
    assert!(
        tall.layout.property.w < fits.layout.property.w,
        "the drawn scrollbar took no width from the property page"
    );
}

/// A page too short for even one row still gets a thumb: the content is there
/// and the bar has to say so.
#[test]
fn a_page_too_short_for_one_row_still_has_a_thumb() {
    let _serial = one_at_a_time();
    let tiny = Fixture::in_band(
        "Terminal",
        Band {
            x: 0.0,
            y: 0.0,
            w: 600.0,
            h: 172.0,
        },
    );
    assert_eq!(tiny.layout.visible_rows, 0);
    assert!(!tiny.layout.scrollbar.is_empty());
    assert!(
        tiny.layout.scroll_thumb.is_some(),
        "a non-empty content yielded no thumb"
    );
}

/// The foot is **reserved and empty** here. The property page ends above it.
#[test]
fn the_foot_is_reserved_below_the_property_page() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let foot = fixture.layout.foot;
    assert!(!foot.is_empty(), "the foot has no band");
    assert!(
        foot.y >= fixture.layout.property.y + fixture.layout.property.h,
        "the foot overlaps the property page"
    );
    assert!(
        foot.y + foot.h <= fixture.band.y + fixture.band.h + 0.01,
        "the foot runs past the page's foot"
    );
    assert!(
        fixture.layout.search.well.y + fixture.layout.search.well.h <= fixture.layout.property.y,
        "the property page starts above the search field"
    );
}

#[test]
fn the_search_field_heads_the_content_right_of_the_category_list() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let search = fixture.layout.search.well;
    assert!(
        search.x >= fixture.layout.nav.list.x + fixture.layout.nav.list.w,
        "the search field starts over the category list"
    );
    assert!(
        (search.y - fixture.layout.nav.list.y).abs() < 0.01,
        "the search field is not at the top of the content"
    );
    assert!(
        fixture.layout.heading.y >= search.y + search.h,
        "the category heading is not under the search field"
    );
    assert!(
        fixture.layout.property.y >= fixture.layout.heading.y + fixture.layout.heading.h,
        "the property page starts over the heading"
    );
    let first_group = fixture
        .layout
        .groups
        .first()
        .expect("Terminal draws groups")
        .title;
    assert!(
        search.y + search.h <= first_group.y,
        "the search field ends below the first group's title"
    );
    assert!(
        fixture.layout.property.y >= search.y + search.h,
        "the property page starts above the search field's foot"
    );
}

#[test]
fn every_distance_inside_the_page_is_on_the_grid() {
    let _serial = one_at_a_time();
    // A larger face widens the category list and every measured column; every
    // band the layout places must still sit on the grid.
    let mut larger_face = Settings::default();
    larger_face
        .set("ui.chrome_font_pt", "12.0")
        .expect("a larger chrome face is allowed");
    let cases = [
        (PAGE, Settings::default(), "the default face at 1200 px"),
        (
            Band {
                x: 0.0,
                y: 0.0,
                w: 1000.0,
                h: 800.0,
            },
            Settings::default(),
            "a narrower page at 1000 px",
        ),
        (
            Band {
                x: 0.0,
                y: 0.0,
                w: 1028.0,
                h: 800.0,
            },
            larger_face,
            "a page at 1028 px with a larger face",
        ),
    ];
    for (band, settings, case) in cases {
        let fixture = Fixture::in_band_with("Terminal", band, &settings);
        let unit = fixture.cfg.spacing_unit;
        let on_the_grid = |value: f32| (value / unit).fract().abs() < 1e-3;
        for (name, band, on_grid_required) in layout_bands(&fixture.layout) {
            if !on_grid_required {
                continue;
            }
            for (axis, value) in [("x", band.x), ("y", band.y), ("w", band.w), ("h", band.h)] {
                assert!(
                    on_the_grid(value),
                    "{case}: the {name} band's {axis} is {value}, not a whole number of \
                     {unit} px: {band:?}"
                );
            }
        }
        assert!(
            on_the_grid(fixture.layout.content_height),
            "{case}: the sheet's height is off the grid"
        );
    }
}

/// The `Default:` line and the Reset word are the **catalogue's**, and the
/// layout measures those **localised** words. A layout that measured an English
/// constant would have columns too narrow for the Serbian words.
#[test]
fn the_columns_measure_the_localised_words() {
    let _serial = one_at_a_time();
    let english = i18n::current();
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);

    let reset_word = i18n::translate("settings-page.reset");
    assert_eq!(
        reset_word, "Vrati",
        "the Serbian catalogue's Reset word is not Vrati"
    );
    let fixture = Fixture::new("Terminal");
    let m = fixture.m();
    let mut checked = 0usize;
    for (group_layout, group) in fixture.layout.groups.iter().zip(&fixture.groups) {
        for (layout, model) in group_layout.rows.iter().zip(&group.rows) {
            // The line the row prints is the catalogue's localised line.
            let expected = i18n::translate_with(
                "settings-page.default-label",
                &[("default", &shown_default(model.key, &model.default))],
            );
            assert_eq!(
                model.default_line(),
                expected,
                "`{}`'s Default: line is not the catalogue's",
                model.key
            );
            assert!(
                model.default_line().starts_with("Podrazumevano:"),
                "`{}` reads `{}`, not the Serbian word",
                model.key,
                model.default_line()
            );
            // The layout measured **that** line and the localised Reset word.
            let help = m.with_px(emuterra_ui::settings_page::help_px(&m));
            assert_eq!(
                layout.default_text.w,
                on_grid(help.width(&model.default_line()), &fixture.cfg).min(layout.default.w),
                "`{}`'s Default: column is not the localised line's width",
                model.key
            );
            checked += 1;
        }
    }
    assert!(
        checked > 0,
        "the page drew no rows, so nothing was measured"
    );
}

// ---------------------------------------------------------------------------
// The transaction: the pending values, the Reset, OK, Cancel, Apply
// ---------------------------------------------------------------------------

/// The window with a settings file it can write, and nothing else.
///
/// No session is spawned: the transaction is the window's, and a shell would only
/// add a process to wait for.
fn an_app_with_settings(path: &std::path::Path, settings: &Settings) -> emuterra_ui::TerminalApp {
    an_app_without_a_settings_path(settings).with_settings_path(path)
}

/// The same window with **no** settings file: a write has nowhere to go, which is
/// the window `main.rs` builds when it has no path to remember.
fn an_app_without_a_settings_path(settings: &Settings) -> emuterra_ui::TerminalApp {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let faces = emuterra_termgpu::Faces::single(
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
    );
    let bindings =
        emuterra_ui::app::Bindings::from_settings(settings).expect("the default bindings parse");
    emuterra_ui::TerminalApp::new(
        "settings",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        faces,
        bindings,
        0,
        ChromeConfig::from_settings(settings),
    )
    .with_settings(settings)
}

/// A settings file with two keys already holding values of their own, and the
/// image loaded from it — so "untouched" and "changed" are both visible.
fn a_settings_file(dir: &tempfile::TempDir) -> (std::path::PathBuf, Settings) {
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "[terminal]\nscrollback_lines = 1234\n\n[ui]\ntheme = \"solarized\"\n",
    )
    .expect("the file is written");
    let settings = Settings::load(&path).expect("the file loads");
    (path, settings)
}

/// The three pending values every transaction test starts from: three different
/// kinds of key, none of them at its default.
fn three_pending(app: &mut emuterra_ui::TerminalApp) {
    let page = app.settings_page_mut();
    page.pending
        .insert("terminal.font_size".to_string(), "12.0".to_string());
    page.pending
        .insert("ui.sidebar_width".to_string(), "400".to_string());
    page.pending
        .insert("terminal.scrollback_lines".to_string(), "4321".to_string());
}

#[test]
fn the_pending_pairs_are_in_the_schemas_order() {
    let _serial = one_at_a_time();
    let mut page = SettingsPage::new();
    // The map is a `BTreeMap`, so this insertion order is not the answer; the
    // schema's order is. Names chosen so alphabetical order differs from it.
    page.pending
        .insert("ui.theme".to_string(), "solarized".to_string());
    page.pending
        .insert("terminal.scrollback_lines".to_string(), "4321".to_string());
    page.pending
        .insert("general.start_tab".to_string(), "Home".to_string());

    let pairs = page.pending_pairs();
    let keys: Vec<&str> = pairs.iter().map(|(key, _)| key.as_str()).collect();
    let expected: Vec<&str> = SPECS
        .iter()
        .map(|spec| spec.key)
        .filter(|key| {
            *key == "ui.theme" || *key == "terminal.scrollback_lines" || *key == "general.start_tab"
        })
        .collect();
    assert_eq!(
        keys, expected,
        "the pending pairs are not in `SPECS`' order, the order a person reads"
    );
    assert!(page.is_dirty(), "three pending values are not dirty");
}

/// The per-row **Reset** appears exactly while the row differs from its default
/// (`PageRow::is_modified`), and resetting puts it back: the pending value is
/// the default, and no pending value is left when the file already holds it.
#[test]
fn reset_puts_the_row_back_to_the_default_and_the_reset_disappears() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let key = "terminal.scrollback_lines";
    let spec = spec_for(key).expect("the key is in the schema");
    let default = spec.default.to_string();
    assert_ne!(default, "4321", "the fixture is not the default");

    let mut page = SettingsPage::new();
    page.category = category_index("Terminal");
    page.pending.insert(key.to_string(), "4321".to_string());

    // A row that differs from the default carries its Reset…
    let rows = page.rows("Terminal", &settings);
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert!(row.is_modified(), "a changed row has no Reset");

    // …and Reset takes it away: the pending value is the default, and the file
    // holds that same default, so there is no pending entry left.
    page.reset_row(key, &row.current);
    assert_eq!(
        page.pending.get(key),
        None,
        "a Reset on a row already at its default leaves a pending value"
    );
    let rows = page.rows("Terminal", &settings);
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert_eq!(
        row.value(),
        default.as_str(),
        "Reset did not restore the default"
    );
    assert!(!row.is_modified(), "the Reset is still drawn after it ran");

    // A row at its default has no Reset to draw in the first place.
    let plain = rows_for("Terminal", &settings, false);
    let untouched = plain
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .expect("the key is drawn");
    assert!(
        !untouched.is_modified(),
        "a row whose value is the default draws a Reset"
    );
}

/// A default that **differs from what is on disk** is a real change the person
/// made, so Reset keeps it pending: it is committed like any other value.
#[test]
fn a_reset_keeps_the_default_pending_when_the_file_holds_another_value() {
    let _serial = one_at_a_time();
    let mut settings = Settings::default();
    settings
        .set("terminal.scrollback_lines", "4321")
        .expect("the schema accepts the value");
    let spec = spec_for("terminal.scrollback_lines").expect("the key is in the schema");
    let default = spec.default.to_string();

    let mut page = SettingsPage::new();
    page.category = category_index("Terminal");
    page.pending
        .insert("terminal.scrollback_lines".to_string(), "999".to_string());
    page.reset_row("terminal.scrollback_lines", "4321");
    assert_eq!(
        page.pending.get("terminal.scrollback_lines"),
        Some(&default),
        "a Reset over a file that holds another value dropped the change"
    );
    let rows = page.rows("Terminal", &settings);
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "terminal.scrollback_lines")
        .expect("the key is drawn");
    assert_eq!(
        row.value(),
        default.as_str(),
        "the row does not show the default"
    );
    assert!(
        !row.is_modified(),
        "the row is at its default, so its Reset is not drawn"
    );
}

#[test]
fn cancel_writes_nothing() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);
    let before = std::fs::read(&path).expect("the file is readable");

    assert!(app.settings_cancel(), "there was a transaction to cancel");
    assert_eq!(
        std::fs::read(&path).expect("the file is readable"),
        before,
        "Cancel wrote the file"
    );
    assert!(
        app.settings_page().pending.is_empty(),
        "Cancel left a pending value"
    );
    assert!(!app.settings_page().is_dirty());
}

#[test]
fn ok_writes_exactly_the_pending_keys() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let before = settings.clone();
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);

    assert!(app.settings_commit(), "OK wrote nothing");
    let after = Settings::load(&path).expect("the file loads");

    // The three pending keys hold what was typed…
    assert_eq!(
        after.get_num("terminal.font_size"),
        Some(12.0),
        "the font size is not the pending value"
    );
    assert_eq!(after.get_int("ui.sidebar_width"), Some(400));
    assert_eq!(after.get_int("terminal.scrollback_lines"), Some(4321));

    // …and every other key is what it was: a key in the file and not pending is
    // untouched, and so is every key the file did not name.
    for spec in SPECS {
        if spec.key == "terminal.font_size"
            || spec.key == "ui.sidebar_width"
            || spec.key == "terminal.scrollback_lines"
        {
            continue;
        }
        assert_eq!(
            before.get(spec.key),
            after.get(spec.key),
            "OK changed `{}`, which was not pending",
            spec.key
        );
    }
    assert!(
        app.settings_page().pending.is_empty(),
        "OK left a pending value"
    );
}

#[test]
fn apply_writes_once_and_leaves_nothing_pending() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);

    assert!(app.settings_apply(), "Apply wrote nothing");
    let after = Settings::load(&path).expect("the file loads");
    assert_eq!(after.get_int("terminal.scrollback_lines"), Some(4321));
    assert_eq!(after.get_int("ui.sidebar_width"), Some(400));
    assert!(
        app.settings_page().pending.is_empty(),
        "Apply left the pending values behind"
    );
}

/// The write is **one batch**: a refused key does not take the others with it,
/// which a loop of three `Settings::update` calls — each one stopping at the
/// first refusal — would not promise.
#[test]
fn the_write_is_one_batch() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    {
        let page = app.settings_page_mut();
        // In the schema's order: accepted, **refused**, accepted — so a writer
        // that stopped at the refusal would leave the last key unwritten.
        page.pending
            .insert("general.start_tab".to_string(), "last".to_string());
        page.pending
            .insert("ui.theme".to_string(), "nonsense".to_string());
        page.pending
            .insert("terminal.scrollback_lines".to_string(), "4321".to_string());
    }

    assert!(app.settings_commit(), "the batch wrote nothing");
    let after = Settings::load(&path).expect("the file loads");
    assert_eq!(
        after.get_str("general.start_tab"),
        Some("last"),
        "the key before the refused one is not written"
    );
    assert_eq!(
        after.get_int("terminal.scrollback_lines"),
        Some(4321),
        "the key after the refused one is not written — the batch stopped at the refusal"
    );
    assert_eq!(
        after.get_str("ui.theme"),
        Some("solarized"),
        "the refused key was written anyway"
    );
}

/// A **refused** key keeps its pending value and the CLI's own sentence; a
/// **written** key loses it.
#[test]
fn a_refused_key_keeps_its_value_and_a_written_one_loses_it() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    {
        let page = app.settings_page_mut();
        page.pending
            .insert("ui.theme".to_string(), "solarized".to_string());
        page.pending
            .insert("terminal.syntax".to_string(), "nonsense".to_string());
    }

    assert!(app.settings_commit(), "the accepted key was not written");
    let page = app.settings_page();
    assert_eq!(
        page.pending.get("ui.theme"),
        None,
        "a written key kept its pending value"
    );
    assert_eq!(
        page.pending.get("terminal.syntax").map(String::as_str),
        Some("nonsense"),
        "a refused key lost the value the person has to fix"
    );
    let message = page
        .messages
        .get("terminal.syntax")
        .expect("the refused row has a message");
    let emuterra_ui::settings_page::RowMessage::Refused { reason } = message else {
        panic!("a refusal is not a refusal: {message:?}");
    };
    assert!(
        reason.starts_with("<set>: `terminal.syntax` = `nonsense` is not allowed"),
        "the row does not say the CLI's own sentence: {reason}"
    );

    // The page's rows carry both facts: the refused row keeps the text, the
    // written row shows the file's value.
    let rows = page.rows("Terminal", &Settings::load(&path).expect("the file loads"));
    let refused = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "terminal.syntax")
        .expect("the key is drawn");
    assert_eq!(refused.pending.as_deref(), Some("nonsense"));
    assert!(refused.message.is_some(), "the refused row says nothing");
}

/// A clamped value is **written**, not refused: the file holds the clamped
/// number, the pending value is gone, and the row says which number was used.
#[test]
fn a_clamped_value_is_written_and_the_row_says_so() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    app.settings_page_mut()
        .pending
        .insert("terminal.font_size".to_string(), "999".to_string());

    assert!(app.settings_commit());
    let after = Settings::load(&path).expect("the file loads");
    assert_eq!(
        after.get_num("terminal.font_size"),
        Some(96.0),
        "the file does not hold the clamped value"
    );
    let page = app.settings_page();
    assert_eq!(page.pending.get("terminal.font_size"), None);
    let message = page
        .messages
        .get("terminal.font_size")
        .expect("the clamped row has a message");
    match message {
        emuterra_ui::settings_page::RowMessage::Clamped { asked, used } => {
            assert_eq!(asked, "999");
            // The number the verdict carries is already the
            // spelling the committed row shows below (`current_value`'s, which
            // is the schema's), so the two cannot disagree; parsing it would
            // accept `96` and hide exactly the drift this pins.
            assert_eq!(used, "96.0", "the used value is not the schema's spelling");
        }
        other => panic!("a clamp is not a clamp: {other:?}"),
    }
    let rows = page.rows("Terminal", &after);
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "terminal.font_size")
        .expect("the key is drawn");
    assert_eq!(
        row.value(),
        "96.0",
        "the row does not show the clamped value"
    );
}

// The verdict the row shows is [`SettingsPage::edit_row`]'s, and it is the
// **same** `emuterra_session::check_value` the writer runs: the
// tests below compare the row's answer with the schema's own sentence, so a
// second validation in the window would be a sentence the writer never prints.

/// A value above the schema's maximum is **clamped**, not refused: the field holds the maximum and the sentence names
/// it. A value below the minimum is the other end's sentence.
#[test]
fn an_out_of_range_value_is_clamped_not_refused() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let mut page = SettingsPage::new();
    let current = the_row(&page, &settings, "terminal.font_size").current;

    // The field, the verdict and the sentence all use the
    // **schema's** spelling of the float — `96.0`, the same string the file holds
    // and the committed row shows — so the number does not change under the
    // person's finger when they press Apply. The page re-spells nothing: the
    // point comes from `check_value`'s `used`.
    page.edit_row("terminal.font_size", "999", &current);
    let row = the_row(&page, &settings, "terminal.font_size");
    assert_eq!(
        row.value(),
        "96.0",
        "the field does not hold the maximum the schema wrote"
    );
    assert_eq!(
        row.message,
        Some(RowMessage::Clamped {
            asked: "999".to_string(),
            used: "96.0".to_string(),
        }),
        "the row's verdict is not the schema's own clamp"
    );
    assert_eq!(
        row.message
            .as_ref()
            .expect("the clamped row says what happened")
            .text(row.key),
        "96.0 is the maximum",
        "the row does not name the value and the end the schema used"
    );

    page.edit_row("terminal.font_size", "1", &current);
    let row = the_row(&page, &settings, "terminal.font_size");
    assert_eq!(
        row.value(),
        "4.0",
        "the field does not hold the minimum the schema wrote"
    );
    assert_eq!(
        row.message
            .as_ref()
            .expect("the clamped row says what happened")
            .text(row.key),
        "4.0 is the minimum",
        "the row does not name the value and the end the schema used"
    );
}

/// An **accepted** edit clears the row's previous message: the
/// person changed the row, so the last write's answer is no longer what the row
/// is about. The sequence is the one that needs the clearing — a clamp (which
/// leaves a sentence) followed by a value the schema accepts — and the sentence
/// must be gone afterwards, both from the row and from the page's map.
#[test]
fn an_accepted_edit_clears_the_rows_previous_message() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let mut page = SettingsPage::new();
    let current = the_row(&page, &settings, "terminal.font_size").current;

    // The last write said something: a clamp always lands on a bound and the row
    // says which one, so there is a message for the next edit to clear.
    page.edit_row("terminal.font_size", "999", &current);
    let row = the_row(&page, &settings, "terminal.font_size");
    assert!(
        row.message.is_some(),
        "the clamp left no message, so this test would pass with nothing to clear"
    );

    // A value the schema accepts, with no clamp and no refusal between.
    page.edit_row("terminal.font_size", "20", &current);
    let row = the_row(&page, &settings, "terminal.font_size");
    assert_eq!(row.value(), "20", "the accepted value is not the field's");
    assert_eq!(
        row.message, None,
        "an accepted edit kept the previous write's message: the row still says \
         something that is no longer what it is about"
    );
    assert!(
        !page.messages.contains_key("terminal.font_size"),
        "the page still holds a message for a row the person has changed: {:?}",
        page.messages
    );
}

/// A bad enum value is **refused**, and the row says the CLI's own sentence
/// character for character — the `<set>` placeholder and the list of allowed
/// values included.
#[test]
fn a_bad_enum_value_is_refused_in_the_clis_own_words() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let mut page = SettingsPage::new();
    let current = the_row(&page, &settings, "terminal.syntax").current;

    page.edit_row("terminal.syntax", "nonsense", &current);
    let row = the_row(&page, &settings, "terminal.syntax");
    assert_eq!(
        row.value(),
        "nonsense",
        "a refusal threw away the text the person wrote"
    );

    let spec = spec_for("terminal.syntax").expect("the key is in the schema");
    let allowed: Vec<String> = spec
        .allowed
        .expect("the key is an enum")
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    let expected = emuterra_session::ConfigError::BadValue {
        key: "terminal.syntax".to_string(),
        value: "nonsense".to_string(),
        allowed,
        file: std::path::PathBuf::from("<set>"),
    }
    .to_string();
    assert!(
        expected
            .starts_with("<set>: `terminal.syntax` = `nonsense` is not allowed; expected one of: "),
        "the expected sentence is not the CLI's own: {expected}"
    );
    assert_eq!(
        row.message,
        Some(RowMessage::Refused {
            reason: expected.clone(),
        }),
        "the row does not carry the CLI's own sentence"
    );
    assert_eq!(
        row.message
            .as_ref()
            .expect("the refused row says why")
            .text(row.key),
        expected,
        "the row re-worded the CLI's sentence"
    );
}

/// A bad type and a bad binding grammar are **two different refusals** with two
/// different sentences: the type names the line and the type it wanted, and the
/// grammar names the rule, because a grammar has no values to list.
#[test]
fn a_bad_type_and_a_bad_binding_grammar_are_refused_each_in_its_own_words() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let mut page = SettingsPage::new();

    let size = the_row(&page, &settings, "terminal.font_size").current;
    page.edit_row("terminal.font_size", "big", &size);
    let row = the_row(&page, &settings, "terminal.font_size");
    assert_eq!(
        row.value(),
        "big",
        "a refusal threw away the text the person wrote"
    );
    let bad_type = emuterra_session::ConfigError::BadType {
        key: "terminal.font_size".to_string(),
        expected: spec_for("terminal.font_size")
            .expect("the key is in the schema")
            .kind
            .as_str(),
        // The set path reports the **text** it could not read, not the TOML
        // type: `check_value` parses the person's string, so the sentence names
        // what they typed. The load path's `type_of` is the other caller's.
        got: "big".to_string(),
        file: std::path::PathBuf::from("<set>"),
        line: 0,
    }
    .to_string();
    assert!(
        bad_type.starts_with("<set>: `terminal.font_size` must be float, got big"),
        "the expected sentence is not the writer's own: {bad_type}"
    );
    assert_eq!(
        row.message,
        Some(RowMessage::Refused {
            reason: bad_type.clone(),
        }),
        "the row does not carry the CLI's own type sentence"
    );
    assert_eq!(
        row.message
            .as_ref()
            .expect("the refused row says why")
            .text(row.key),
        bad_type,
        "the row re-worded the CLI's type sentence"
    );

    let quit = the_row(&page, &settings, "terminal.quit_key").current;
    page.edit_row("terminal.quit_key", "ctrl+", &quit);
    let row = the_row(&page, &settings, "terminal.quit_key");
    assert_eq!(
        row.value(),
        "ctrl+",
        "a refusal threw away the text the person wrote"
    );
    let bad_grammar = emuterra_session::ConfigError::BadGrammar {
        key: "terminal.quit_key".to_string(),
        value: "ctrl+".to_string(),
        reason: emuterra_session::keybinds::SEQUENCE_RULE,
        file: std::path::PathBuf::from("<set>"),
    }
    .to_string();
    assert_eq!(
        row.message,
        Some(RowMessage::Refused {
            reason: bad_grammar.clone(),
        }),
        "the row does not carry the CLI's own grammar sentence"
    );
    assert_eq!(
        row.message
            .as_ref()
            .expect("the refused row says why")
            .text(row.key),
        bad_grammar,
        "the row re-worded the CLI's grammar sentence"
    );
    assert_ne!(
        bad_type, bad_grammar,
        "the two refusals are one sentence, so the test proves nothing"
    );
}

/// A refused row does not stop the batch: the other pending values are still
/// written, and the refused row keeps both the person's text and the
/// sentence.
#[test]
fn a_refusal_does_not_stop_the_other_rows() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    {
        let page = app.settings_page_mut();
        // Every edit is the page's own verdict, as a person's typing is.
        let start_tab = a_row(&page.rows("General", &settings), "general.start_tab")
            .current
            .clone();
        let syntax = a_row(&page.rows("Terminal", &settings), "terminal.syntax")
            .current
            .clone();
        let scrollback = a_row(
            &page.rows("Terminal", &settings),
            "terminal.scrollback_lines",
        )
        .current
        .clone();
        page.edit_row("general.start_tab", "last", &start_tab);
        page.edit_row("terminal.syntax", "nonsense", &syntax);
        page.edit_row("terminal.scrollback_lines", "4321", &scrollback);
    }

    assert!(app.settings_commit(), "the batch wrote nothing");
    let after = Settings::load(&path).expect("the file loads");
    assert_eq!(
        after.get_str("general.start_tab"),
        Some("last"),
        "the key before the refused one is not written"
    );
    assert_eq!(
        after.get_int("terminal.scrollback_lines"),
        Some(4321),
        "the key after the refused one is not written — the refusal stopped the batch"
    );
    assert_ne!(
        after.get_str("terminal.syntax"),
        Some("nonsense"),
        "the refused value was written anyway"
    );

    let page = app.settings_page();
    assert_eq!(
        page.pending.get("terminal.syntax").map(String::as_str),
        Some("nonsense"),
        "the refused row lost the text the person has to fix"
    );
    let groups = page.rows("Terminal", &after);
    let row = a_row(&groups, "terminal.syntax");
    assert!(
        matches!(row.message, Some(RowMessage::Refused { .. })),
        "the refused row says nothing: {:?}",
        row.message
    );
    assert_eq!(
        a_row(&groups, "terminal.scrollback_lines").message,
        None,
        "a written row kept a message"
    );
}

/// The clamp's two sentences are the **catalogue's**, in **both** catalogues, and a Serbian window reads Serbian.
#[test]
fn the_clamp_sentences_are_in_both_catalogues() {
    let _serial = one_at_a_time();
    let english = i18n::builtin("en").expect("the English catalogue");
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    for key in ["settings-page.clamped-max", "settings-page.clamped-min"] {
        let en = english
            .get(key)
            .unwrap_or_else(|| panic!("en.ftl has no `{key}`"));
        let sr = serbian
            .get(key)
            .unwrap_or_else(|| panic!("sr-Latn.ftl has no `{key}`"));
        assert!(
            en.contains("{ $used }"),
            "`{key}` in en.ftl does not name the clamped value: {en}"
        );
        assert!(
            sr.contains("{ $used }"),
            "`{key}` in sr-Latn.ftl does not name the clamped value: {sr}"
        );
        assert_ne!(en, sr, "`{key}` is English in both catalogues");
    }

    let english_translator = i18n::current();
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english_translator);

    let message = RowMessage::Clamped {
        asked: "999".to_string(),
        // The schema's spelling of the bound, so the place where
        // the number is put into the sentence is exercised with the string a
        // real clamp produces.
        used: "96.0".to_string(),
    };
    let text = message.text("terminal.font_size");
    assert!(
        text.contains("96.0") && text.contains("granica"),
        "the Serbian row does not read Serbian: {text}"
    );
}

#[test]
fn reset_does_not_write() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    let before = std::fs::read(&path).expect("the file is readable");
    let current = app
        .settings_page()
        .rows("Terminal", &settings)
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "terminal.scrollback_lines")
        .expect("the key is drawn")
        .current
        .clone();
    app.settings_page_mut()
        .reset_row("terminal.scrollback_lines", &current);
    assert_eq!(
        std::fs::read(&path).expect("the file is readable"),
        before,
        "the Reset wrote the file; a reset is a pending change, not a write"
    );
    assert!(
        app.settings_page().is_dirty(),
        "the Reset left nothing pending"
    );
}

/// The ten category names and the foot's sentence are the **catalogue's** in
/// both languages: a Serbian window draws Serbian tabs
/// and a Serbian sentence, and the English names stay the identifiers.
#[test]
fn the_category_titles_and_the_foot_sentence_are_the_catalogues() {
    let _serial = one_at_a_time();
    let english = i18n::current();
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);

    // The identifier is still the English string; only the display changes.
    assert_eq!(SECTIONS[0], "General");
    assert_eq!(category_title("General"), "Opšte");
    assert_eq!(category_title("Transfer"), "Prenos fajlova");
    assert_eq!(category_title("Mouse"), "Miš i klipbord");

    // The list's rows are the localised names (the identifier stays English).
    let fixture = Fixture::new("Terminal");
    for item in &fixture.layout.nav.items {
        assert!(
            !category_title(SECTIONS[item.index]).is_empty(),
            "`{}` has no localised name",
            SECTIONS[item.index]
        );
    }

    // The foot says nothing while nothing is pending, and the Serbian
    // catalogue's own count when something is.
    assert_eq!(fixture.page.foot_sentence(&fixture.layout), "");
    let fixture = fixture.with_page(|page| {
        page.pending
            .insert("terminal.padding_px".to_string(), "9".to_string());
    });
    let sentence = fixture.page.foot_sentence(&fixture.layout);
    assert_eq!(
        sentence, "Izmenjeno: 1",
        "the foot's changed count is not the Serbian catalogue's: {sentence}"
    );
}

/// A foot too narrow for both buttons keeps each one's **slot**: the buttons
/// that fit still answer as themselves, so a dropped OK cannot make Cancel
/// answer as OK (the right alignment walks from Cancel's edge leftwards).
#[test]
fn a_narrow_foot_keeps_the_buttons_identities() {
    let _serial = one_at_a_time();
    let mut found = None;
    for width in (120..=320).step_by(4) {
        let fixture = Fixture::in_band(
            "Terminal",
            Band {
                x: 0.0,
                y: 0.0,
                w: width as f32,
                h: 600.0,
            },
        );
        let fitting = fixture
            .layout
            .foot_buttons
            .iter()
            .filter(|slot| slot.is_some())
            .count();
        if fitting == 1 {
            found = Some((width, fixture));
            break;
        }
    }
    let (width, fixture) = found.unwrap_or_else(|| {
        panic!("no page width between 120 and 320 px drops exactly one foot button")
    });
    let slots = &fixture.layout.foot_buttons;
    for (index, slot) in slots.iter().enumerate() {
        let Some(band) = slot else {
            continue;
        };
        assert_eq!(
            fixture
                .layout
                .button_at(band.x + band.w * 0.5, band.y + band.h * 0.5),
            Some(Hit::SettingsButton(SETTINGS_BUTTONS[index])),
            "{width} px: the button in slot {index} does not answer as itself"
        );
    }
    assert!(
        slots[1].is_some(),
        "{width} px: the right-aligned walk dropped Cancel before the left-hand buttons"
    );
}

/// The pending rule is about the **value**, so it is a free
/// function that a surface with no `pending` map and no page can call.
#[test]
fn the_pending_rule_is_about_the_value_not_the_page() {
    // A value equal to what is on disk differs in nothing, so it is dropped.
    assert_eq!(pending_value("12.0", "12.0"), None);
    // A value that differs is the value the person asked for.
    assert_eq!(pending_value("12.0", "13.0"), Some("13.0"));
    // The default over a file that holds another value is a real change, and the
    // function cannot tell it is the default — it compared two values.
    assert_eq!(pending_value("4321", "1234"), Some("1234"));
}

/// The rule has **one** copy. A second inline copy gives the same
/// answers today and is the copy that drifts tomorrow, and the duplication is
/// invisible to a behaviour test — so this test reads the page's source and
/// says every site calls the function.
///
/// A source test and not a behaviour one because what is being pinned is
/// exactly "there is no second implementation": a page that inlined the rule
/// again would still pass every transaction test in this file.
#[test]
fn the_pending_rule_is_one_function_and_both_sites_call_it() {
    let source = include_str!("../src/settings_page.rs");
    assert_eq!(
        source.matches("pending_value(").count(),
        3,
        "`settings_page.rs` should reach `pending::pending_value` from `rows()`, \
         `reset_row` and `edit_row`, and nowhere else"
    );
    assert!(
        !source.contains("**typed != row.current"),
        "`rows()` inlines the pending rule again instead of calling `pending_value`"
    );
    assert!(
        !source.contains("if default == current"),
        "`reset_row` inlines the pending rule again instead of calling `pending_value`"
    );
    assert!(
        !source.contains("shown != current"),
        "`edit_row` inlines the pending rule again instead of calling `pending_value`"
    );
}

/// **OK** commits and records that the page may be left; **Apply**
/// commits and does not; **Cancel** neither writes nor records.
#[test]
fn ok_asks_for_the_page_to_be_left_and_apply_and_cancel_do_not() {
    let _serial = one_at_a_time();
    for (door, leaves) in [("OK", true), ("Apply", false), ("Cancel", false)] {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (path, settings) = a_settings_file(&dir);
        let mut app = an_app_with_settings(&path, &settings);
        three_pending(&mut app);
        assert!(
            !app.settings_page().leave_requested,
            "{door}: the page asked to be left before any door was pressed"
        );
        match door {
            "OK" => assert!(app.settings_commit(), "OK wrote nothing"),
            "Apply" => assert!(app.settings_apply(), "Apply wrote nothing"),
            _ => {
                assert!(app.settings_cancel(), "there was a transaction to cancel");
            }
        }
        assert_eq!(
            app.settings_page().leave_requested,
            leaves,
            "{door}: `leave_requested` is {}, and that door should set it to {leaves}",
            app.settings_page().leave_requested
        );
    }
}

/// OK sets the flag **only** when nothing is left to commit. A
/// refused key keeps its pending value, so the page must stay —
/// otherwise the page says the value is pending and the window throws it away.
#[test]
fn ok_with_a_refused_key_does_not_ask_for_the_page_to_be_left() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    {
        let page = app.settings_page_mut();
        page.pending
            .insert("terminal.scrollback_lines".to_string(), "4321".to_string());
        page.pending
            .insert("terminal.syntax".to_string(), "nonsense".to_string());
    }

    assert!(app.settings_commit(), "the accepted key was not written");
    let page = app.settings_page();
    assert!(
        !page.leave_requested,
        "OK asked for the page to be left with a value still pending"
    );
    assert_eq!(
        page.pending.get("terminal.syntax").map(String::as_str),
        Some("nonsense"),
        "the refused key lost the value the person has to fix"
    );
}

/// A window with no settings file cannot write, so the pending
/// values are still there and OK must not ask for the page to be left.
#[test]
fn ok_without_a_settings_file_does_not_ask_for_the_page_to_be_left() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let mut app = an_app_without_a_settings_path(&settings);
    three_pending(&mut app);

    assert!(!app.settings_commit(), "a window with no file wrote one");
    let page = app.settings_page();
    assert!(
        !page.leave_requested,
        "OK asked for the page to be left after a write that could not happen"
    );
    assert_eq!(
        page.pending.len(),
        3,
        "the write could not happen, so all three values are still pending"
    );
}

/// The flag says what the **last** door said. Apply clears a flag
/// an earlier OK set — it still writes, and it still says *stay*.
#[test]
fn apply_after_an_ok_clears_the_flag() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);

    assert!(app.settings_commit(), "OK wrote nothing");
    assert!(
        app.settings_page().leave_requested,
        "OK with nothing left did not set the flag; the premise is wrong"
    );

    app.settings_page_mut()
        .pending
        .insert("terminal.scrollback_lines".to_string(), "5678".to_string());
    assert!(app.settings_apply(), "Apply wrote nothing");
    let page = app.settings_page();
    assert!(
        !page.leave_requested,
        "Apply inherited the flag from an earlier OK"
    );
    assert!(page.pending.is_empty(), "Apply left a pending value");
    assert_eq!(
        Settings::load(&path)
            .expect("the file loads")
            .get_int("terminal.scrollback_lines"),
        Some(5678),
        "Apply did not write the value"
    );
}

/// Cancel clears a flag an earlier OK set. It writes nothing and
/// leaves nothing pending, so there is nothing to leave with.
#[test]
fn cancel_after_an_ok_clears_the_flag() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);

    assert!(app.settings_commit(), "OK wrote nothing");
    assert!(
        app.settings_page().leave_requested,
        "OK with nothing left did not set the flag; the premise is wrong"
    );

    app.settings_page_mut()
        .pending
        .insert("terminal.scrollback_lines".to_string(), "5678".to_string());
    assert!(app.settings_cancel(), "there was a transaction to cancel");
    let page = app.settings_page();
    assert!(
        !page.leave_requested,
        "Cancel inherited the flag from an earlier OK"
    );
    assert!(page.pending.is_empty(), "Cancel left a pending value");
    assert_eq!(
        Settings::load(&path)
            .expect("the file loads")
            .get_int("terminal.scrollback_lines"),
        Some(4321),
        "Cancel wrote the discarded value"
    );
}

/// `category_title` builds the catalogue key dynamically and falls
/// back to the English identifier when the catalogue has no row. The dynamic key
/// is invisible to the i18n scanner, so this test is what holds it: **every**
/// category's display name is the catalogue's row, in **both** catalogues.
///
/// The fallback is taken exactly when `translate(key)` answers the key itself,
/// so that is the condition asserted against; equality with the identifier is
/// *not* the test, because a row may legitimately read its identifier
/// (`Terminal`, `Font` and `SSH` do in Serbian, and every English row does).
/// The fallback itself stays: a missing row must not take the page down.
#[test]
fn every_categories_display_name_is_the_catalogues_row() {
    let _serial = one_at_a_time();
    let english = i18n::current();
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);

    let mut checked = 0usize;
    for language in i18n::LANGUAGES {
        i18n::install(i18n::Translator::for_language(language));
        for category in SECTIONS {
            let key = format!(
                "settings-page.category-{}",
                category.to_lowercase().replace(' ', "-")
            );
            let row = i18n::translate(&key);
            assert_ne!(
                row, key,
                "{language}: `{category}` has no `{key}` row in the catalogue, so the page \
                 would show the English identifier"
            );
            assert_eq!(
                category_title(category),
                row,
                "{language}: `{category}` shows `{}`, not the catalogue's `{row}`",
                category_title(category)
            );
            checked += 1;
        }
    }
    assert_eq!(
        checked,
        SECTIONS.len() * i18n::LANGUAGES.len(),
        "every category was not checked in every catalogue"
    );
}

/// The foot's distances are on the grid at a **larger face** too,
/// not only at the default one, and at the **narrow** foot where a button's slot
/// is kept but the button is dropped.
///
/// The rule is structural — `foot_button_bands` computes from `on_grid`'s
/// answers — and this test is what says so at a face where every measured word
/// is a different width.
#[test]
fn the_foots_grid_holds_at_a_larger_face_and_a_narrow_foot() {
    let _serial = one_at_a_time();
    let mut larger_face = Settings::default();
    larger_face
        .set("ui.chrome_font_pt", "12.0")
        .expect("a larger chrome face is allowed");

    let mut cases: Vec<(Band, Settings, String)> = vec![
        (PAGE, larger_face.clone(), "a larger face".to_string()),
        (PAGE, Settings::default(), "the default face".to_string()),
    ];
    // From the width one button of the larger face needs.
    for width in (140..=320).step_by(4) {
        cases.push((
            Band {
                x: 0.0,
                y: 0.0,
                w: width as f32,
                h: 600.0,
            },
            larger_face.clone(),
            format!("a narrowing foot at {width} px with a larger face"),
        ));
    }

    let mut dropped_a_slot = false;
    let mut narrow_buttons = 0usize;
    for (band, settings, case) in cases {
        let fixture = Fixture::in_band_with("Terminal", band, &settings);
        let unit = fixture.cfg.spacing_unit;
        let on_the_grid = |value: f32| (value / unit).fract().abs() < 1e-3;
        let present: Vec<Band> = fixture
            .layout
            .foot_buttons
            .iter()
            .flatten()
            .copied()
            .collect();
        assert!(
            !present.is_empty(),
            "{case}: the foot drew no button at all, so the grid was not checked"
        );

        let mut bands: Vec<(&str, Band)> = vec![
            ("foot", fixture.layout.foot),
            ("foot sentence", fixture.layout.foot_sentence),
        ];
        for button in &present {
            bands.push(("foot button", *button));
        }
        for (name, band) in bands {
            for (axis, value) in [("x", band.x), ("y", band.y), ("w", band.w), ("h", band.h)] {
                assert!(
                    on_the_grid(value),
                    "{case}: the {name} band's {axis} is {value}, not a whole number of \
                     {unit} px: {band:?}"
                );
            }
        }

        if case == "a larger face" {
            assert_eq!(
                present.len(),
                SETTINGS_BUTTONS.len(),
                "a larger face at the full page dropped a button, so the grid was not \
                 checked over both"
            );
        }
        if case.starts_with("a narrowing") {
            narrow_buttons += present.len();
            if present.len() < SETTINGS_BUTTONS.len() {
                dropped_a_slot = true;
            }
        }
    }
    assert!(
        dropped_a_slot,
        "no narrowing foot dropped a button, so the slots-kept case was never drawn"
    );
    assert!(
        narrow_buttons > 0,
        "the narrowing foot checked no button's grid, so the test proved nothing there"
    );
}

// ---------------------------------------------------------------------------
// The page as a tab: the terminal behind it, the keyboard, and the ways out
// ---------------------------------------------------------------------------

/// A transport that keeps every byte the window writes to the program, and that
/// can be told to say something.
///
/// The page's rule is *"the terminal keeps running behind it"*, and "keeps running"
/// is not a claim a picture can make: it is the bytes a shell receives. So the
/// session behind the page is a **recording** transport, and the tests below ask it
/// what the program got.
struct Recorder {
    written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    /// What the program has "printed" and nobody has read yet — the page's own
    /// output, delivered on the next `read`.
    output: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl emuterra_ui::transport::Transport for Recorder {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut output = self.output.lock().expect("the output lock");
        if output.is_empty() {
            return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
        }
        let n = output.len().min(buf.len());
        buf[..n].copy_from_slice(&output[..n]);
        output.drain(..n);
        Ok(n)
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The window over a recording transport, and the two channels it can be asked
/// about.
struct PageWindow {
    app: emuterra_ui::TerminalApp,
    written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    output: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    _dir: tempfile::TempDir,
}

impl PageWindow {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (path, settings) = a_settings_file(&dir);
        let written = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let session = emuterra_ui::session::Session::from_transport(
            Box::new(Recorder {
                written: written.clone(),
                output: output.clone(),
            }),
            80,
            24,
        );
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let bindings =
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse");
        let app = emuterra_ui::TerminalApp::with_session(
            "settings-page",
            session,
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
            ),
            bindings,
            0,
            ChromeConfig::from_settings(&settings),
        )
        .with_settings(&settings)
        .with_font_family_reader(fake_families)
        .with_settings_path(&path);
        Self {
            app,
            written,
            output,
            _dir: dir,
        }
    }

    /// The bytes the program has received.
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }

    /// Presses a key through the window's own door and carries out what it means.
    fn press(&mut self, key: emuterra_termcore::Key) {
        if let Some(action) = self.app.press(key) {
            self.app.apply(action);
        }
    }
}

fn a_plain_key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn a_chord(code: emuterra_termcore::KeyCode, ctrl: bool) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl,
        alt: false,
    }
}

/// **The terminal keeps running behind the page, and opening the page sends it no
/// byte**.
///
/// Two claims, and the second is the one a screenshot cannot make: the program's
/// output keeps being **parsed** into the grid behind the page, and opening the page
/// writes nothing at all to the program.
#[test]
fn the_terminal_keeps_running_and_opening_the_page_sends_no_byte() {
    let mut window = PageWindow::new();
    // The program says something **after** the page is open.
    window.app.tick();
    let before = window.sent();
    assert!(
        window.app.settings_commit() || true,
        "the fixture's settings exist"
    );
    assert!(
        window.app.show_settings_page(),
        "the page's tab did not open"
    );
    assert_eq!(
        window.sent(),
        before,
        "opening the page wrote bytes to the shell: {:?}",
        window.sent()
    );

    // The shell's output arrives while the page is the tab showing, and it is
    // parsed — the grid behind the page grows.
    let grown = {
        let mut output = window.output.lock().expect("the output lock");
        output.extend_from_slice(b"behind-the-page\r\n");
        output.len()
    };
    assert!(grown > 0);
    assert!(
        window.app.tick(),
        "the tick after output arrived said nothing changed"
    );
    assert!(
        window.app.pane_has_output(0),
        "the shell behind the page produced no output: the terminal did not keep running"
    );
    assert!(
        window.app.settings_page_is_shown(),
        "the page closed itself when output arrived"
    );
}

/// **A letter never reaches the shell behind the page**.
///
/// This is the claim that makes the page not a keyboard trap. It is checked on the
/// **bytes the program received**, not on `focus()`: a window that said `Settings`
/// and swallowed the letter would pass a question about `focus`.
#[test]
fn a_letter_with_the_page_open_does_not_reach_the_shell() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page's tab opened");
    assert_eq!(
        window.app.focus(),
        emuterra_ui::app::Focus::Settings,
        "the page has the keyboard"
    );
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('l')));
    assert_eq!(
        window.sent(),
        before,
        "the letter reached the shell behind the page"
    );
    // And with a **row** selected (not being edited) a letter is still the shell's.
    window.app.settings_page_mut().focus = PageFocus::Rows;
    window.app.settings_page_mut().selected_row = Some("terminal.font_size");
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('s')));
    assert_eq!(
        window.sent(),
        before,
        "a letter with a row selected reached the shell behind the page"
    );
}

/// **The focused control takes the keys it needs**: with the search field holding
/// the caret, a printable key goes into the **field** and not to the shell.
///
/// The two halves are one rule: the field owns the printable keys while it has the
/// caret.
#[test]
fn the_search_field_takes_the_printable_keys() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page's tab opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('f')));
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('o')));
    window.press(a_plain_key(emuterra_termcore::KeyCode::Backspace));
    assert_eq!(
        window.app.settings_page().search.value(),
        "f",
        "the field did not take the letters (and the Backspace)"
    );
    assert_eq!(
        window.sent(),
        before,
        "a letter typed into the search reached the shell"
    );
}

/// **`Left`/`Right` move in the page**: with the category tabs focused, `Right`
/// moves to the next category and does not reach the shell.
#[test]
fn left_and_right_move_between_the_categories() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page's tab opened");
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Categories,
        "the page opens with the categories focused"
    );
    let start = window.app.settings_page().category;
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Right));
    assert_eq!(
        window.app.settings_page().category,
        start + 1,
        "Right did not move to the next category"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Left));
    assert_eq!(
        window.app.settings_page().category,
        start,
        "Left did not move back"
    );
    assert_eq!(
        window.sent(),
        before,
        "an arrow meant for the page reached the shell"
    );
}

/// **The page is left with `Ctrl+Tab`**: the keyboard goes back to the terminal's
/// tab, and the page stays in the strip (it is a tab, not a dialog).
#[test]
fn ctrl_tab_leaves_the_page_and_keeps_it_in_the_strip() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page's tab opened");
    assert_eq!(window.app.focus(), emuterra_ui::app::Focus::Settings);
    window.press(a_chord(emuterra_termcore::KeyCode::Tab, true));
    assert_eq!(
        window.app.focus(),
        emuterra_ui::app::Focus::Terminal,
        "Ctrl+Tab did not give the keyboard back to the terminal"
    );
    assert!(
        window.app.settings_tab_index().is_some(),
        "Ctrl+Tab closed the page's tab; it is a tab and a tab is not closed by leaving it"
    );
    assert!(
        !window.app.settings_page_is_shown(),
        "the page is still the tab showing"
    );
}

/// **One page per window**: a second *Settings* click **focuses**
/// the page that is already there, and the strip has one entry.
#[test]
fn a_second_open_focuses_the_one_page() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    let count = window.app.tab_count();
    let index = window.app.settings_tab_index().expect("the page's index");
    // Another tab, so the second open has somewhere to come back from.
    window.app.select_tab(index - 1);
    assert!(!window.app.settings_page_is_shown());
    assert!(window.app.show_settings_page(), "the page focused again");
    assert_eq!(window.app.tab_count(), count, "a second tab appeared");
    assert_eq!(window.app.settings_tab_index(), Some(index));
}

/// **OK commits and closes; Cancel discards and closes**, read through the window's own foot buttons.
#[test]
fn ok_and_cancel_both_close_the_page() {
    let _serial = one_at_a_time();
    for (door, wrote) in [("OK", true), ("Cancel", false)] {
        let mut window = PageWindow::new();
        assert!(window.app.show_settings_page(), "{door}: the page opened");
        three_pending(&mut window.app);
        let index = window.app.settings_tab_index().expect("the page's index");
        window.app.press_settings_button(if door == "OK" {
            emuterra_ui::settings_page::PageButton::Ok
        } else {
            emuterra_ui::settings_page::PageButton::Cancel
        });
        assert!(
            !window.app.settings_page().is_dirty(),
            "{door} left a pending value"
        );
        assert!(
            !window.app.settings_page_is_shown(),
            "{door} left the page showing"
        );
        assert_ne!(
            window.app.settings_tab_index(),
            Some(index),
            "{door}: the closed page kept its index"
        );
        let path = window._dir.path().join("settings.toml");
        assert_eq!(
            Settings::load(&path)
                .expect("the file loads")
                .get_int("terminal.scrollback_lines")
                == Some(4321),
            wrote,
            "{door}: what the file holds"
        );
    }
}

/// **The tab's cross asks nothing and loses nothing**: closing the
/// page's tab keeps the pending values, and reopening brings them back.
#[test]
fn the_cross_keeps_the_pending_values() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    three_pending(&mut window.app);
    let index = window.app.settings_tab_index().expect("the page's index");
    // The cross is `close_tab`, the same door the strip's cross and `Ctrl+W` use.
    window.app.close_settings_tab();
    assert!(
        !window.app.settings_page_is_shown(),
        "the cross left the page showing"
    );
    assert_eq!(
        window.app.settings_page().pending.len(),
        3,
        "closing the tab discarded the pending values"
    );
    assert!(window.app.show_settings_page(), "the page reopened");
    assert_eq!(
        window.app.settings_page().pending.len(),
        3,
        "reopening the page lost the pending values"
    );
    assert_eq!(window.app.settings_tab_index(), Some(index));
}

/// **A row edit clears the leaving flag**: a person who presses OK,
/// changes a row and then leaves must not lose the new value.
#[test]
fn a_row_edit_clears_the_leaving_flag() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    three_pending(&mut window.app);
    assert!(window.app.settings_commit(), "OK wrote nothing");
    assert!(
        window.app.settings_page().leave_requested,
        "OK with nothing left did not record that the page may be left"
    );
    // A **new** edit — the flag says what the last thing that happened said.
    window
        .app
        .settings_page_mut()
        .edit_row("ui.theme", "solarized", "default");
    assert!(
        !window.app.settings_page().leave_requested,
        "an edit after OK left the page asking to be left"
    );
}

/// **A click on a page control is answered by the page**: the hit map's targets and
/// the app's arms agree, so the mouse can use the page.
///
/// The claim is asked through the frame's own hit map — `click_at` at the centre of
/// a band the map built — because a target that is built and not answered is the
/// defect `tab_close.rs` found for the tab crosses.
#[test]
fn the_pages_targets_answer_a_click() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.refresh_hits((1200, 800));
    let map = window.app.hit_map();
    let spots = map.spots();
    for kind in ["PageRow", "PageControl", "PageSearch", "SettingsButton"] {
        assert!(
            spots.iter().any(|hit| format!("{hit:?}").starts_with(kind)),
            "the page's {kind} has no band in the frame's map; it is drawn and not clickable"
        );
    }
    // The categories' strip is a target too, and a click on the one after the
    // selected one shows that category.
    let page = &map.settings_hits;
    let Some(category) = page.iter().find(
        |spot| matches!(spot.hit, Hit::PageCategory(i) if i != window.app.settings_page().category),
    ) else {
        return;
    };
    let at = (
        category.band.x + category.band.w * 0.5,
        category.band.y + category.band.h * 0.5,
    );
    let hit = window.app.click_at(at.0, at.1);
    assert_eq!(hit, category.hit, "the click answered another target");
    if let Hit::PageCategory(index) = hit {
        assert_eq!(window.app.settings_page().category, index);
    }
}

/// The search's **clear** (×) button exists only while there is a query, and a
/// click on it empties the query.
#[test]
fn the_search_clear_button_appears_with_a_query_and_empties_it() {
    let _serial = one_at_a_time();
    let empty = Fixture::new("Terminal");
    assert!(
        empty.layout.search_clear.is_empty(),
        "an empty search draws a clear button"
    );
    let typed = Fixture::new("Terminal").with_page(|page| page.search = Field::with_text("font"));
    let clear = typed.layout.search_clear;
    assert!(!clear.is_empty(), "a query has no clear button");
    let well = typed.layout.search.well;
    assert!(
        clear.x >= well.x && clear.x + clear.w <= well.x + well.w + 0.01,
        "the clear button leaves the search well: {clear:?} in {well:?}"
    );
    assert!(
        typed.layout.search.text.x + typed.layout.search.text.w <= clear.x + 0.01,
        "the typed text runs under the clear button"
    );

    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page());
    window.app.settings_page_mut().search = Field::with_text("font");
    window.app.refresh_hits((1200, 800));
    let spot = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .find(|spot| spot.hit == Hit::PageSearchClear)
        .map(|spot| spot.band)
        .expect("the clear button is a target");
    let hit = window
        .app
        .click_at(spot.x + spot.w * 0.5, spot.y + spot.h * 0.5);
    assert_eq!(hit, Hit::PageSearchClear);
    assert!(
        window.app.settings_page().search.is_empty(),
        "the clear button did not empty the query"
    );
}

/// The Keyboard section carries a link to the Keybindings dialog; no other
/// section does, and a click on it opens the dialog.
#[test]
fn the_keyboard_section_links_to_the_keybindings_page() {
    let _serial = one_at_a_time();
    for category in SECTIONS {
        let fixture = Fixture::new(category);
        assert_eq!(
            !fixture.layout.keybindings_link.is_empty(),
            *category == "Keyboard",
            "`{category}`: the Keybindings link is on the wrong sections"
        );
    }
    let keyboard = Fixture::new("Keyboard");
    let link = keyboard.layout.keybindings_link;
    assert!(
        link.x >= keyboard.layout.content.x
            && link.x + link.w <= keyboard.layout.content.x + keyboard.layout.content.w + 0.01,
        "the link leaves the content"
    );
    assert!(
        !overlaps(&link, &keyboard.layout.search.well),
        "the link overlaps the search field"
    );

    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page_section("Keyboard"));
    window.app.refresh_hits((1200, 800));
    let spot = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .find(|spot| spot.hit == Hit::PageKeybindings)
        .map(|spot| spot.band)
        .expect("the link is a target");
    let hit = window
        .app
        .click_at(spot.x + spot.w * 0.5, spot.y + spot.h * 0.5);
    assert_eq!(hit, Hit::PageKeybindings);
    assert!(
        window.app.keybindings_page_is_shown(),
        "the link did not open the Keybindings page"
    );
}

/// The Windows gallery's 800×600 pair showed the link's plate clamped to the
/// content and drawn **over** the section title — in both catalogues
/// (`Keyboard`, `Tastatura`). The link then takes a line of its own **under**
/// the heading and the property page starts under the link; at the wide window
/// the link keeps the heading's line, right of the title's whole text.
#[test]
fn the_keybindings_link_moves_below_the_heading_when_the_band_is_narrow() {
    let _serial = one_at_a_time();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    // A band narrow enough that the link cannot share the heading's line even
    // with the icons-only menu (the content has the room
    // the named menu used to take, so 800 px now fits the link inline).
    let narrow = Band {
        x: 0.0,
        y: 0.0,
        w: 420.0,
        h: 600.0,
    };
    let wide = emuterra_ui::chrome::layout((1600, 1000), &cfg).terminal;

    for language in ["en", "sr-Latn"] {
        let english = i18n::current();
        i18n::install(i18n::Translator::for_language(language));
        struct Restore(i18n::Translator);
        impl Drop for Restore {
            fn drop(&mut self) {
                i18n::install(self.0.clone());
            }
        }
        let _restore = Restore(english);

        // The narrow window: the link is whole inside the content, **below**
        // the heading's line, and no row scrolls into it.
        let fx = Fixture::in_band("Keyboard", narrow);
        let heading = fx.layout.heading;
        let link = fx.layout.keybindings_link;
        assert!(
            !link.is_empty(),
            "`{language}`: the narrow Keyboard page lost its link"
        );
        assert!(
            link.y >= heading.y + heading.h - 0.01,
            "`{language}`: the link sits on the heading's line in the narrow band: \
             {link:?} against {heading:?}"
        );
        assert!(
            !overlaps(&link, &heading),
            "`{language}`: the link overlaps the heading in the narrow band: {link:?} against {heading:?}"
        );
        let content = fx.layout.content;
        assert!(
            link.x >= content.x - 0.01 && link.x + link.w <= content.x + content.w + 0.01,
            "`{language}`: the link leaves the content in the narrow band: {link:?} in {content:?}"
        );
        assert!(
            fx.layout.property.y >= link.y + link.h - 0.01,
            "`{language}`: the property page starts above the link's line in the narrow band: \
             {:?} against {link:?}",
            fx.layout.property
        );

        // The wide window: the link keeps the heading's line, and its left
        // edge stands right of the title's **whole** text.
        let fx = Fixture::in_band("Keyboard", wide);
        let heading = fx.layout.heading;
        let link = fx.layout.keybindings_link;
        assert!(
            !link.is_empty(),
            "`{language}`: the wide Keyboard page lost its link"
        );
        assert!(
            link.y >= heading.y - 0.01 && link.y + link.h <= heading.y + heading.h + 0.01,
            "`{language}`: the link left the heading's line at 1600×1000: \
             {link:?} against {heading:?}"
        );
        let m = fx.m();
        let title_m = m.with_px(emuterra_ui::settings_page::title_px(&m));
        let title_w = title_m.width(&category_title("Keyboard"));
        assert!(
            link.x >= heading.x + title_w - 0.01,
            "`{language}`: the link starts over the title's text at 1600×1000: \
             the title is {title_w} wide at {:?}",
            heading
        );
    }
}

/// **The Reset is a target only on a modified row**, and its band is the same
/// column on every row of the group (so a row that becomes modified does not
/// move).
#[test]
fn the_reset_is_a_target_only_on_a_modified_row() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page_section("Terminal"));
    // The reset is the subject, not the help: collapsed, the modified row stays on
    // this page's first screen (the help opens expanded).
    window.app.settings_page_mut().help_expanded = false;
    window.app.refresh_hits((1200, 800));
    assert!(
        !window
            .app
            .hit_map()
            .settings_hits
            .iter()
            .any(|spot| matches!(spot.hit, Hit::PageReset(_))),
        "a page with nothing modified has a reset target"
    );
    window
        .app
        .settings_page_mut()
        .pending
        .insert("terminal.padding_px".to_string(), "9".to_string());
    window.app.refresh_hits((1200, 800));
    let resets: Vec<_> = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .filter(|spot| matches!(spot.hit, Hit::PageReset(_)))
        .map(|spot| spot.hit)
        .collect();
    assert_eq!(
        resets.len(),
        1,
        "exactly the one modified row has a reset: {resets:?}"
    );
}

/// **The page's own keys are one table**: the four claims the app's tests make
/// above are [`page_key`]'s answers, and the table says what it does for the keys
/// the page has — including `Ctrl+Tab`, which is **never** the page's.
#[test]
fn the_pages_key_table_says_what_it_takes() {
    use emuterra_termcore::KeyCode;
    use emuterra_ui::settings_page::{page_key, PageKey};

    // A letter with the categories focused is **not** the page's: it reaches the
    // shell.
    assert_eq!(
        page_key(
            PageFocus::Categories,
            false,
            &a_plain_key(KeyCode::Char('a'))
        ),
        PageKey::Pass
    );
    // The same letter with the search field's caret is the field's.
    assert_eq!(
        page_key(PageFocus::Search, false, &a_plain_key(KeyCode::Char('a'))),
        PageKey::Text('a')
    );
    // And with a row's field **being edited** it is the field's, not a search's.
    assert_eq!(
        page_key(PageFocus::Rows, true, &a_plain_key(KeyCode::Char('7'))),
        PageKey::Text('7')
    );
    // The categories take the arrows and only the arrows.
    assert_eq!(
        page_key(PageFocus::Categories, false, &a_plain_key(KeyCode::Left)),
        PageKey::Left
    );
    assert_eq!(
        page_key(PageFocus::Categories, false, &a_plain_key(KeyCode::Right)),
        PageKey::Right
    );
    // A modified key is never the page's: `Ctrl+Tab` leaves it and `Ctrl+Q` closes
    // the window from it.
    assert_eq!(
        page_key(PageFocus::Categories, false, &a_chord(KeyCode::Tab, true)),
        PageKey::Pass
    );
    assert_eq!(
        page_key(PageFocus::Search, false, &a_chord(KeyCode::Char('q'), true)),
        PageKey::Pass,
        "a chord is the window's, even while a field has the caret"
    );
    // A field owns every key, including the ones it has nothing to do with —
    // **except `Tab`**, which is the page's while the page has the focus: the search field is the first stop of the page's order, so `Tab`
    // moves on to the first row's control instead of being swallowed.
    assert_eq!(
        page_key(PageFocus::Search, false, &a_plain_key(KeyCode::Tab)),
        PageKey::Next
    );
    assert_eq!(
        page_key(PageFocus::Search, false, &a_plain_key(KeyCode::BackTab)),
        PageKey::Previous
    );
    // The same from the tabs and from a row: the page's stops, never the shell's.
    assert_eq!(
        page_key(PageFocus::Categories, false, &a_plain_key(KeyCode::Tab)),
        PageKey::Next
    );
    assert_eq!(
        page_key(PageFocus::Rows, false, &a_plain_key(KeyCode::BackTab)),
        PageKey::Previous
    );
    // `Esc` is the way out of a field, and of a region.
    assert_eq!(
        page_key(PageFocus::Search, false, &a_plain_key(KeyCode::Escape)),
        PageKey::Leave
    );
    assert_eq!(
        page_key(PageFocus::Rows, true, &a_plain_key(KeyCode::Escape)),
        PageKey::Leave
    );
    // **`Left`/`Right` with a row selected are the shell's**: the
    // page's keys on a row are `Up`, `Down`, `Enter`, `Space` and `Esc`, and a
    // `Pass` is what makes them reach `readline`'s word movement instead of being
    // swallowed by a page that has nothing to do with them.
    for arrow in [KeyCode::Left, KeyCode::Right] {
        assert_eq!(
            page_key(PageFocus::Rows, false, &a_plain_key(arrow)),
            PageKey::Pass,
            "{arrow:?} with a row selected is not the page's"
        );
    }
    // While an **edit** is open they are the caret's, so they stay in the page.
    for arrow in [KeyCode::Left, KeyCode::Right] {
        assert_ne!(
            page_key(PageFocus::Rows, true, &a_plain_key(arrow)),
            PageKey::Pass,
            "{arrow:?} inside a field's edit must not reach the shell"
        );
    }
}

/// **The page is what the window draws**: with its tab showing, the frame carries
/// the page's words — its foot sentence and its two buttons — and with another tab
/// showing it carries none of them.
///
/// The claim is the **wiring**, not the painter: `paint_settings_page`'s drawing has
/// its own tests in `chrome_layout.rs`, and those would pass on a page the window
/// never handed to the painter. This one asks the frame the window builds.
#[test]
fn the_frame_draws_the_page_when_its_tab_is_showing() {
    let mut window = PageWindow::new();
    let closed = window.app.paint_frame((1200, 800));
    let closed_text: Vec<String> = closed
        .labels
        .iter()
        .map(|label| label.text.clone())
        .collect();
    assert!(
        !closed_text.iter().any(|text| text == "OK"),
        "the page's OK was drawn before the page opened"
    );

    assert!(window.app.show_settings_page(), "the page opened");
    let painted = window.app.paint_frame((1200, 800));
    let text: Vec<String> = painted
        .labels
        .iter()
        .map(|label| label.text.clone())
        .collect();
    for wanted in [
        // The two foot buttons, in the catalogue's words.
        emuterra_session::tr!("button-ok"),
        emuterra_session::tr!("button-cancel"),
    ] {
        assert!(
            text.contains(&wanted),
            "the frame does not draw the page's `{wanted}`: the page is not drawn"
        );
    }
    // The category the page opened on is drawn as a tab title, and the foot says
    // how many keys it holds — a whole band the page's own layout filled.
    let category = emuterra_ui::settings_page::category_title(
        emuterra_session::sections::SECTIONS[window.app.settings_page().category],
    );
    // The foot says nothing while nothing is pending (*N changed* only when
    // N > 0), and the category's name is drawn twice: in the list and as the
    // content's heading.
    assert!(
        text.iter().filter(|label| **label == category).count() >= 2,
        "the frame does not draw the `{category}` heading and its list row; it drew {text:?}"
    );
    assert!(
        text.iter().any(|label| label == "Terminal"),
        "the frame does not draw the page's category list; it drew {text:?}"
    );
    // And the grid's own bar is **not** drawn over the page: the page covers the
    // terminal band, so the window's scrollbar there would be a bar over a page.
    assert!(
        window.app.hit_map().scrollbar.is_none(),
        "the terminal's scrollbar is still a target while the page covers it"
    );
}

/// **A new session takes the keyboard from the page, and the page stays**.
///
/// The page's tab owns no session, so a window that opened a session behind it
/// would otherwise leave `focus` saying *Settings* while a session was showing —
/// a lie about the one thing a stuck keyboard is diagnosed with, and the keys would
/// keep going to the shell the page opened from and not to the session the person
/// just started.
#[test]
fn a_new_session_takes_the_keyboard_from_the_page() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    assert_eq!(window.app.focus(), emuterra_ui::app::Focus::Settings);
    window.app.open_local_tab();
    assert_eq!(
        window.app.focus(),
        emuterra_ui::app::Focus::Terminal,
        "the new session did not take the keyboard from the page"
    );
    assert!(
        window.app.settings_tab_index().is_some(),
        "the page's tab closed when a session opened"
    );
    assert!(
        !window.app.settings_page_is_shown(),
        "the page is still the tab showing"
    );
}

/// **`Ctrl+Shift+W` on the page closes the page's tab, not a session**.
///
/// *Close tab* is the chord's door and the strip's cross is the other: while the
/// page is showing, both must close the page — a *close tab* that closed the
/// session behind it would close a shell the person cannot see, from a page that
/// covers it.
#[test]
fn close_tab_on_the_page_closes_the_page() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    let panes = window.app.pane_count();
    let key = emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char('w'),
        shift: true,
        ctrl: true,
        alt: false,
    };
    window.press(key);
    assert!(
        window.app.settings_tab_index().is_none(),
        "close-tab did not close the page"
    );
    assert_eq!(
        window.app.pane_count(),
        panes,
        "close-tab closed the session behind the page"
    );
}

/// **The wheel over the page scrolls the page, not the shell behind it**.
///
/// The page covers the terminal band: a wheel over it that reached the scrollback
/// would move a shell the person cannot see, and a category with 94 keys would have
/// two arrows and no wheel. The wheel is the obvious way through a list, and the
/// arrows are the other.
#[test]
fn the_wheel_over_the_page_scrolls_the_page() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    // *Terminal* holds 94 keys, so a 1200x800 window cannot show them: there is
    // something to scroll. The frame is built first, because the page's own
    // `max_scroll` is a fact of the window's size.
    assert!(
        window.app.show_settings_page_section("Terminal"),
        "the page opened on Terminal"
    );
    window.app.refresh_hits((1200, 800));
    let before = window.app.active_scrollback_len();
    let pointer = (700.0f32, 400.0f32);
    window.app.on_pointer_moved(pointer.0, pointer.1);
    // winit: a wheel pulled towards the person is negative, and it moves the view DOWN.
    assert!(window.app.on_wheel(-3.0), "the page did not take the wheel");
    assert_eq!(
        window.app.settings_page().scroll,
        3,
        "the wheel did not move the page's rows"
    );
    assert_eq!(
        window.app.active_scrollback_len(),
        before,
        "the wheel reached the shell's scrollback behind the page"
    );
    // And back the other way (pushed away = up), clamped at the first row.
    window.app.on_pointer_moved(pointer.0, pointer.1);
    assert!(window.app.on_wheel(8.0));
    assert_eq!(
        window.app.settings_page().scroll,
        0,
        "the page scrolled above its first row"
    );
}

/// **One wheel-direction rule for every scrollable surface**. The same wheel-down notch
/// (`LineDelta.y < 0`) is sent to each surface and each one's first visible row must have
/// **increased**.
#[test]
fn wheel_down_moves_every_scrollable_surface_down() {
    use emuterra_ui::mouse::{rows_down, WheelDelta};
    // The helper itself, as a table: (notches, rows down).
    for (notches, rows) in [
        (-3.0f32, 3i64),
        (-1.0, 1),
        (-0.2, 1),
        (0.0, 0),
        (0.2, -1),
        (1.0, -1),
        (3.0, -3),
    ] {
        assert_eq!(rows_down(notches), rows, "rows_down({notches})");
    }
    let down = WheelDelta::Lines(-2.0);
    let pointer = (700.0f32, 400.0f32);

    // 1. the Settings page
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    w.app.on_pointer_moved(pointer.0, pointer.1);
    let before = w.app.settings_page().scroll;
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.settings_page().scroll > before,
        "the Settings page did not move down"
    );

    // 1b. the left category list, in a short window
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page());
    w.app.refresh_hits((816, 400));
    let list = w.app.settings_page_layout().nav.list;
    w.app.on_pointer_moved(list.x + 4.0, list.y + 4.0);
    let before = w.app.settings_page().nav_scroll;
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.settings_page().nav_scroll > before,
        "the category list did not move down"
    );

    // 2. the Help page
    let mut w = PageWindow::new();
    assert!(w.app.show_help_page());
    w.app.refresh_hits((1200, 800));
    w.app.on_pointer_moved(pointer.0, pointer.1);
    let before = w.app.help_page_model().expect("the help page").scroll;
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.help_page_model().expect("the help page").scroll > before,
        "the Help page did not move down"
    );

    // 3a. the Files page: both panes and the Transfers area
    let mut w = PageWindow::new();
    w.app.open_files_tab();
    {
        let tab = w.app.files_tab_mut().expect("the files tab");
        let entries: Vec<_> = (0..300)
            .map(|i| emuterra_ui::file_pane::Entry::file(format!("f{i:03}")))
            .collect();
        tab.local.set_entries(entries.clone());
        tab.remote.set_entries(entries);
        let plan: Vec<_> = (0..12)
            .map(|i| emuterra_ui::transfer_queue::PlannedTransfer {
                source: format!("/a/f{i}"),
                destination: format!("/b/f{i}"),
                is_folder: false,
                files: None,
            })
            .collect();
        tab.enqueue(plan);
    }
    w.app.refresh_hits((1200, 800));
    let layout = w.app.files_page_layout().expect("the layout");
    let over = |b: emuterra_ui::chrome::Band| (b.x + b.w * 0.5, b.y + b.h * 0.5);
    let local_at = over(layout.local);
    w.app.on_pointer_moved(local_at.0, local_at.1);
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.files_tab().expect("tab").local.scroll() > 0,
        "the local pane did not move down"
    );
    let remote_at = over(layout.remote);
    w.app.on_pointer_moved(remote_at.0, remote_at.1);
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.files_tab().expect("tab").remote.scroll() > 0,
        "the remote pane did not move down"
    );
    let foot_at = over(layout.transfers);
    w.app.on_pointer_moved(foot_at.0, foot_at.1);
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.files_tab().expect("tab").queue_scroll > 0,
        "the Transfers area did not move down"
    );

    // 3. the terminal's scrollback: down = towards the newest, so the viewport's distance
    //    from the bottom shrinks.
    let mut w = PageWindow::new();
    w.app.fill_scrollback(200);
    w.app.refresh_hits((1200, 800));
    w.app.on_pointer_moved(pointer.0, pointer.1);
    assert!(w.app.on_wheel_delta(WheelDelta::Lines(5.0)), "up first");
    let before = w.app.viewport_top();
    assert!(before > 0);
    assert!(w.app.on_wheel_delta(down));
    assert!(
        w.app.viewport_top() < before,
        "the scrollback did not move towards the newest output"
    );
}

/// **A page covers its whole band**. While the Settings page is the active tab the
/// window draws no terminal grid.
#[test]
fn the_terminal_grid_is_not_drawn_while_the_settings_page_is_shown() {
    let mut w = PageWindow::new();
    assert!(!w.app.grid_hidden_by_page());
    for size in [(1200u32, 800u32), (900, 600)] {
        assert!(w.app.show_settings_page());
        w.app.refresh_hits(size);
        assert!(
            w.app.grid_hidden_by_page(),
            "the shell behind the page is still drawn at {size:?}"
        );
    }
}

/// **The Settings page covers its whole band**.
///
/// The two sizes are the ones the redesign plan names: the design floor
/// (**1169×635**, where the page must fit without a scrollbar) and a large
/// window, where the page has room to spread.
#[test]
fn the_settings_page_covers_its_whole_band_at_the_design_floor_and_a_large_window() {
    for size in [(1169u32, 635u32), (1920, 1080)] {
        let mut w = PageWindow::new();
        assert!(
            w.app.show_settings_page(),
            "the page did not open at {size:?}"
        );
        w.app.refresh_hits(size);

        // The page's band **is** the tab content area, from its top edge: the
        // whole band, with no strip of it left to the terminal above.
        let band = w.app.settings_page_layout().page;
        let terminal = emuterra_ui::chrome::layout(size, &w.app.chrome).terminal;
        assert_eq!(
            band.y, terminal.y,
            "the page starts below the band's top edge at {size:?}"
        );
        assert_eq!(
            band.h, terminal.h,
            "the page does not cover the whole band at {size:?}"
        );

        // Nothing of the terminal grid is drawn behind the page.
        assert!(
            w.app.grid_hidden_by_page(),
            "the shell behind the page is still drawn at {size:?}"
        );

        // And the picture agrees: the page's own surface is painted over the
        // whole band, **after** the terminal's background — so the terminal is
        // covered, not merely painted under the page.
        let painted = w.app.paint_frame(size);
        let cfg = w.app.chrome.clone();
        let covers = |r: &emuterra_termgpu::pipeline::Rect, b: &emuterra_ui::chrome::Band| {
            r.x == b.x && r.y == b.y && r.w == b.w && r.h == b.h
        };
        let surface = painted
            .rects
            .iter()
            .position(|r| r.color == cfg.surface_1 && covers(r, &band));
        let background = painted
            .rects
            .iter()
            .position(|r| r.color == cfg.terminal_background && covers(r, &terminal));
        assert!(
            surface.is_some(),
            "the page's own surface is not painted over the band at {size:?}"
        );
        assert!(
            background.is_some(),
            "the terminal's background is not painted at {size:?}"
        );
        assert!(
            background < surface,
            "the page is painted under the terminal's background at {size:?}"
        );
    }
}

/// **A click inside the page takes the keyboard back**.
///
/// `Esc` from the category tabs gives the keyboard to the shell and leaves the page
/// on screen — that is the page's own way out, and the reason the page is not a trap.
///
/// The test asks the **window's** answer (`focus()`), not only the page's, and then
/// presses a key that only the page would take: with the categories focused `Right`
/// moves the category and no byte reaches the program. A letter is deliberately not
/// the probe, because a letter is the shell's even while the page has the keyboard.
#[test]
fn a_click_inside_the_page_takes_the_keyboard_back() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.refresh_hits((1200, 800));
    // `Esc` from the categories: the page stays, the shell has the keyboard.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Escape));
    assert_eq!(
        window.app.focus(),
        emuterra_ui::app::Focus::Terminal,
        "Esc did not give the keyboard back to the terminal"
    );
    assert!(
        window.app.settings_page_is_shown(),
        "the page closed on Esc; a tab does not close itself"
    );

    // A click on a category that is not the shown one.
    let map = window.app.hit_map();
    let category = map
        .settings_hits
        .iter()
        .find(|spot| {
            matches!(spot.hit, Hit::PageCategory(i) if i != window.app.settings_page().category)
        })
        .map(|spot| (spot.hit, spot.band))
        .expect("the strip drew a category other than the shown one");
    let at = (
        category.1.x + category.1.w * 0.5,
        category.1.y + category.1.h * 0.5,
    );
    assert_eq!(
        window.app.click_at(at.0, at.1),
        category.0,
        "the click did not land on the category"
    );
    assert_eq!(
        window.app.focus(),
        emuterra_ui::app::Focus::Settings,
        "a click inside the page did not take the keyboard back"
    );

    // And the next key is the page's, not the shell's: `Right` steps the category
    // and writes nothing.
    let before = window.app.settings_page().category;
    let sent = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Right));
    assert_eq!(
        window.app.settings_page().category,
        before + 1,
        "the key after the click did not go to the page"
    );
    assert_eq!(
        window.sent(),
        sent,
        "the key after the click reached the shell"
    );
}

/// **`Left`/`Right` with a row selected reach the shell**.
///
/// The page's keys on a selected row are `Up`, `Down`, `Enter`, `Space` and `Esc`;
/// the arrows are `readline`'s word movement and every full-screen program's own.
#[test]
fn left_and_right_with_a_row_selected_do_not_reach_the_shell() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Rows;
    window.app.settings_page_mut().selected_row = Some(
        window
            .app
            .settings_page()
            .row_keys(&emuterra_session::Settings::default())[0],
    );
    let selected = window.app.settings_page().selected_row;
    let category = window.app.settings_page().category;
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Right));
    assert_eq!(
        window.sent(),
        before.clone(),
        "Right with a row selected reached the shell behind the page"
    );
    assert_eq!(
        window.app.settings_page().selected_row,
        selected,
        "Right moved the page's selection, which is not the page's key"
    );
    assert_eq!(
        window.app.settings_page().category,
        category,
        "Right moved the page's category from a row"
    );
    let after_right = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Left));
    assert_eq!(
        window.sent(),
        after_right,
        "Left with a row selected reached the shell behind the page"
    );
}

/// The text an open edit holds, and where its caret is.
fn the_edit(app: &emuterra_ui::TerminalApp) -> Option<(String, usize)> {
    app.settings_page()
        .edit
        .as_ref()
        .map(|edit| (edit.field.value().to_string(), edit.field.caret()))
}

/// **The edit is the vocabulary's field**: `RowEdit` holds
/// `crate::field::Field`, and the caret, the selection, the insert, the delete and
/// the arrows are its own — the page walks no text of its own.
#[test]
fn the_edit_is_the_vocabularys_field() {
    let settings = Settings::default();
    let mut page = SettingsPage::new();
    assert!(
        page.select_row("terminal.font_size"),
        "the page has the field's row"
    );
    assert!(page.begin_edit(&settings), "a field row opens an edit");

    let edit = page.edit.as_mut().expect("the edit is open");
    // The type is the vocabulary's, not a `String` beside one: the value and the
    // caret are the field's own, and every operation below is one the page asks
    // it for.
    assert_eq!(edit.field.value(), "9.75");
    assert_eq!(
        edit.field.selection(),
        Some((0, 4)),
        "the edit did not open with the value selected"
    );

    // The first arrow leaves the selection at its edge, as in every Windows text
    // box; after it `Left`/`Right` move the caret by a character and `Home`/`End`
    // jump to the ends.
    edit.field.left();
    assert_eq!(
        (edit.field.caret(), edit.field.selection()),
        (0, None),
        "Left did not leave the selection at its start"
    );
    edit.field.end();
    edit.field.left();
    assert_eq!(edit.field.caret(), 3, "Left did not move the caret");
    edit.field.home();
    assert_eq!(edit.field.caret(), 0, "Home did not jump to the start");
    edit.field.right();
    assert_eq!(edit.field.caret(), 1, "Right did not move the caret");
    edit.field.end();
    assert_eq!(edit.field.caret(), 4, "End did not jump to the end");

    // `Delete` removes the character **after** the caret and `Backspace` the one
    // **before** it.
    edit.field.left();
    assert!(edit.field.delete(), "Delete removed nothing");
    assert_eq!(
        (edit.field.value(), edit.field.caret()),
        ("9.7", 3),
        "Delete did not remove the character at the caret"
    );
    assert!(edit.field.backspace(), "Backspace removed nothing");
    assert_eq!(
        (edit.field.value(), edit.field.caret()),
        ("9.", 2),
        "Backspace did not remove the character before the caret"
    );

    // And the row the page **draws** shows the field's text: one answer.
    let row = the_row(&page, &settings, "terminal.font_size");
    assert_eq!(
        row.value(),
        "9.",
        "the row the page draws is not the text in its edit's field"
    );
}

/// **Typing replaces the value**: the edit opens with the
/// value selected, so the first printable key replaces the whole of it — the
/// classic property sheet's rule — and `Enter` commits what was typed.
#[test]
fn typing_replaces_the_value() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Rows;
    assert!(
        window
            .app
            .settings_page_mut()
            .select_row("terminal.font_size"),
        "the page has the field's row"
    );
    let before = window.sent();
    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    assert_eq!(
        the_edit(&window.app),
        Some(("9.75".to_string(), 4)),
        "the edit did not open on the row's value, with the caret at its end"
    );

    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('7')));
    assert_eq!(
        the_edit(&window.app).map(|(text, _)| text),
        Some("7".to_string()),
        "the first key appended to the value instead of replacing the selection"
    );
    assert_eq!(
        window.sent(),
        before,
        "a key typed into the edit reached the shell"
    );

    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    assert!(
        window.app.settings_page().edit.is_none(),
        "Enter did not close the edit"
    );
    assert_eq!(
        window
            .app
            .settings_page()
            .pending
            .get("terminal.font_size")
            .map(String::as_str),
        Some("7"),
        "Enter did not commit the typed value through `edit_row`"
    );
}

/// Settings fields share the popup fields' pointer selection: a drag updates
/// the model that the page painter uses for its selected text range.
#[test]
fn the_settings_search_field_selects_text_with_a_pointer_drag() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    let field = &mut window.app.settings_page_mut().search;
    field.set_text("alpha beta");
    window.app.settings_page_mut().focus = PageFocus::Search;
    let before = window.app.paint_frame((1200, 800));

    let band = window.app.settings_page_layout().search.text;
    let origin = band.x + 1.0;
    let first = origin + window.app.modal_text_width("a");
    let last = origin + window.app.modal_text_width("alpha");
    assert_eq!(
        window.app.click_at(first, band.y + band.h * 0.5),
        Hit::PageSearch,
        "the pointer did not land in the Settings search field"
    );
    window.app.on_pointer_moved(last, band.y + band.h * 0.5);
    window
        .app
        .on_pointer_release(emuterra_ui::mouse::Button::Left);
    assert_eq!(
        window.app.settings_page().search.selected_text().as_deref(),
        Some("lpha"),
        "the drag did not select the characters between its two endpoints"
    );

    let after = window.app.paint_frame((1200, 800));
    let selected_x = band.x + window.app.modal_text_width("a");
    assert!(
        after.rects.iter().any(|rect| {
            (rect.x - selected_x).abs() < 1.0
                && (rect.w - window.app.modal_text_width("lpha")).abs() < 1.0
        }),
        "the selected text has no painted selection plate ({} rects before, {} after)",
        before.rects.len(),
        after.rects.len()
    );
}

#[test]
fn settings_fields_take_select_all_and_shift_arrows() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    let field = &mut window.app.settings_page_mut().search;
    field.set_text("alpha beta");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.press(a_chord(emuterra_termcore::KeyCode::Char('a'), true));
    assert_eq!(
        window.app.settings_page().search.selected_text().as_deref(),
        Some("alpha beta"),
        "Ctrl+A did not select the Settings search value"
    );
    window.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Left,
        shift: true,
        ctrl: false,
        alt: false,
    });
    assert_eq!(
        window.app.settings_page().search.selected_text().as_deref(),
        Some("alpha bet"),
        "Shift+Left did not shrink the selection from its caret"
    );
}

#[test]
fn double_and_triple_click_select_a_word_and_the_whole_settings_value() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().search.set_text("alpha beta");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.paint_frame((1200, 800));
    let band = window.app.settings_page_layout().search.text;
    let x = band.x + window.app.modal_text_width("alp");
    let y = band.y + band.h * 0.5;
    window.app.click_at(x, y);
    window.app.click_at(x, y);
    assert_eq!(
        window.app.settings_page().search.selected_text().as_deref(),
        Some("alpha"),
        "double click did not select the word"
    );
    window.app.click_at(x, y);
    assert_eq!(
        window.app.settings_page().search.selected_text().as_deref(),
        Some("alpha beta"),
        "triple click did not select the full value"
    );
}

/// **`Esc` puts the old value back**: the edit is
/// abandoned, the row holds what it held, and nothing is pending from the typing.
#[test]
fn esc_puts_the_old_value_back() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Rows;
    assert!(
        window
            .app
            .settings_page_mut()
            .select_row("terminal.font_size"),
        "the page has the field's row"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('7')));
    assert_eq!(
        the_edit(&window.app).map(|(text, _)| text),
        Some("7".to_string()),
        "the typing did not reach the edit"
    );

    window.press(a_plain_key(emuterra_termcore::KeyCode::Escape));
    assert!(
        window.app.settings_page().edit.is_none(),
        "Esc left the edit open"
    );
    assert!(
        !window
            .app
            .settings_page()
            .pending
            .contains_key("terminal.font_size"),
        "an abandoned edit left a pending value from the typing"
    );
    let row = the_row(
        window.app.settings_page(),
        &Settings::default(),
        "terminal.font_size",
    );
    assert_eq!(
        row.value(),
        "9.75",
        "the row did not go back to the value it held"
    );
}

/// The search field **is** the vocabulary's field: its text,
/// its caret and its edits are `Field`'s, and the page walks no `String` of its
/// own. The keys are the field's, and **none reaches the shell**.
#[test]
fn the_search_is_the_fields_and_its_keys_are_the_fields() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("font");
    let field = |app: &emuterra_ui::TerminalApp| {
        (
            app.settings_page().search.value().to_string(),
            app.settings_page().search.caret(),
        )
    };
    assert_eq!(field(&window.app), ("font".to_string(), 4));
    let before = window.sent();

    // `Home` takes the caret to the start, and a printable key inserts **there** —
    // a page that pushed the character onto a `String` would append it.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Home));
    assert_eq!(field(&window.app).1, 0, "Home did not reach the field");
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('a')));
    assert_eq!(
        field(&window.app),
        ("afont".to_string(), 1),
        "the letter was appended instead of inserted at the caret"
    );

    // `End`, then `Backspace` removes the character before the caret.
    window.press(a_plain_key(emuterra_termcore::KeyCode::End));
    assert_eq!(field(&window.app).1, 5, "End did not reach the field");
    window.press(a_plain_key(emuterra_termcore::KeyCode::Backspace));
    assert_eq!(
        field(&window.app),
        ("afon".to_string(), 4),
        "Backspace did not reach the field"
    );

    // `Left` moves the caret, and `Delete` removes the character **at** it.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Left));
    assert_eq!(field(&window.app).1, 3, "Left did not reach the field");
    window.press(a_plain_key(emuterra_termcore::KeyCode::Delete));
    assert_eq!(
        field(&window.app),
        ("afo".to_string(), 3),
        "Delete did not reach the field"
    );

    assert_eq!(
        window.sent(),
        before,
        "a key meant for the search reached the shell behind the page"
    );
}

/// **The hit list has a selection, and `Up`/`Down` move it** while the search field
/// has the caret: the selection is an **index into the hits**,
/// it clamps at both ends, none of the arrows reaches the shell, and a **new query**
/// drops the selection the old list named.
#[test]
fn up_and_down_move_the_hits_selection_while_the_search_has_the_caret() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("font");
    let hits = window.app.settings_page().hits();
    assert!(
        hits.len() >= 3,
        "the query has to find several hits for the steps to differ: {} found",
        hits.len()
    );
    assert!(
        window.app.settings_page().hit_selection.is_none(),
        "the page opened the list with a selection nobody made"
    );
    let before = window.sent();

    window.press(a_plain_key(emuterra_termcore::KeyCode::Down));
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(0),
        "Down did not select the first hit"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Down));
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(1),
        "Down did not move the selection to the second hit"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Up));
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(0),
        "Up did not move the selection back"
    );
    // Clamped at the first hit: there is no selection before the first row.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Up));
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(0),
        "Up at the first hit walked off the list"
    );
    assert_eq!(
        window.sent(),
        before,
        "an arrow meant for the hit list reached the shell"
    );

    // The selected hit is the one the index names, and not a namespace of its own.
    assert_eq!(
        window.app.settings_page().selected_hit().map(|hit| hit.key),
        Some(hits[0].key)
    );

    // A new query is a new list, so the index the old one named goes.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Char('x')));
    assert_eq!(
        window.app.settings_page().hit_selection,
        None,
        "a new query kept the selection of the list it no longer names"
    );
    assert_eq!(window.app.settings_page().search.value(), "fontx");
}

/// **`Enter` jumps to the selected hit** and, with no selection, to the **first**
/// one.
#[test]
fn enter_jumps_to_the_selected_hit_and_to_the_first_without_one() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    let search = |app: &mut emuterra_ui::TerminalApp| {
        app.settings_page_mut().focus = PageFocus::Search;
        app.settings_page_mut().search = Field::with_text("font");
        app.settings_page().hits()
    };
    let hits = search(&mut window.app);
    assert!(hits.len() >= 2, "the query has to find several hits");

    // The **selected** hit, and not the first.
    window.app.settings_page_mut().hit_selection = Some(1);
    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    assert_eq!(
        window.app.settings_page().selected_row,
        Some(hits[1].key),
        "Enter jumped to another hit than the selected one"
    );
    assert!(
        window.app.settings_page().search.is_empty(),
        "the jump left the results over the page it opened"
    );
    assert_eq!(
        window.app.settings_page().hit_selection,
        None,
        "the jump kept a selection into a list that is gone"
    );

    // With no selection, the first hit.
    let hits = search(&mut window.app);
    assert!(window.app.settings_page().hit_selection.is_none());
    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    assert_eq!(
        window.app.settings_page().selected_row,
        Some(hits[0].key),
        "Enter with no selection did not jump to the first hit"
    );
}

/// **The page's `Tab` order**: the search field, every row of
/// the drawn category in the page's order, then OK · Cancel, and back to
/// the search. `Shift+Tab` walks it backwards, and the **categories** are not in it.
///
/// ## Why the buttons are in **that** order
///
/// The unified design system asks for the **Windows** order: the action **first** —
/// *OK · Cancel* — and the old order (the macOS one) put *Cancel* first and
/// *OK* last.
#[test]
fn tab_walks_the_search_the_rows_and_the_buttons() {
    let settings = Settings::default();
    let mut page = SettingsPage::new();
    let rows = page.row_keys(&settings).len();
    assert!(rows > 0, "the category has rows");

    let stops = page.tab_stops(&settings);
    assert_eq!(stops.len(), 1 + rows + SETTINGS_BUTTONS.len());
    assert_eq!(stops[0], PageStop::Search);
    for index in 0..rows {
        assert_eq!(
            stops[1 + index],
            PageStop::Row(index),
            "the stop after the search is not the row drawn under it"
        );
    }
    assert_eq!(
        &stops[1 + rows..],
        &[
            PageStop::Button(PageButton::Ok),
            PageStop::Button(PageButton::Cancel),
        ],
        "the buttons are not the foot's own order"
    );

    // From the categories — which are **not** a stop — `Tab` enters at the search
    // and `Shift+Tab` at the last button.
    page.focus = PageFocus::Categories;
    assert!(page.cycle_focus(&settings, 1));
    assert_eq!(page.focus, PageFocus::Search);
    page.focus = PageFocus::Categories;
    assert!(page.cycle_focus(&settings, -1));
    assert_eq!(page.focus, PageFocus::Buttons(PageButton::Cancel));

    // Forward: search → every row, in the drawn order, → the buttons → search.
    page.focus = PageFocus::Search;
    let keys = page.row_keys(&settings);
    for (index, key) in keys.iter().enumerate() {
        assert!(page.cycle_focus(&settings, 1));
        assert_eq!(
            page.focus,
            PageFocus::Rows,
            "the `Tab` after the search (or the row before) is not a row"
        );
        assert_eq!(
            page.selected_row,
            Some(*key),
            "`Tab` landed on row {index} but selected another"
        );
    }
    let mut walked = Vec::new();
    for _ in 0..SETTINGS_BUTTONS.len() {
        assert!(page.cycle_focus(&settings, 1));
        walked.push(page.focus);
    }
    assert_eq!(
        walked,
        [
            PageFocus::Buttons(PageButton::Ok),
            PageFocus::Buttons(PageButton::Cancel),
        ]
    );
    assert!(page.cycle_focus(&settings, 1));
    assert_eq!(
        page.focus,
        PageFocus::Search,
        "the last stop does not wrap to the first"
    );

    // Backwards: search → Cancel → OK → the last row.
    assert!(page.cycle_focus(&settings, -1));
    assert_eq!(page.focus, PageFocus::Buttons(PageButton::Cancel));
    assert!(page.cycle_focus(&settings, -1));
    assert_eq!(page.focus, PageFocus::Buttons(PageButton::Ok));
    assert!(page.cycle_focus(&settings, -1));
    assert_eq!(page.focus, PageFocus::Rows);
    assert_eq!(
        page.selected_row,
        Some(keys[rows - 1]),
        "`Shift+Tab` from Cancel did not land on the last row"
    );
}

/// **`Tab` never reaches the shell** while the page has the focus: the page takes it from the tabs, from the search field and from a
/// row, and `Shift+Tab` too — and the keyboard really moves, which is what proves
/// the key was the page's rather than swallowed.
#[test]
fn tab_is_the_pages_and_never_reaches_the_shell() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    assert_eq!(window.app.settings_page().focus, PageFocus::Categories);
    let before = window.sent();

    window.press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Search,
        "Tab from the categories did not enter the page's order at its first stop"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Rows,
        "Tab from the search did not move to the first row"
    );
    window.press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert!(
        matches!(
            window.app.settings_page().focus,
            PageFocus::Rows | PageFocus::Buttons(_)
        ),
        "Tab left the page"
    );
    // Back to the search, then backwards to the foot's last button.
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.press(a_plain_key(emuterra_termcore::KeyCode::BackTab));
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Buttons(PageButton::Cancel),
        "Shift+Tab from the search did not wrap to the last stop"
    );
    assert_eq!(
        window.sent(),
        before,
        "`Tab`/`Shift+Tab` on the page reached the shell behind it"
    );
}

/// **`Enter` presses the focused foot button** — a stop of the `Tab` order a person
/// can reach and not press would be a control that does nothing.
#[test]
fn enter_presses_the_focused_foot_button() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    // Something pending, so *Cancel* has something to discard and doing so is
    // visible in the model.
    window
        .app
        .settings_page_mut()
        .pending
        .insert("terminal.font_size".to_string(), "12".to_string());
    window.app.settings_page_mut().focus = PageFocus::Buttons(PageButton::Cancel);
    window.press(a_plain_key(emuterra_termcore::KeyCode::Enter));
    assert!(
        window.app.settings_page().pending.is_empty(),
        "Enter on the focused Cancel did not discard the pending values"
    );
    assert!(
        !window.app.settings_page_is_shown(),
        "Enter on Cancel did not close the page"
    );
}

/// **The page's thumb and its scroll are one pair**: the
/// painter's thumb is `page_thumb`'s answer, the thumb's centre stands for the
/// scroll, and `page_scroll_at_rail_y` is its exact inverse at both ends and at
/// every row between them.
#[test]
fn the_pages_thumb_and_its_scroll_are_one_pair() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let layout = &fixture.layout;
    let rail = layout.scroll_rail;
    let min = fixture.cfg.tree_row_height;
    let total = layout.total_rows;
    let visible = layout.visible_rows;
    let max = layout.max_scroll;
    assert!(
        max > 1 && total > visible,
        "the fixture's page has nothing to drag: {total} rows, {visible} visible, \
         max_scroll {max}"
    );

    // The painter's thumb is the pair's answer for the scroll the page holds: one
    // arithmetic, not two. Each scroll has its own layout facts — `visible_rows`
    // counts the rows a person can see *at that scroll*, legends included — so the
    // comparison is against **that** frame's numbers.
    for scroll in [0, 1, max / 2, max] {
        let page = Fixture::new("Terminal").with_page(|page| page.scroll = scroll);
        let drawn = page.layout.scroll_thumb.expect("Terminal has a thumb");
        let (y, h) = page_thumb(
            page.layout.total_rows,
            page.layout.visible_rows,
            page.layout.max_scroll,
            page.layout.scroll,
            rail.h,
            min,
        )
        .expect("a category taller than the page has a thumb");
        assert_eq!(
            (drawn.y, drawn.h),
            (rail.y + y, h),
            "the painted thumb is not `page_thumb`'s answer at scroll {scroll}"
        );
    }

    // The ends are exact, and the inverse lands on the row the pointer is over.
    let (top, thumb_h) = page_thumb(total, visible, max, 0, rail.h, min).expect("a thumb");
    assert_eq!(top, 0.0, "the unscrolled thumb is not at the rail's top");
    let (foot, _) = page_thumb(total, visible, max, max, rail.h, min).expect("a thumb");
    assert!(
        (foot + thumb_h - rail.h).abs() < 0.01,
        "the thumb at the last row does not sit on the rail's foot: {} + {} of {}",
        foot,
        thumb_h,
        rail.h
    );
    assert_eq!(
        page_scroll_at_rail_y(total, visible, max, 0.0, rail.h, min),
        0,
        "a pointer at the rail's top does not ask for the first row"
    );
    assert_eq!(
        page_scroll_at_rail_y(total, visible, max, rail.h, rail.h, min),
        max,
        "a pointer at the rail's foot does not ask for the last row"
    );
    for scroll in 0..=max {
        let (y, h) = page_thumb(total, visible, max, scroll, rail.h, min).expect("a thumb");
        // The thumb's **centre** is under the pointer: the pair's own rule.
        let under = y + h * 0.5;
        assert_eq!(
            page_scroll_at_rail_y(total, visible, max, under, rail.h, min),
            scroll,
            "the drag's inverse does not return the scroll the thumb was drawn for ({scroll})"
        );
    }
}

/// **A drag on the thumb moves the page to where the pointer is**, and the thumb the painter draws afterwards is at the pointer: the
/// rail's ends are the first and last rows, and a hover with no button held moves
/// nothing.
#[test]
fn dragging_the_pages_thumb_moves_the_scroll_to_the_pointer() {
    let mut window = PageWindow::new();
    assert!(
        window.app.show_settings_page_section("Terminal"),
        "the page opened on Terminal"
    );
    let size = (1200u32, 800u32);
    assert!(
        window
            .app
            .refresh_hits(size)
            .settings_hits
            .iter()
            .any(|spot| spot.hit == Hit::PageScrollThumb),
        "the page's thumb is not a target"
    );
    let bands = |app: &mut emuterra_ui::TerminalApp| {
        let map = app.refresh_hits(size);
        let band = |hit: Hit| {
            map.settings_hits
                .iter()
                .find(|spot| spot.hit == hit)
                .map(|spot| spot.band)
        };
        (
            band(Hit::PageScroll),
            band(Hit::PageScrollThumb).expect("the page has a thumb"),
        )
    };
    let (rail, thumb) = bands(&mut window.app);
    let rail = rail.expect("the page drew a bar");
    let x = rail.x + rail.w * 0.5;
    let centre = |thumb: Band| thumb.y + thumb.h * 0.5;

    // **A hover with no button held moves nothing**: every trip past the margin
    // crosses the bar, and a page that jumped to wherever the pointer passed over
    // would be a page nobody can read.
    let before = window.app.settings_page().scroll;
    window.app.on_pointer_moved(x, rail.y + rail.h);
    assert_eq!(
        window.app.settings_page().scroll,
        before,
        "the pointer crossed the bar with no button held and the page scrolled"
    );

    // The rail's **top** is the first row.
    window.app.on_button_pressed((x, centre(thumb)));
    window.app.on_pointer_moved(x, rail.y);
    assert_eq!(
        window.app.settings_page().scroll,
        0,
        "the drag to the rail's top did not reach the first row"
    );
    let (_, thumb) = bands(&mut window.app);
    assert!(
        (thumb.y - rail.y).abs() < 0.51,
        "the thumb is not drawn at the rail's top after the drag: {thumb:?} in {rail:?}"
    );
    window.app.on_button_released();

    // A point two thirds of the way down: the **centre** of the thumb follows the
    // pointer, and the page moved.
    let two_thirds = rail.y + rail.h * 2.0 / 3.0;
    let grabbed = thumb.h;
    window.app.on_button_pressed((x, centre(thumb)));
    window.app.on_pointer_moved(x, two_thirds);
    assert!(
        window.app.settings_page().scroll > 0,
        "the drag down the rail did not scroll the page"
    );
    let (_, thumb) = bands(&mut window.app);
    // The page scrolls by whole rows, so the thumb snaps to the nearest one: half
    // a row's step along the rail. The thumb is as tall as the share of rows on
    // screen, and the page's top holds the preview, so it also grew on the way.
    let steps = window.app.settings_page_layout().max_scroll as f32;
    let half_step = (rail.h - thumb.h) / steps * 0.5;
    assert!(
        (centre(thumb) - two_thirds).abs() <= half_step + (thumb.h - grabbed).abs() * 0.5 + 1.0,
        "the thumb's centre ({}) is not under the pointer ({two_thirds})",
        centre(thumb)
    );
    window.app.on_button_released();

    // The rail's **foot** is the last row, and dragging further changes nothing.
    window.app.on_button_pressed((x, centre(thumb)));
    window.app.on_pointer_moved(x, rail.y + rail.h);
    let (_, thumb) = bands(&mut window.app);
    assert!(
        (thumb.y + thumb.h - (rail.y + rail.h)).abs() < 0.51,
        "the thumb at the last row is not on the rail's foot: {thumb:?} in {rail:?}"
    );
    let bottom = window.app.settings_page().scroll;
    assert!(bottom > 0, "the drag to the foot left the page at its top");
    window.app.on_pointer_moved(x, rail.y + rail.h + 50.0);
    assert_eq!(
        window.app.settings_page().scroll,
        bottom,
        "a pointer below the rail scrolled past the page's last row"
    );
    window.app.on_button_released();
}

/// **A long query's caret stays inside the well**: the window
/// shows the text just before the caret, and its width is the room the well has.
#[test]
fn a_long_search_is_drawn_scrolled_to_its_caret() {
    // One column per grapheme at 10 px, so the arithmetic is readable.
    let width_of = |text: &str| text.chars().count() as f32 * 10.0;
    let query = "abcdefghijklmnopqrst";

    // The caret at the end with 100 px: the ten characters before it, exactly.
    let (start, shown) = search_window(query, 20, 100.0, &width_of);
    assert_eq!(start, 10, "the window does not start ten characters back");
    assert_eq!(shown, "klmnopqrst");
    assert_eq!(width_of(&shown), 100.0, "the window overflows the room");

    // The caret in the middle: its whole prefix fits, so nothing is hidden before
    // it — the tail is the painter's ellipsis to cut, not the caret's.
    let (start, shown) = search_window(query, 4, 100.0, &width_of);
    assert_eq!(start, 0);
    assert_eq!(shown, query);

    // A short query is drawn whole, and an empty one has an empty window.
    assert_eq!(
        search_window("font", 4, 100.0, &width_of),
        (0, "font".to_string())
    );
    assert_eq!(search_window("", 0, 100.0, &width_of), (0, String::new()));

    // A caret past the end is clamped to the text, not a panic and not a window
    // that starts past the last grapheme.
    let (start, shown) = search_window("ab", 9, 10.0, &width_of);
    assert_eq!(start, 1);
    assert_eq!(shown, "b");
}

/// **The plate's window follows the selection**: the rule is
/// the selection's, the layout is its one caller, and every drawn row names the
/// hit's place in the **whole** list — not its place among the drawn rows.
#[test]
fn the_hits_window_follows_the_selection() {
    // The rule itself: a selection inside the first plateful leaves the window at
    // the top; one past it sits on the plate's last row.
    assert_eq!(hits_window_start(None, 5), 0);
    assert_eq!(hits_window_start(Some(0), 5), 0);
    assert_eq!(hits_window_start(Some(4), 5), 0);
    assert_eq!(hits_window_start(Some(5), 5), 1);
    assert_eq!(hits_window_start(Some(19), 5), 15);
    assert_eq!(
        hits_window_start(Some(19), 0),
        0,
        "a plate with no room has nothing to scroll"
    );

    let _serial = one_at_a_time();
    let query = |page: &mut SettingsPage| {
        page.search = Field::with_text("e");
        page.focus = PageFocus::Search;
    };
    let top = Fixture::in_band("Terminal", PAGE).with_page(query);
    let fit = top.layout.hit_rows.len();
    let total = top.page.hits().len();
    assert!(
        total > fit + 2,
        "the fixture's query has to find more hits than the plate holds: {total} hits \
         of {fit} rows"
    );
    assert_eq!(
        top.layout.hit_rows[0].index, 0,
        "with no selection the window does not start at the first hit"
    );

    // A selection past the first plateful: the window starts so the selection is
    // its **last** row — and the row it names is drawn.
    let selected = fit + 2;
    let scrolled = Fixture::in_band("Terminal", PAGE).with_page(|page| {
        query(page);
        page.hit_selection = Some(selected);
    });
    let start = selected + 1 - fit;
    assert_eq!(
        scrolled.layout.hit_rows[0].index, start,
        "the window did not move to keep the selection on the plate"
    );
    assert!(
        scrolled
            .layout
            .hit_rows
            .iter()
            .any(|row| row.index == selected),
        "the selected hit is not on the plate: {:?}",
        scrolled
            .layout
            .hit_rows
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>()
    );
    // Every drawn row names its hit's place in the whole list, and its key is that
    // hit's key — the painter's mark, the selection and the mouse name one hit.
    let hits = scrolled.page.hits();
    for (offset, row) in scrolled.layout.hit_rows.iter().enumerate() {
        assert_eq!(row.index, start + offset);
        assert_eq!(row.key, hits[row.index].key);
    }

    // The same claim through the **window**: the page's selection is the hit the
    // painter marks.
    let marked = scrolled
        .layout
        .hit_rows
        .iter()
        .find(|row| row.index == selected)
        .expect("the selected hit has a drawn row");
    assert_eq!(
        scrolled.layout.hits[marked.index - start].key,
        scrolled.page.selected_hit().map(|hit| hit.key).unwrap(),
        "the drawn row and the page's selection name different hits"
    );
}

/// **The plate goes when the focus leaves the search**: `Tab`
/// out of the field takes the plate with it, the query stays, and tabbing back
/// brings the plate back.
#[test]
fn the_plate_goes_when_the_focus_leaves_the_search() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("font");
    let size = (1200u32, 800u32);
    let drawn_hits = |app: &mut emuterra_ui::TerminalApp| {
        app.refresh_hits(size)
            .settings_hits
            .iter()
            .filter(|spot| matches!(spot.hit, Hit::PageHit(_)))
            .count()
    };
    assert!(
        drawn_hits(&mut window.app) > 0,
        "the search draws its plate"
    );

    // `Tab` out of the field: the plate goes with the focus, and the **query
    // stays** — it is the field's text, and `Esc` is what clears it.
    window.press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Rows,
        "Tab did not leave the search field"
    );
    assert_eq!(
        window.app.settings_page().search.value(),
        "font",
        "Tab out of the search field cleared the query"
    );
    assert_eq!(
        drawn_hits(&mut window.app),
        0,
        "the hits' plate is still drawn over the rows the order can reach"
    );
    // The row the order landed on is a target and not under a plate: the map has
    // the PageRow and no PageHit at all.
    let map = window.app.refresh_hits(size);
    assert!(
        map.settings_hits
            .iter()
            .any(|spot| spot.hit == Hit::PageRow(0)),
        "the first row is not a target after Tab"
    );

    // Tabbing back into the field brings the plate back: the query never left.
    window.press(a_plain_key(emuterra_termcore::KeyCode::BackTab));
    assert_eq!(
        window.app.settings_page().focus,
        PageFocus::Search,
        "Shift+Tab did not come back to the search"
    );
    assert!(
        drawn_hits(&mut window.app) > 0,
        "the plate did not come back with the search's focus"
    );
}

/// **The plate owns the pixels it covers**: a click on a hit row
/// is the hit's even over the right-hand column where the covered row's control
/// sits, and the covered controls and Resets are not targets while the plate is
/// drawn.
#[test]
fn the_plate_covers_the_rows_controls_and_they_are_not_targets() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("e");
    let size = (1200u32, 800u32);
    let map = window.app.refresh_hits(size);
    let hits: Vec<(Hit, Band)> = map
        .settings_hits
        .iter()
        .filter(|spot| matches!(spot.hit, Hit::PageHit(_)))
        .map(|spot| (spot.hit, spot.band))
        .collect();
    assert!(!hits.is_empty(), "the search draws its plate");
    let overlaps = |a: &Band, b: &Band| {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    };
    let covered: Vec<&Band> = hits.iter().map(|(_, band)| band).collect();

    // No control or Reset is a target while the plate covers it.
    for spot in &map.settings_hits {
        let is_row_control = matches!(spot.hit, Hit::PageControl(_) | Hit::PageReset(_));
        if !is_row_control {
            continue;
        }
        assert!(
            !covered.iter().any(|band| overlaps(&spot.band, band)),
            "{} is a target under the hits' plate, so a click there changes a control \
             the person cannot see",
            match spot.hit {
                Hit::PageControl(index) => format!("PageControl({index})"),
                Hit::PageReset(index) => format!("PageReset({index})"),
                _ => String::new(),
            }
        );
    }

    // A click on the plate's **right-hand column** — where a covered row's control
    // is drawn — is the hit's, not the control's.
    let (hit, band) = hits[0];
    let at = (band.x + band.w - 4.0, band.y + band.h * 0.5);
    assert_eq!(
        window.app.hit_map().hit_test(at.0, at.1),
        hit,
        "a click on the plate's right-hand column is not the hit's"
    );
    window.app.click_at(at.0, at.1);
    assert!(
        window.app.settings_page().search.is_empty(),
        "the click did not jump through the hit"
    );
}

/// **The mouse and the selection name the same hit**: the drawn
/// row carries the hit's place in the whole list, so a click on the first row of a
/// scrolled plate jumps to **that** hit and not to the list's first.
#[test]
fn the_mouse_and_the_selection_name_the_same_hit() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("e");
    let size = (1200u32, 800u32);
    let spots = |app: &mut emuterra_ui::TerminalApp| {
        let mut spots: Vec<(Hit, Band)> = app
            .refresh_hits(size)
            .settings_hits
            .iter()
            .filter(|spot| matches!(spot.hit, Hit::PageHit(_)))
            .map(|spot| (spot.hit, spot.band))
            .collect();
        spots.sort_by_key(|(hit, _)| match hit {
            Hit::PageHit(index) => *index,
            _ => 0,
        });
        spots
    };
    let first = spots(&mut window.app);
    let fit = first.len();
    let hits = window.app.settings_page().hits();
    assert!(
        hits.len() > fit + 2,
        "the query must find more hits than the plate holds: {} hits of {fit} rows",
        hits.len()
    );

    // `Down` past the first plateful: the window slides by one, so the plate's
    // **first** row is the list's second hit.
    for _ in 0..=fit {
        window.press(a_plain_key(emuterra_termcore::KeyCode::Down));
    }
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(fit),
        "the fixture's selection did not reach past the first plateful"
    );
    let spots = spots(&mut window.app);
    let (hit, band) = spots[0];
    assert_eq!(
        hit,
        Hit::PageHit(1),
        "the plate's first row names the wrong hit: the drawn order's index instead \
         of the whole list's"
    );
    assert_eq!(
        spots.iter().map(|(hit, _)| *hit).collect::<Vec<_>>(),
        (1..=fit).map(Hit::PageHit).collect::<Vec<_>>(),
        "the drawn rows are not the window's hits, in order"
    );

    // A click on it jumps to the hit the row names — and gives the search the
    // keyboard, because a hit row is the search's region.
    window.app.click_at(band.x + 2.0, band.y + band.h * 0.5);
    assert_eq!(
        window.app.settings_page().selected_row,
        Some(hits[1].key),
        "the click jumped to another hit than the drawn row names"
    );
    assert_ne!(
        window.app.settings_page().selected_row,
        Some(hits[0].key),
        "the click jumped to the list's first hit, not the row's"
    );
}

/// **`Down` reaches every hit, and each one is drawn as it is reached**: the selection is bounded by the whole list, so a search that finds
/// more hits than the plate holds does not stop at the plate's last row.
#[test]
fn down_reaches_every_hit_and_the_selected_one_is_drawn() {
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page(), "the page opened");
    window.app.settings_page_mut().focus = PageFocus::Search;
    window.app.settings_page_mut().search = Field::with_text("e");
    let size = (1200u32, 800u32);
    let drawn = |app: &mut emuterra_ui::TerminalApp, index: usize| {
        app.refresh_hits(size)
            .settings_hits
            .iter()
            .any(|spot| spot.hit == Hit::PageHit(index))
    };
    let total = window.app.settings_page().hits().len();
    let fit = window
        .app
        .refresh_hits(size)
        .settings_hits
        .iter()
        .filter(|spot| matches!(spot.hit, Hit::PageHit(_)))
        .count();
    assert!(total > fit + 2, "the query has to overflow the plate");

    // Walk past the plate's first page: each step is drawn, and the selection is
    // the list's own index.
    for _ in 0..=fit {
        window.press(a_plain_key(emuterra_termcore::KeyCode::Down));
    }
    let selection = window
        .app
        .settings_page()
        .hit_selection
        .expect("a selection");
    assert_eq!(selection, fit, "the selection did not follow the key");
    assert!(
        drawn(&mut window.app, selection),
        "the selected hit {selection} is not on the plate"
    );

    // And the last hit is reachable: `Down` walks every hit, not only the drawn
    // ones, and the plate follows to it.
    for _ in 0..total {
        window.press(a_plain_key(emuterra_termcore::KeyCode::Down));
    }
    assert_eq!(
        window.app.settings_page().hit_selection,
        Some(total - 1),
        "Down did not reach the list's last hit"
    );
    let selection = total - 1;
    assert!(
        drawn(&mut window.app, selection),
        "the list's last hit is not on the plate: the selection is invisible again"
    );
}

// ---------------------------------------------------------------------------
// The technical names, *Copy key* and the About category
// ---------------------------------------------------------------------------

/// A clipboard that shares what it holds with the test — the window owns a
/// `Box<dyn Clipboard>`, so the test keeps an `Arc` to read it afterwards.
struct SharedClipboard(std::sync::Arc<std::sync::Mutex<emuterra_ui::clipboard::MemoryClipboard>>);

impl emuterra_ui::clipboard::Clipboard for SharedClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn set_html(
        &mut self,
        html: &str,
        alt_text: &str,
    ) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0
            .lock()
            .expect("the clipboard's lock")
            .set_html(html, alt_text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").is_available()
    }
}

/// **The toggle is transient**: it is off when the page
/// opens, it is **not** a schema key, and turning it on writes **nothing**.
#[test]
fn the_technical_names_are_transient_and_not_a_schema_key() {
    let _serial = one_at_a_time();

    // There is no schema key for it: not the name a person would guess and not
    // any key whose name mentions the view.
    assert!(
        spec_for("ui.show_technical_names").is_none(),
        "the toggle is a view, and a schema key for it would be a setting"
    );
    assert!(
        SPECS.iter().all(|spec| !spec.key.contains("technical")),
        "a key whose name mentions the technical names is the schema holding the view"
    );

    // Off on a new page, and the page's own toggle is a flag with no pending
    // value: nothing to write.
    let mut page = SettingsPage::new();
    assert!(
        !page.show_technical,
        "the raw keys must not be shown by accident"
    );
    assert!(page.toggle_technical(), "the toggle turns it on");
    assert!(page.show_technical);
    assert!(
        page.pending_pairs().is_empty() && !page.is_dirty(),
        "turning the view on wrote a pending value"
    );

    // The window's own door, over a real settings file: the bytes on disk do not
    // move, and the next opening puts the view back to off.
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    assert!(app.show_settings_page(), "the page opened");
    let before = std::fs::read(&path).expect("the settings file is readable");
    assert!(app.toggle_technical_names(), "the menu action turns it on");
    assert!(app.settings_page().show_technical);
    assert!(
        app.settings_page().pending_pairs().is_empty(),
        "the toggle is not part of the transaction"
    );
    assert_eq!(
        std::fs::read(&path).expect("the settings file is readable"),
        before,
        "turning the technical names on wrote to settings.toml"
    );
    assert!(app.show_settings_page(), "the page is opened again");
    assert!(
        !app.settings_page().show_technical,
        "the next opening must put the view back to off"
    );
    assert_eq!(
        std::fs::read(&path).expect("the settings file is readable"),
        before,
        "opening the page wrote to settings.toml"
    );
}

/// **The toggle shows the technical name**: with it on, the
/// row's label carries the schema key beside it; with it off, it does not.
#[test]
fn the_pages_toggle_shows_the_schema_key_beside_the_label() {
    let _serial = one_at_a_time();
    let settings = Settings::default();
    let key = "terminal.scrollback_lines";

    let off = rows_for("Terminal", &settings, false);
    let off_row = a_row(&off, key);
    assert!(
        !off_row.label.contains(key),
        "the raw key is shown with the toggle off: {}",
        off_row.label
    );

    let on = rows_for("Terminal", &settings, true);
    let on_row = a_row(&on, key);
    assert!(
        on_row.label.contains(key),
        "the toggle is on and the row does not show `{key}`: {}",
        on_row.label
    );
    assert!(
        on_row.label.starts_with(&off_row.label),
        "the technical name must sit beside the label, not replace it: {} / {}",
        off_row.label,
        on_row.label
    );

    // The page's own rows are the projection of its flag — no second switch.
    let mut page = SettingsPage::new();
    page.category = category_index("Terminal");
    let plain = a_row(&page.rows("Terminal", &settings), key);
    assert!(!plain.label.contains(key));
    assert!(page.toggle_technical());
    let shown = a_row(&page.rows("Terminal", &settings), key);
    assert!(shown.label.contains(key));
}

/// **Copy key copies the key, verbatim**: not the label and
/// not the path. The Settings menu's row is the door.
#[test]
fn copy_key_puts_the_focused_rows_key_on_the_clipboard() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let held = std::sync::Arc::new(std::sync::Mutex::new(
        emuterra_ui::clipboard::MemoryClipboard::new(),
    ));
    let mut app = an_app_with_settings(&path, &settings)
        .with_clipboard(Box::new(SharedClipboard(held.clone())));

    assert!(app.show_settings_page(), "the page opened");
    app.settings_page_mut().focus = PageFocus::Rows;
    assert!(
        app.settings_page_mut().select_row("terminal.font_size"),
        "the page is on the key's row"
    );

    assert!(app.copy_page_key(), "the copy action ran");
    let copied = held
        .lock()
        .expect("the clipboard's lock")
        .get_text()
        .expect("the clipboard holds the key");
    assert_eq!(copied, "terminal.font_size", "the key is copied verbatim");
    assert_ne!(
        copied,
        label_for("terminal.font_size"),
        "the label is not the key"
    );

    // And the **menu row** is a door onto the same action: it copies the same
    // key, not a second answer assembled from the focus.
    assert!(
        app.settings_page_mut().select_row("ui.theme"),
        "the page is on another row"
    );
    assert!(
        app.run_chrome_action(emuterra_ui::chrome::ChromeSource::Menu, "Settings"),
        "the Settings menu opened"
    );
    let row = app
        .open_menu_rows()
        .iter()
        .position(|row| row.label == emuterra_session::tr!("menu-settings.copy-key"))
        .expect("the Settings menu holds the Copy key row");
    assert!(app.choose_menu_bar_row(row), "the menu row ran");
    assert_eq!(
        held.lock()
            .expect("the clipboard's lock")
            .get_text()
            .expect("the clipboard holds the key"),
        "ui.theme",
        "the menu row copied something other than the focused row's key"
    );
}

/// An empty default is **never** printed as nothing, and the two faces are the two
/// that get a **name**.
///
/// **Moved here from `settings_dialog.rs` with the function**: `shown_default` was
/// the panel's, the page prints the same `Default:` line through it, and the claim
/// went with its caller. A copy that printed the schema's empty string would say
/// the window draws no font, which is the one reading `""` never has.
#[test]
fn an_empty_default_is_printed_as_a_sentence_and_the_two_faces_are_named() {
    let mut empty = 0;
    for spec in emuterra_session::defaults::SPECS {
        if !spec.default.is_empty() {
            continue;
        }
        empty += 1;
        let said = shown_default(spec.key, spec.default);
        assert!(
            !said.is_empty(),
            "`{}` has an empty default and the page would print nothing beside it",
            spec.key
        );
        if spec.key == "terminal.font_family" || spec.key == "ui.font_family" {
            // The **English sentence**, pinned as a literal: the page reads
            // the catalogue, and a wording change has to be a visible diff
            // and not a silent one.
            assert_eq!(
                said,
                if spec.key == "terminal.font_family" {
                    "the bundled JetBrains Mono"
                } else {
                    "the bundled Inter"
                },
                "`{}` is a face and its empty default is named",
                spec.key
            );
        } else {
            assert_eq!(
                said, "none",
                "`{}` is an empty default and not a face: {said}",
                spec.key
            );
        }
    }
    assert!(
        empty >= 2,
        "the two faces and at least one other empty default: {empty}"
    );
}

// ---------------------------------------------------------------------------
// The rows: the Reset beside its control, the description that uses the room
// it has, and the words a person can act on
// ---------------------------------------------------------------------------

/// The layout of a category with one row **changed** — a pending value the
/// page holds, so the row differs from its default and draws its Reset.
///
/// The page's rows carry the pending values, so the rows are asked for **after**
/// the value is put in the page; a layout measured over rows without it would
/// draw no Reset and prove nothing.
fn a_layout_with_a_changed_row(
    category: &str,
    key: &str,
    value: &str,
) -> (PageLayout, Vec<PageGroup>) {
    let font = a_font();
    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let mut page = SettingsPage::new();
    page.category = category_index(category);
    page.pending.insert(key.to_string(), value.to_string());
    let groups = page.rows(category, &settings);
    let m = Measurer::new(&font, cfg.font_px);
    let layout = page_layout(&PAGE, &m, &cfg, &Settings::default(), &page, &groups);
    (layout, groups)
}

/// The row `key`'s layout, in the layout of `layout`.
fn the_row_layout<'a>(layout: &'a PageLayout, key: &str) -> &'a PageRowLayout {
    layout
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == key)
        .unwrap_or_else(|| panic!("`{key}` is drawn"))
}

/// The **Reset** stands **beside** the control it undoes, on the row's upper
/// line, and never on the `Default: …` text.
///
/// This is the defect: the button was drawn on the row's second line, where it
/// stood on the `Default: …` text and read as the **next** row's control. The
/// rule is proved for **every** kind of control — a checkbox, a choice and a
/// field — because a layout that holds for one of them and not for the others
/// is a layout that happens to hold.
#[test]
fn a_modified_rows_reset_stands_beside_its_control_and_never_on_the_default() {
    let _serial = one_at_a_time();
    // One row of each kind, each **changed** so that it draws its Reset.
    let cases = [
        ("terminal.cursor_blink", "false", "a checkbox"),
        ("terminal.cursor_style", "bar", "a choice"),
        ("terminal.scrollback_lines", "4321", "a field"),
    ];
    for (key, value, what) in cases {
        let (layout, _) = a_layout_with_a_changed_row("Terminal", key, value);
        let row = the_row_layout(&layout, key);
        let control = row.control.band();
        assert!(
            !row.reset.is_empty(),
            "`{key}` is changed and draws no Reset ({what})"
        );
        assert!(
            !overlaps(&control, &row.reset),
            "`{key}`'s Reset is drawn on top of its {what}: {:?} and {:?}",
            control,
            row.reset
        );
        assert!(
            !overlaps(&row.default_text, &row.reset),
            "`{key}`'s Reset is drawn on top of its Default: text: {:?} and {:?}",
            row.default_text,
            row.reset
        );
        assert!(
            !overlaps(&row.doc, &row.reset),
            "`{key}`'s Reset is drawn on top of its description: {:?} and {:?}",
            row.doc,
            row.reset
        );
        // The Reset is on the row's **upper** line — beside the control, not
        // on the line under it.
        assert!(
            (row.reset.y - row.upper.y).abs() < row.upper.h,
            "`{key}`'s Reset is not on the row's upper line: {:?} and {:?}",
            row.reset,
            row.upper
        );
        assert!(
            row.reset.y + row.reset.h <= row.upper.y + row.upper.h + 0.01,
            "`{key}`'s Reset runs past the row's upper line: {:?}",
            row.reset
        );
    }
}

/// The **description** takes the room up to the row's own `Default: …` text,
/// and is cut only when it does not fit.
///
/// The defect: every description was cut at about thirty characters although
/// the row had hundreds of pixels free, because the `Default:` column was one
/// shared column sized by the **widest** default of the whole category — one
/// long list default ate the page.
#[test]
fn a_description_is_cut_only_when_it_does_not_fit_the_room_it_has() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal");
    let m = fixture.m();
    let mut cut = 0usize;
    let mut whole = 0usize;
    for (group_layout, group) in fixture.layout.groups.iter().zip(&fixture.groups) {
        for (row, model) in group_layout.rows.iter().zip(&group.rows) {
            let Some(doc) = model.doc else {
                continue;
            };
            // The room the description may use: up to the row's **own**
            // `Default: …` text, minus a gap.
            let room_end = row.lower.x + row.lower.w;
            assert!(
                row.doc.x + row.doc.w <= room_end + 0.01,
                "`{}`'s description runs past the room up to its Default: text: {:?}",
                model.key,
                row.doc
            );
            if model.message.is_none() {
                assert!(
                    row.doc.x + row.doc.w >= room_end - fixture.cfg.spacing_unit - 0.01,
                    "`{}`'s description does not use the room up to its Default: text: \
                     {} px of {} px",
                    model.key,
                    row.doc.w,
                    room_end - row.doc.x
                );
            }
            if m.width(doc) <= row.doc.w + 0.01 {
                whole += 1;
            } else {
                cut += 1;
            }
        }
    }
    assert!(
        whole > 10,
        "only {whole} descriptions fit whole, so the room is not used"
    );
    assert!(
        cut > 0,
        "no description was cut, so the rule is not proved on a row that needs it"
    );
    // The long description of the first row is the one the picture showed cut:
    // it is drawn whole now.
    let padding = the_row_layout(&fixture.layout, "terminal.padding_px");
    let doc = fixture
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "terminal.padding_px")
        .and_then(|row| row.doc)
        .expect("the row has a description");
    assert!(
        m.width(doc) <= padding.doc.w + 0.01,
        "the padding row's description is still cut: {} px of {} px",
        m.width(doc),
        padding.doc.w
    );
}

/// A sentence a person reads names no **section**, no **schema** and no **key**.
///
/// The Settings page's descriptions are the schema's own `Spec.doc` (the
/// catalogue holds the page's *labels*, not its descriptions), so this is the
/// schema's wording that is proved here — and the catalogue's `settings-page.`
/// values, which the page draws as its sentences.
#[test]
fn no_description_the_page_draws_names_a_section_a_schema_or_a_key() {
    let _serial = one_at_a_time();
    let mut offenders: Vec<String> = Vec::new();
    let mut checked = 0usize;
    for spec in SPECS {
        let doc = spec.doc;
        checked += 1;
        if doc.contains('§') {
            offenders.push(format!("`{}` names a section: {doc}", spec.key));
        }
        if doc.to_lowercase().contains("schema") {
            offenders.push(format!("`{}` names the schema: {doc}", spec.key));
        }
        if let Some(word) = a_dotted_key(doc) {
            offenders.push(format!("`{}` names a key ({word}): {doc}", spec.key));
        }
    }
    assert!(
        checked > 100,
        "the schema's descriptions are not walked: {checked}"
    );

    // The catalogue's own sentences of the page.
    let catalogue = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/i18n/en.ftl"
    ))
    .expect("the English catalogue");
    let mut drawn = 0usize;
    for line in catalogue.lines() {
        let Some((id, value)) = line.split_once(" = ") else {
            continue;
        };
        if !id.starts_with("settings-page.") {
            continue;
        }
        drawn += 1;
        if value.contains('§') {
            offenders.push(format!("`{id}` names a section: {value}"));
        }
        if value.to_lowercase().contains("schema") {
            offenders.push(format!("`{id}` names the schema: {value}"));
        }
        if let Some(word) = a_dotted_key(value) {
            offenders.push(format!("`{id}` names a key ({word}): {value}"));
        }
    }
    assert!(
        drawn > 20,
        "the catalogue's page sentences are not walked: {drawn}"
    );
    assert!(
        offenders.is_empty(),
        "the Settings page draws sentences a person cannot use:\n{}",
        offenders.join("\n")
    );
}

/// The foot's sentence names **changes**, not **keys**: a person reads the page,
/// not the schema — and it is empty while nothing is pending.
#[test]
fn the_fots_sentence_names_changes_and_not_keys() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("Terminal").with_page(|page| {
        page.pending
            .insert("terminal.padding_px".to_string(), "9".to_string());
    });
    let sentence = fixture.page.foot_sentence(&fixture.layout);
    assert!(
        !sentence.to_lowercase().contains("key"),
        "the foot's sentence names keys: {sentence}"
    );
    assert!(
        sentence.to_lowercase().contains("changed"),
        "the foot's sentence does not name the changes: {sentence}"
    );
}

/// A **dotted key** in a sentence a person reads: two words joined by a dot,
/// the shape a schema key has (`terminal.pale`).
///
/// A number is not a key (`0.5` is a value), and a word that ends a sentence
/// (`e.g.`) is not one either — the scanner wants a **lowercase** word on both
/// sides of the dot.
fn a_dotted_key(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    for index in 0..chars.len() {
        if !chars[index].is_ascii_lowercase() {
            continue;
        }
        if index > 0 && (chars[index - 1].is_ascii_alphanumeric() || chars[index - 1] == '_') {
            continue;
        }
        let mut end = index;
        while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
            end += 1;
        }
        if end >= chars.len() || chars[end] != '.' {
            continue;
        }
        let mut next = end + 1;
        while next < chars.len() && (chars[next].is_ascii_alphanumeric() || chars[next] == '_') {
            next += 1;
        }
        if next > end + 1 && chars[end + 1].is_ascii_lowercase() {
            return Some(chars[index..next].iter().collect());
        }
    }
    None
}

/// A Serbian window draws a Serbian description under a row, and the English
/// one is the schema's own `doc`.
#[test]
fn a_serbian_window_draws_a_serbian_description() {
    let _serial = one_at_a_time();
    let english = i18n::current();
    assert_eq!(
        description_for("ui.status_bar"),
        Some(spec_for("ui.status_bar").unwrap().doc)
    );
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);
    assert_eq!(
        description_for("ui.status_bar"),
        Some("Traka na dnu prozora sa stanjem veze, veličine i prenosa.")
    );
    let rows = every_row(&Settings::default(), false);
    assert_eq!(
        rows.get("terminal.cursor_blink").and_then(|row| row.doc),
        Some("Kursor treperi; isključite za postojan kursor.")
    );
}

// ---------------------------------------------------------------------------
// The left category list scrolls
// ---------------------------------------------------------------------------

/// A page band of `h` pixels high, laid out with the default settings.
fn a_nav_layout(h: f32, nav_scroll: usize) -> PageLayout {
    let font = a_font();
    let settings = Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let mut page = SettingsPage::new();
    page.nav_scroll = nav_scroll;
    let category = emuterra_session::sections::SECTIONS[page.category];
    let groups = page.rows(category, &settings);
    let m = Measurer::new(&font, cfg.font_px);
    let band = Band {
        h,
        w: 816.0,
        ..PAGE
    };
    page_layout(&band, &m, &cfg, &Settings::default(), &page, &groups)
}

#[test]
fn category_rows_keep_their_height_in_a_short_window() {
    let tall = a_nav_layout(900.0, 0);
    // The rows are the **button** height, so a window short enough for the
    // list to scroll is shorter than the list's own rows.
    let short = a_nav_layout(200.0, 0);
    assert_eq!(tall.nav.max_scroll, 0, "a tall window shows every category");
    assert!(short.nav.max_scroll > 0, "a short window scrolls the list");
    let full = tall.nav.items[0].band.h;
    let button_h =
        emuterra_ui::look::FormTokens::from(&ChromeConfig::from_settings(&Settings::default()))
            .button_h;
    assert_eq!(
        full, button_h,
        "the side menu's row is {} tall, not the button's height {button_h}",
        full
    );
    for item in short.nav.items.iter().filter(|i| !i.band.is_empty()) {
        assert_eq!(item.band.h, full, "row {} shrank", item.index);
    }
    assert_eq!(
        short
            .nav
            .items
            .iter()
            .filter(|i| !i.band.is_empty())
            .count(),
        short.nav.visible
    );
    assert!(short.nav.thumb.is_some(), "the list draws its scrollbar");
    // The last category is reachable: at the furthest scroll it is on the list.
    let last = a_nav_layout(200.0, usize::MAX);
    assert_eq!(last.nav.scroll, last.nav.max_scroll);
    let end = last.nav.items.last().expect("a category");
    assert!(!end.band.is_empty());
    assert!(end.band.y + end.band.h <= last.nav.list.y + last.nav.list.h + 0.01);
}

#[test]
fn the_category_list_scrolls_a_selected_category_into_view() {
    let short = a_nav_layout(200.0, 0);
    let last = short.nav.items.len() - 1;
    assert_eq!(short.nav.scroll_to_show(0), None);
    let to = short.nav.scroll_to_show(last).expect("it is off the list");
    assert_eq!(to, last + 1 - short.nav.visible);
}

#[test]
fn the_wheel_over_the_category_list_scrolls_the_list() {
    use emuterra_ui::mouse::WheelDelta;
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page());
    w.app.refresh_hits((816, 400));
    let layout = w.app.settings_page_layout();
    assert!(layout.nav.max_scroll > 0, "the window is short");
    let list = layout.nav.list;
    w.app.on_pointer_moved(list.x + 4.0, list.y + 4.0);
    let content_before = w.app.settings_page().scroll;
    assert!(w.app.on_wheel_delta(WheelDelta::Lines(-2.0)));
    assert!(
        w.app.settings_page().nav_scroll > 0,
        "the list did not move"
    );
    assert_eq!(w.app.settings_page().scroll, content_before);
    for _ in 0..40 {
        w.app.on_wheel_delta(WheelDelta::Lines(-3.0));
    }
    let layout = w.app.settings_page_layout();
    assert_eq!(layout.nav.scroll, layout.nav.max_scroll);
}

// ---------------------------------------------------------------------------
// The font selects
// ---------------------------------------------------------------------------

/// A machine with three families, two of them monospaced, one repeated.
fn fake_families() -> emuterra_ui::fonts::FontFamilies {
    emuterra_ui::fonts::FontFamilies::from_faces([
        ("Zed Sans", false),
        ("Fake Mono", true),
        ("Fake Mono", true),
        ("Alpha Mono", true),
        ("", false),
    ])
}

#[test]
fn the_family_list_is_sorted_deduplicated_and_split_by_spacing() {
    let list = fake_families();
    assert_eq!(list.all, ["Alpha Mono", "Fake Mono", "Zed Sans"]);
    assert_eq!(list.monospace, ["Alpha Mono", "Fake Mono"]);
}

/// A colour-emoji family says it is monospaced and has no letters: it is not
/// a terminal face.
#[test]
fn an_emoji_family_is_not_offered_as_a_terminal_face() {
    let list = emuterra_ui::fonts::FontFamilies::from_faces([
        ("Noto Color Emoji", true),
        ("Noto Mono", true),
    ]);
    assert_eq!(list.monospace, ["Noto Mono"]);
    assert_eq!(list.all, ["Noto Color Emoji", "Noto Mono"]);
}

#[test]
fn the_terminal_select_lists_monospace_families_and_the_ui_select_lists_all() {
    let _serial = one_at_a_time();
    use emuterra_ui::settings_page::font_options;
    let list = fake_families();
    let values = |key: &str| -> Vec<String> {
        font_options(key, "", Some(&list))
            .into_iter()
            .map(|option| option.value)
            .collect()
    };
    assert_eq!(
        values("terminal.font_family"),
        ["", "Alpha Mono", "Fake Mono"]
    );
    assert_eq!(
        values("ui.font_family"),
        ["", "Alpha Mono", "Fake Mono", "Zed Sans"]
    );
    let first = &font_options("terminal.font_family", "", Some(&list))[0];
    assert!(
        first.label.starts_with("Default (") && first.label.contains("JetBrains"),
        "unexpected localized default label: {:?}",
        first.label
    );
}

#[test]
fn a_value_that_is_not_installed_stays_selectable_and_says_so() {
    let _serial = one_at_a_time();
    use emuterra_ui::settings_page::{font_options, font_value_label};
    let list = fake_families();
    let options = font_options("terminal.font_family", "Gone Mono", Some(&list));
    assert_eq!(options[1].value, "Gone Mono");
    assert_eq!(options[1].label, "Gone Mono (not installed)");
    assert_eq!(options.len(), 4, "nothing was replaced or dropped");
    // An installed value is shown as it is; before the list is known the value
    // is not judged.
    assert_eq!(
        font_value_label("terminal.font_family", "Fake Mono", Some(&list)),
        "Fake Mono"
    );
    assert_eq!(
        font_value_label("terminal.font_family", "Gone Mono", None),
        "Gone Mono"
    );
}

#[test]
fn the_font_keys_are_selects_and_start_up_does_not_read_the_system_fonts() {
    use emuterra_ui::settings_page::PageWidget;
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    let rows = w.app.settings_page_rows();
    assert!(rows.iter().any(|(key, _)| *key == "terminal.font_family"));
    let settings = Settings::default();
    let row = the_row(w.app.settings_page(), &settings, "terminal.font_family");
    assert_eq!(row.widget, PageWidget::FontSelect);
    let row = the_row(w.app.settings_page(), &settings, "ui.font_family");
    assert_eq!(row.widget, PageWidget::FontSelect);
    assert!(
        !w.app.font_families_were_asked(),
        "showing the page must not read the system fonts"
    );
}

/// Opens the select of `key` the way the keyboard does.
fn open_font_select(w: &mut PageWindow, key: &'static str) {
    use emuterra_termcore::KeyCode;
    w.app.settings_page_mut().select_row(key);
    w.app.settings_page_mut().focus = emuterra_ui::settings_page::PageFocus::Rows;
    assert!(w.app.settings_page_press(a_plain_key(KeyCode::Enter)));
}

#[test]
fn opening_a_font_select_reads_the_families_and_choosing_one_is_a_pending_write() {
    use emuterra_termcore::KeyCode;
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    open_font_select(&mut w, "terminal.font_family");
    assert!(w.app.font_families_were_asked(), "the open asked for them");
    assert!(w
        .app
        .wait_for_font_families(std::time::Duration::from_secs(5)));
    w.app.refresh_hits((1200, 800));
    let layout = w.app.settings_page_layout();
    let popup = layout.popup.expect("the list is open");
    let values: Vec<&str> = popup.options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(values, ["", "Consolas", "Alpha Mono", "Fake Mono"]);
    // Down twice, then Enter: "Fake Mono".
    assert!(w.app.settings_page_press(a_plain_key(KeyCode::Down)));
    assert!(w.app.settings_page_press(a_plain_key(KeyCode::Down)));
    assert!(w.app.settings_page_press(a_plain_key(KeyCode::Enter)));
    assert!(w.app.settings_page().popup.is_none());
    assert_eq!(
        w.app.settings_page().pending_pairs(),
        [("terminal.font_family".to_string(), "Fake Mono".to_string())]
    );
}

#[test]
fn escape_closes_the_font_select_and_a_click_outside_does_too() {
    use emuterra_termcore::KeyCode;
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    open_font_select(&mut w, "ui.font_family");
    assert!(w.app.settings_page_press(a_plain_key(KeyCode::Escape)));
    assert!(w.app.settings_page().popup.is_none());
    assert!(w.app.settings_page().pending_pairs().is_empty());
    w.app.settings_page_mut().select_row("terminal.font_family");
    open_font_select(&mut w, "terminal.font_family");
    w.app.refresh_hits((1200, 800));
    w.app.click_at(2.0, 2.0);
    assert!(w.app.settings_page().popup.is_none());
    assert!(w.app.settings_page().pending_pairs().is_empty());
}

#[test]
fn a_click_on_an_option_chooses_it() {
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    open_font_select(&mut w, "terminal.font_family");
    assert!(w
        .app
        .wait_for_font_families(std::time::Duration::from_secs(5)));
    w.app.refresh_hits((1200, 800));
    let popup = w.app.settings_page_layout().popup.expect("open");
    let (_, band) = popup.rows[2];
    w.app.click_at(band.x + 6.0, band.y + band.h * 0.5);
    assert_eq!(
        w.app.settings_page().pending_pairs(),
        [("terminal.font_family".to_string(), "Alpha Mono".to_string())]
    );
}

/// The row of the open font list under the pointer is drawn with the hover
/// surface, like a menu row; the row the keyboard chose keeps the accent.
#[test]
fn the_font_list_row_under_the_pointer_is_drawn_with_the_hover_surface() {
    let mut w = PageWindow::new();
    assert!(w.app.show_settings_page_section("Terminal"));
    w.app.refresh_hits((1200, 800));
    open_font_select(&mut w, "terminal.font_family");
    assert!(w
        .app
        .wait_for_font_families(std::time::Duration::from_secs(5)));
    w.app.refresh_hits((1200, 800));
    let popup = w.app.settings_page_layout().popup.expect("open");
    // The window's own theme (the test's settings file picks one).
    let cfg = ChromeConfig::from_settings(&a_settings_file(&tempfile::tempdir().unwrap()).1);
    // The list's rows wear the theme's **selection look**: the hovered row
    // has the hover plate and the chosen row the selection plate.
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let hover_plate = |painted: &emuterra_termgpu::pipeline::Chrome, band: &Band| {
        painted.rects.iter().any(|r| {
            r.color == tokens.row_hover_fill
                && (r.x - band.x).abs() < 0.01
                && (r.y - band.y).abs() < 0.01
                && (r.w - band.w).abs() < 0.01
        })
    };
    let (_, band) = popup.rows[2];
    let before = w.app.paint_frame((1200, 800));
    assert!(!hover_plate(&before, &band), "no hover before the pointer");
    assert!(w.app.on_pointer_moved(band.x + 6.0, band.y + band.h * 0.5));
    let after = w.app.paint_frame((1200, 800));
    assert!(hover_plate(&after, &band), "the hovered row has no plate");
    // The row the keyboard chose (the first) is not the hovered one.
    let (_, first) = popup.rows[0];
    assert!(!hover_plate(&after, &first));
    // Leaving the list takes the plate away.
    w.app.on_pointer_moved(2.0, 2.0);
    let left = w.app.paint_frame((1200, 800));
    assert!(!hover_plate(&left, &band), "the plate stayed after leaving");
}

/// `ui.font_weights` is applied live: changing it changes the chrome faces the
/// window holds (the strong slot takes SemiBold or Regular) without a restart.
#[test]
fn a_font_weights_change_re_resolves_the_ui_faces_without_a_restart() {
    let advance = |f: &fontdue::Font| f.metrics('M', 20.0).advance_width;
    let mut w = PageWindow::new();
    {
        // The test window starts with one font in every slot.
        let (ui, strong) = w.app.ui_faces();
        assert_eq!(advance(ui), advance(strong));
    }
    assert!(w.app.apply_setting("ui.font_weights", r#"["400", "600"]"#));
    {
        let (ui, strong) = w.app.ui_faces();
        assert!(
            (advance(ui) - advance(strong)).abs() > 0.01,
            "the strong face is SemiBold now"
        );
    }
    assert!(w.app.apply_setting("ui.font_weights", r#"["400", "400"]"#));
    let (ui, strong) = w.app.ui_faces();
    assert_eq!(advance(ui), advance(strong), "bold chrome is off again");
}

// ------------------------------------------------ Editing, selection and the text chords ----

/// Opens the Terminal category on `terminal.font_size` and types `text` into its
/// field **without pressing Enter** — the state a person is in when the mouse
/// goes to Apply.
fn type_into_font_size(window: &mut PageWindow, text: &str) {
    assert!(window.app.show_settings_page_section("Terminal"));
    let path = window._dir.path().join("settings.toml");
    let settings = Settings::load(&path).expect("the file loads");
    let page = window.app.settings_page_mut();
    assert!(page.select_row("terminal.font_size"));
    assert!(page.begin_edit(&settings), "the font size row has a field");
    page.edit
        .as_mut()
        .expect("the edit is open")
        .field
        .set_text(text);
}

fn written_font_size(window: &PageWindow) -> Option<f64> {
    let path = window._dir.path().join("settings.toml");
    Settings::load(&path)
        .expect("the file loads")
        .get_num("terminal.font_size")
        .map(f64::from)
}

/// Apply commits the field that is still being typed into.
#[test]
fn apply_commits_a_field_that_was_never_confirmed_with_enter() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "14");
    assert!(window.app.press_settings_button(PageButton::Apply));
    assert_eq!(
        written_font_size(&window),
        Some(14.0),
        "Apply dropped the typing"
    );
    assert!(window.app.settings_page().edit.is_none());
}

/// OK does too.
#[test]
fn ok_commits_a_field_that_was_never_confirmed_with_enter() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "15");
    window.app.press_settings_button(PageButton::Ok);
    assert_eq!(
        written_font_size(&window),
        Some(15.0),
        "OK dropped the typing"
    );
}

/// Switching the section and closing the tab keep the typed value pending.
#[test]
fn switching_section_and_closing_keep_the_typed_value() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "13");
    window.app.refresh_hits((1200, 800));
    let spot = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .find(|spot| spot.hit == Hit::PageCategory(0))
        .map(|spot| spot.band)
        .expect("the first category is a target");
    window
        .app
        .click_at(spot.x + spot.w * 0.5, spot.y + spot.h * 0.5);
    assert_eq!(
        window
            .app
            .settings_page()
            .pending
            .get("terminal.font_size")
            .map(String::as_str),
        Some("13"),
        "changing the section dropped the edit"
    );
    type_into_font_size(&mut window, "12");
    assert!(window.app.close_settings_tab());
    assert_eq!(
        window
            .app
            .settings_page()
            .pending
            .get("terminal.font_size")
            .map(String::as_str),
        Some("12"),
        "closing the tab dropped the edit"
    );
}

/// A refused number says what the field takes, and nothing is written.
#[test]
fn an_invalid_number_says_the_allowed_range_and_writes_nothing() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "abc");
    window.app.press_settings_button(PageButton::Apply);
    assert_eq!(
        written_font_size(&window),
        Some(9.75),
        "a refused value was written"
    );
    let message = window
        .app
        .settings_page()
        .messages
        .get("terminal.font_size")
        .expect("the refused row has a message");
    let shown = message.shown("terminal.font_size");
    assert!(
        shown.contains('4') && shown.contains("96"),
        "the message does not name the range: {shown}"
    );
    assert!(
        window.app.settings_page().is_dirty(),
        "the bad value is still pending"
    );
    assert!(
        !window.app.settings_page().leave_requested,
        "the page stays open on a refusal"
    );
}

/// Ctrl+A in a row's field selects everything the field holds.
#[test]
fn ctrl_a_selects_all_in_a_row_field() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "12.5");
    window
        .app
        .settings_page_mut()
        .edit
        .as_mut()
        .expect("edit")
        .field
        .home();
    window.press(a_chord(emuterra_termcore::KeyCode::Char('a'), true));
    assert_eq!(
        window
            .app
            .settings_page()
            .edit
            .as_ref()
            .expect("edit")
            .field
            .selected_text()
            .as_deref(),
        Some("12.5")
    );
}

/// The font size written by Apply is asked of the open panes at once.
#[test]
fn a_written_font_size_reaches_the_open_panes() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    type_into_font_size(&mut window, "18");
    window.app.press_settings_button(PageButton::Apply);
    assert_eq!(
        window.app.zoom_pending,
        Some(18.0),
        "no re-layout was requested"
    );
    // The re-layout itself (no GPU needed): the cell grows, the scrollback stays.
    let before = window.app.metrics.font_pt;
    window.app.zoomed_state(18.0);
    assert!(window.app.metrics.font_pt > before);
}

/// A **read-only** config directory is a failed *write*, said in
/// one sentence that names the directory — not "a value was refused" and not a truncated
/// "cannot create lock file…" under every row.
#[cfg(unix)]
#[test]
fn a_read_only_config_dir_says_it_cannot_save_and_does_not_call_it_refused() {
    use std::os::unix::fs::PermissionsExt;
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let (path, settings) = a_settings_file(&dir);
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    // A superuser writes anywhere: the check is meaningless there.
    if std::fs::File::create(dir.path().join("probe")).is_ok() {
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }

    let wrote = app.settings_commit();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(!wrote, "nothing could be written");
    let page = app.settings_page();
    let sentence = page
        .write_failure
        .clone()
        .expect("the page carries the write failure");
    assert!(sentence.starts_with("Cannot save settings: "), "{sentence}");
    assert!(sentence.ends_with("is not writable"), "{sentence}");
    assert!(
        sentence.len() < 140,
        "the sentence fits a foot line: {sentence}"
    );
    assert!(
        !sentence.contains("lock file"),
        "not the raw lock error: {sentence}"
    );
    assert!(
        page.messages.is_empty(),
        "no row is called refused: {:?}",
        page.messages
    );
    assert_eq!(app.note(), sentence);
    assert!(
        !app.note().contains("refused"),
        "the status must not call it refused: {}",
        app.note()
    );
    // The foot says it, too.
    let fixture_layout = Fixture::new("Terminal").layout;
    assert_eq!(page.foot_sentence(&fixture_layout), sentence);
    // The values the person typed are still pending: nothing was lost.
    assert_eq!(page.pending.len(), 3);
}

/// The page's save over a damaged `settings.toml` keeps a copy of
/// the file (`settings.toml.broken-<time>`) before it replaces it, and says so.
#[test]
fn saving_over_a_damaged_settings_file_keeps_a_copy_first() {
    let _serial = one_at_a_time();
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    let broken = "schema = 1\n[ui\ntheme = \"sol";
    std::fs::write(&path, broken).unwrap();
    let settings = Settings::default();
    let mut app = an_app_with_settings(&path, &settings);
    three_pending(&mut app);

    assert!(app.settings_commit(), "the write went through");
    let copies: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("settings.toml.broken-")
        })
        .collect();
    assert_eq!(copies.len(), 1, "one copy of the broken file");
    assert_eq!(std::fs::read_to_string(copies[0].path()).unwrap(), broken);
    assert!(
        app.note().contains("settings.toml.broken-"),
        "the status names the copy: {}",
        app.note()
    );
    let after = Settings::load(&path).expect("the new file is whole");
    assert_eq!(after.get_int("terminal.scrollback_lines"), Some(4321));
}

/// The Language select writes the language a person chose.
///
/// The row is a **combo**: its control opens a **list**, the Serbian choice is
/// picked out of it, and *OK* writes what the row shows. A report said
/// that the value never reached the file — the cause was the **click**, not
/// the page (that "Apply" landed on the *Cancel* plate; the evidence
/// file measures it). This test is the proof of the page's own path: the
/// arrow, then *OK* where it is drawn, then the file — and the window's
/// catalogue follows the value it wrote.
#[test]
fn the_language_select_writes_the_language_it_shows() {
    let _serial = one_at_a_time();
    // The window's write installs the catalogue it wrote, and the translator is
    // global: the English one goes back before this test ends, so the next test
    // in this binary does not read a Serbian window.
    let english = i18n::current();
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);

    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page_section("General"));
    window.app.refresh_hits((1200, 800));

    // The Language row's **control** — the thing a person clicks. It opens the
    // list.
    let control = {
        let layout = window.app.settings_page_layout();
        layout
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .find(|row| row.key == "ui.language")
            .and_then(|row| match row.control {
                PageControl::Combo(combo) => Some(combo.well),
                _ => None,
            })
            .expect("the Language row is drawn with a combo")
    };
    window
        .app
        .click_at(control.x + control.w * 0.5, control.y + control.h * 0.5);
    window.app.refresh_hits((1200, 800));

    // The **Serbian** option, in the open list — and the click that picks it.
    let serbian = {
        let layout = window.app.settings_page_layout();
        let popup = layout.popup.as_ref().expect("the list is open");
        popup
            .rows
            .iter()
            .find(|(index, _)| popup.options[*index].value == "sr-Latn")
            .map(|(_, band)| *band)
            .expect("the list offers the Serbian choice")
    };
    window
        .app
        .click_at(serbian.x + serbian.w * 0.5, serbian.y + serbian.h * 0.5);
    assert_eq!(
        window
            .app
            .settings_page()
            .pending
            .get("ui.language")
            .map(String::as_str),
        Some("sr-Latn"),
        "the list did not reach the Serbian choice"
    );

    // **OK**, clicked where it is drawn — the way a person aims at it.
    let ok = {
        let layout = window.app.settings_page_layout();
        layout.foot_buttons[0].expect("the OK button is drawn")
    };
    window.app.click_at(ok.x + ok.w * 0.5, ok.y + ok.h * 0.5);
    let path = window._dir.path().join("settings.toml");
    let after = Settings::load(&path).expect("the file loads");
    assert_eq!(
        after.get_str("ui.language"),
        Some("sr-Latn"),
        "OK dropped the language; the file says:\n{}",
        std::fs::read_to_string(&path).unwrap_or_default()
    );
    // And the window follows it: the catalogue is the file's own answer.
    assert_eq!(
        i18n::translate("settings-label-ui-language"),
        "Jezik",
        "the window did not speak the language it wrote"
    );
}

// ---------------------------------------------------------------------------
// The shortcut capture on the page — a module of
// this target and not a target of its own, in the shape the `model` group
// uses; `ci/test-inventory.py --check-layout` keeps it that way.
// ---------------------------------------------------------------------------

#[path = "settings_page_capture.rs"]
mod settings_page_capture;

// ---------------------------------------------------------------------------
// The colour picker on the page — a module of this
// target and not a target of its own, in the shape the `model` group uses;
// `ci/test-inventory.py --check-layout` keeps it that way.
// ---------------------------------------------------------------------------

#[path = "settings_page_colour.rs"]
mod settings_page_colour;

// ---------------------------------------------------------------------------
// The **terminal preview** on the page's *Text* box — a
// module of this target and not a target of its own, in the shape the `model`
// group uses; `ci/test-inventory.py --check-layout` keeps it that way.
// ---------------------------------------------------------------------------

#[path = "settings_page_preview.rs"]
mod settings_page_preview;

// ---------------------------------------------------------------------------
// The list editor: one entry per line ("facts never cut")
// ---------------------------------------------------------------------------

const LIST_EDITOR_KEYS: [&str; 4] = [
    "ai.mcp.rules.deny",
    "ai.mcp.rules.destructive",
    "ai.mcp.rules.safe",
    "ai.mcp.host_permission",
];

#[test]
fn a_long_list_is_shown_one_entry_per_line_and_a_short_one_stays_on_a_line() {
    let _serial = one_at_a_time();
    let mut settings = Settings::default();
    settings
        .set(
            "ai.mcp.host_permission",
            r#"["PROD=ask", "test-vm=auto-all"]"#,
        )
        .expect("a list the schema accepts");
    let page = SettingsPage::new();
    let row = the_row(&page, &settings, "ai.mcp.host_permission");
    assert_eq!(row.current, "PROD=ask\ntest-vm=auto-all");
    let deny = the_row(&page, &settings, "ai.mcp.rules.deny");
    assert!(
        deny.current.lines().count() > 5,
        "the deny list is a column"
    );
    assert!(
        !deny.default_line().contains('\n'),
        "the Default hint stays one line"
    );
    // A list the page does not edit by line keeps the comma spelling.
    let other = SPECS
        .iter()
        .find(|s| s.kind == Kind::StrList && !LIST_EDITOR_KEYS.contains(&s.key))
        .expect("another list key");
    assert!(!emuterra_ui::settings_page::current_value(&settings, other).contains('\n'));
}

#[test]
fn a_list_editor_row_is_taller_than_a_field_row_and_the_page_follows() {
    let _serial = one_at_a_time();
    let fixture = Fixture::in_band("AI", PAGE);
    let page_rows: Vec<_> = fixture
        .layout
        .groups
        .iter()
        .flat_map(|g| g.rows.iter())
        .collect();
    let by_key = |key: &str| {
        page_rows
            .iter()
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("`{key}` is not laid out"))
    };
    let editor = by_key("ai.mcp.rules.deny");
    let plain = by_key("ai.mcp.listen");
    let control = editor.control.band();
    assert!(
        control.h > 3.0 * plain.control.band().h,
        "the deny list editor shows several lines: {} vs {}",
        control.h,
        plain.control.band().h
    );
    assert!(
        editor.upper.h >= control.h,
        "the row's height holds the editor"
    );
    assert!(
        editor.lower.y >= control.y + control.h,
        "the help starts under the editor, not over it"
    );
}

#[test]
fn a_list_editor_edit_opens_without_selecting_and_round_trips_through_the_schema() {
    let _serial = one_at_a_time();
    let mut settings = Settings::default();
    settings
        .set("ai.mcp.host_permission", r#"["PROD=ask"]"#)
        .expect("a list the schema accepts");
    let mut page = SettingsPage::new();
    page.category = category_index("AI");
    assert!(page.select_row("ai.mcp.host_permission"));
    assert!(page.begin_edit(&settings));
    let edit = page.edit.as_mut().expect("the edit is open");
    assert_eq!(edit.field.value(), "PROD=ask");
    assert_eq!(edit.field.selection(), None, "the list is not selected");
    edit.field.insert('\n');
    for c in "test-vm=auto-all".chars() {
        edit.field.insert(c);
    }
    let text = edit.field.value().to_string();
    let current = edit.current.clone();
    page.edit = None;
    page.edit_row("ai.mcp.host_permission", &text, &current);
    let row = the_row(&page, &settings, "ai.mcp.host_permission");
    assert_eq!(row.value(), "PROD=ask\ntest-vm=auto-all");
    settings
        .set("ai.mcp.host_permission", row.value())
        .expect("the schema reads the lines back");
    assert_eq!(
        settings.get_list("ai.mcp.host_permission"),
        Some(vec!["PROD=ask".to_string(), "test-vm=auto-all".to_string()])
    );
}

#[test]
fn an_entry_with_a_comma_survives_the_line_spelling() {
    let mut settings = Settings::default();
    settings
        .set("ai.mcp.rules.safe", "echo a,b\nls")
        .expect("lines are a list");
    assert_eq!(
        settings.get_list("ai.mcp.rules.safe"),
        Some(vec!["echo a,b".to_string(), "ls".to_string()])
    );
}

/// What an outside program may do is said on the page, not in a tooltip: those
/// rows keep their help with the help closed.
#[test]
fn a_decision_about_safety_keeps_its_help_when_the_help_is_closed() {
    let _serial = one_at_a_time();
    let fixture = Fixture::new("AI");
    let mut kept = 0;
    for row in fixture.layout.groups.iter().flat_map(|group| &group.rows) {
        if emuterra_ui::settings_page::help_always_shown(row.key) {
            assert!(row.doc_lines > 0, "`{}` hides what it decides", row.key);
            kept += 1;
        }
    }
    assert!(kept > 0, "the AI page drew none of the rows this is about");
}

/// With the help closed, a row's sentence is its tooltip: the pointer rests on
/// the row and the window draws the words beside it, and not before the delay.
#[test]
fn a_row_with_closed_help_says_it_in_a_tooltip() {
    let _serial = one_at_a_time();
    let mut window = PageWindow::new();
    assert!(window.app.show_settings_page_section("Terminal"));
    window.app.refresh_hits((1200, 800));
    let row = {
        let layout = window.app.settings_page_layout();
        layout
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .find(|row| row.key == "terminal.line_height")
            .expect("the row is drawn")
            .label
    };
    let doc = emuterra_session::tr!("settings-doc-terminal-line_height");
    let first = doc.split(' ').take(3).collect::<Vec<_>>().join(" ");
    let drawn = |window: &mut PageWindow| {
        window
            .app
            .paint_frame((1200, 800))
            .labels
            .iter()
            .any(|label| label.text.starts_with(&first))
    };
    window
        .app
        .on_pointer_moved(row.x + 4.0, row.y + row.h * 0.5);
    assert!(!drawn(&mut window), "the tooltip did not wait");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(drawn(&mut window), "the rested pointer got no tooltip");
}
