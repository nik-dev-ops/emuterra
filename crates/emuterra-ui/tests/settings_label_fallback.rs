//! The documented-name fallback of a Settings row, proved on a **synthetic**
//! unlabelled key.
//!
//! Commit 73b55b15 labelled the last 54 keys, so no shipped key reaches the
//! fallback any more. The fallback is still code, so this binary drives it with
//! a translator whose catalogue lacks one key's label. It is its own binary
//! because the installed translator is process-wide and this test is the only
//! one in the process.

use emuterra_session::i18n::{self, Catalogue, Translator};
use emuterra_session::sections::SECTIONS;
use emuterra_session::Settings;
use emuterra_ui::setting_labels::{catalogue_key, description_for, generated_label, label_for};
use emuterra_ui::settings_page::{rows_for, search_hits, SettingsPage};

const KEY: &str = "sftp.invert_key";

#[test]
fn a_key_without_a_catalogue_label_shows_the_documented_name_and_is_searchable() {
    let id = catalogue_key(KEY);
    let text = include_str!("../../../assets/i18n/en.ftl");
    let kept: String = text
        .lines()
        .filter(|line| !line.starts_with(&format!("{id} =")))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(
        kept.len(),
        text.len(),
        "the label row was not found to remove"
    );
    let (catalogue, _) = Catalogue::parse(&kept);
    i18n::install(Translator::from_catalogues(
        "en",
        catalogue.clone(),
        catalogue,
    ));
    assert_eq!(
        i18n::translate(&id),
        id,
        "the synthetic catalogue still has the label"
    );

    let label = label_for(KEY);
    assert_eq!(label, generated_label(KEY));
    assert_eq!(
        label, "Invert key",
        "the documented name is the last segment, title case"
    );
    assert_ne!(label, KEY);
    assert_ne!(label, id);

    let row = SECTIONS
        .iter()
        .flat_map(|category| rows_for(category, &Settings::default(), false))
        .flat_map(|group| group.rows)
        .find(|row| row.key == KEY)
        .expect("the key is on the page");
    assert_eq!(row.label, label, "the row shows the documented name");

    let page = SettingsPage::new();
    let index = page.search_index();
    assert!(
        search_hits(index, KEY).iter().any(|hit| hit.key == KEY),
        "not found by key"
    );

    let doc = description_for(KEY).expect("the key has a description");
    let key_lower = KEY.to_lowercase();
    let label_lower = label.to_lowercase();
    let word = doc
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .find(|w| {
            w.len() > 3 && !key_lower.contains(w.as_str()) && !label_lower.contains(w.as_str())
        })
        .expect("a description word outside the key and the label");
    assert!(
        search_hits(index, &word).iter().any(|hit| hit.key == KEY),
        "the search for `{word}`, a word of the description, does not find the key"
    );
}
