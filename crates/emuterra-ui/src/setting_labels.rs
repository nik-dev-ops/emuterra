//! A setting's **name** and **description** — what a person reads in the Settings
//! **page** instead of the raw key.
//!
//! ## Why the name is not the key
//!
//! Because `ui.dark_title_bar` answers "where is it in the file" and not "what
//! does it do", and the Settings page is the one surface where a person asks
//! the second question. The key stays: it is the row's `key` — what `Enter`
//! writes — and it is shown beside the name when *Show technical names* is on, and
//! it is what *Copy key* puts on the clipboard. What changes is only the
//! **label**.
//!
//! ## Why the name comes from the catalogue
//!
//! Because a name is a sentence a translator edits, and a table in the code is
//! a table a translator cannot open. The id is
//! `settings-label-<key with dots replaced by dashes>` — `ui.dark_title_bar` is
//! `settings-label-ui-dark_title_bar` — and both shipped catalogues have one per
//! key of the schema (`assets/i18n/*.ftl`).
//!
//! ## Why there is a mechanical fallback anyway
//!
//! Because a key added tomorrow must be readable **before** anybody writes its
//! name, for two failure modes: a row that
//! shows `settings-label-ssh-new_key` is a row that shows an id, and a row that
//! shows nothing is a row that looks broken. [`generated_label`] answers with the
//! key's own last segment (`ui.dark_title_bar` → `Dark title bar`), which is
//! never an id, never empty and never a panic. The schema-wide test then fails
//! only when there is **neither** a catalogue entry **nor** a fallback.
//!
//! ## The description is the catalogue's too
//!
//! Every `Spec` carries an English `doc` (`emuterra-session/src/defaults/`),
//! which the CLI and the settings reference keep. The page reads the
//! `settings-doc-…` row instead, so a Serbian window shows Serbian; the English
//! row equals `Spec.doc` and a test compares them, so the copy cannot drift.
//! `Spec.doc` is only the fallback for a row that is missing.
//!
//! ## What the CLI sees
//!
//! Nothing new. The schema, `emt config list` and the key that is applied are
//! untouched: this module answers what a row is *called* and what it *explains*,
//! and the first argument of every row is still the schema key.

use emuterra_session::defaults::spec_for;
use emuterra_session::i18n::translate;

/// The catalogue id of a key's name: `settings-label-` and the key with its dots
/// replaced by dashes.
///
/// Underscores are **kept**: `ui.dark_title_bar` is
/// `settings-label-ui-dark_title_bar`, which is the shape both catalogues use.
pub fn catalogue_key(key: &str) -> String {
    format!("settings-label-{}", key.replace('.', "-"))
}

/// The name a key gets when no catalogue has one: its last segment, `_` turned
/// into a space, and the first letter upper-cased.
///
/// `ui.dark_title_bar` → `Dark title bar`; `ssh.kbdint.max_exchanges` →
/// `Max exchanges`. It is deliberately **small**: the last segment is the part
/// that names the setting, and a fallback that tried to reconstruct the section
/// would be a second, worse name table.
pub fn generated_label(key: &str) -> String {
    let last = key.rsplit('.').next().unwrap_or(key);
    let spaced = last.replace('_', " ");
    match spaced.chars().next() {
        Some(first) => first.to_uppercase().chain(spaced.chars().skip(1)).collect(),
        None => String::new(),
    }
}

/// The name of `key`: the catalogue's, or [`generated_label`] when no catalogue
/// has an entry.
///
/// ## Why "the text came back unchanged" means "there is no entry"
///
/// Because that is [`translate`]'s documented answer for a key no catalogue has
/// (`emuterra_session::i18n::Translator::t`), and asking the translator a second
/// time — once to see whether it has the key, once for the text — would be two
/// answers to one question. The id is therefore compared with the text, and the
/// comparison is exact.
pub fn label_for(key: &str) -> String {
    let id = catalogue_key(key);
    let text = translate(&id);
    if text == id {
        generated_label(key)
    } else {
        text
    }
}

/// The id fragment of a value: lower case, anything but `a-z 0-9 _ -` turned
/// into `_` (so `rts/cts` is `rts_cts`).
fn value_fragment(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The word a **choice** of a setting is shown as: `browser` is "Session
/// browser", `reuse` is "Reuse the running window".
///
/// The lookup is the catalogue's `settings-value-<key>-<value>` (a word that
/// means something particular for this setting), then the shared
/// `settings-value-word-<value>`, and last the value itself. What is written
/// to the file is always the value, never this word.
pub fn value_label(key: &str, value: &str) -> String {
    let fragment = value_fragment(value);
    for id in [
        format!("settings-value-{}-{fragment}", key.replace('.', "-")),
        format!("settings-value-word-{fragment}"),
    ] {
        // Both ids are **probes**: most choices have neither, and that is not a
        // gap in a catalogue. So the id is asked only when a catalogue has it,
        // and a missing probe is not recorded as an unknown key (which put a
        // false "no catalogue has …" sentence on the status bar).
        if !has_text(&id) {
            continue;
        }
        let text = translate(&id);
        if text != id {
            return text;
        }
    }
    value.to_string()
}

/// Whether the window's catalogue or the English one has `id`.
fn has_text(id: &str) -> bool {
    emuterra_session::i18n::current().has(id) || emuterra_session::i18n::english_text(id).is_some()
}

/// The catalogue id of a key's description: `settings-doc-` and the key with
/// its dots replaced by dashes — the same suffix as [`catalogue_key`].
pub fn doc_catalogue_key(key: &str) -> String {
    format!("settings-doc-{}", key.replace('.', "-"))
}

/// The description of `key` in the window's language: the catalogue's
/// `settings-doc-…` row, or the schema's English `Spec.doc` when the catalogue
/// has no such row (a test proves no shipped key is in that case).
///
/// `None` when the key is not in the schema or its `doc` is empty: a
/// description row with no words is a gap in the page that looks like a
/// drawing fault, so the row is simply not drawn.
///
/// The text is **interned**: the page carries `&'static str`, and the set of
/// distinct texts is bounded by keys times shipped languages, so each is
/// leaked once and never again.
pub fn description_for(key: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static INTERNED: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();

    let spec = spec_for(key)?;
    // A key the running window cannot apply at once says so under its control:
    // one quiet sentence after the description, fixed per key, so the row's
    // height never changes while the page is open.
    let applies = match emuterra_session::defaults::applies(key) {
        emuterra_session::defaults::Applies::Live => None,
        emuterra_session::defaults::Applies::NewSession => {
            Some(translate("settings.applies-new-session"))
        }
        emuterra_session::defaults::Applies::Restart => Some(translate("settings.applies-restart")),
    };
    if spec.doc.trim().is_empty() && applies.is_none() {
        return None;
    }
    let id = doc_catalogue_key(key);
    let text = translate(&id);
    let text = if text == id || text.trim().is_empty() {
        spec.doc.to_string()
    } else {
        text
    };
    let text = match applies {
        Some(note) if text.trim().is_empty() => note,
        Some(note) => format!("{text} {note}"),
        None => text,
    };
    let mut map = INTERNED
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(found) = map.get(&text) {
        return Some(found);
    }
    let leaked: &'static str = Box::leak(text.clone().into_boxed_str());
    map.insert(text, leaked);
    Some(leaked)
}

/// The **curated group boxes** — the decision.
///
/// ## Why a table and not the key's path
///
/// Because the path rule was measured and it was wrong for the product: every
/// Terminal key is `terminal.<name>`, so the derived rule made the Terminal tab
/// **one box of 94 rows**. The path rule and its `spelled` helper are **retired**:
/// there is one answer to "which box is this key in", and it is this table.
///
/// ## The rule
///
/// A box is a **name** and a list of **key prefixes**. The **longest** matching
/// prefix wins, so a broad row and a narrow one can both be right and the narrow
/// one has the last word: the `terminal.paste_key` row wins over Behaviour's
/// broader terminal.paste_ prefix. The key's **category** is part of the
/// question, because a box id is only unique inside its category — `keyboard`
/// names a box of both *Terminal* and *Advanced*.
///
/// ## Why `None` and not a catch-all
///
/// Because a catch-all is where a new key goes to be forgotten. A key no prefix
/// knows is a **gap in the table**, and [`group_box`] answers `None` so the test
/// that walks [`SPECS`](emuterra_session::defaults::SPECS) can name the key.
/// This is the same shape as
/// [`section_of`](emuterra_session::sections::section_of).
///
/// ## The order
///
/// The boxes are drawn in this table's order, and the rows inside a box keep the
/// schema's order. [`crate::settings_page::page_boxes`] is the one answer to
/// "what order are this category's rows in", and it iterates this table.
///
/// ## Why the words are the catalogues'
///
/// Because a word in this table is a sentence no translator can reach — and the
/// literal scanner says so. The word is the catalogue row
/// `settings-page.group-<category>-<box>`, in **both** catalogues; [`group_title`]
/// reads it, and a language with no row reads the humanised box id.
pub const GROUP_BOXES: &[emuterra_session::sections::GroupRow] = emuterra_session::sections::GROUPS;

/// The box `key` belongs to, or `None` when no row of [`GROUP_BOXES`] knows it.
///
/// The **longest** matching prefix wins. Only the key's own category is
/// considered: a box id is unique inside its category and not across the table
/// (`keyboard` is a box of both *Terminal* and *Advanced*), so the section is
/// part of the question, not a second rule.
///
/// A `None` is a **gap in the table** and not a product answer: there is no
/// catch-all box, and the test that walks the schema names the key that fell
/// out. The same shape as
/// [`section_of`](emuterra_session::sections::section_of).
pub fn group_box(key: &str) -> Option<&'static str> {
    emuterra_session::sections::group_of(key).map(|(_, id)| id)
}

/// The **display** word of a box: the catalogue's row
/// `settings-page.group-<category>-<box>`, or the humanised box id when the
/// language has no row.
///
/// ## Why the category is an argument
///
/// Because the catalogue row needs it and a bare box id cannot supply it: the
/// table has a `keyboard` box in *Terminal* **and** in *Advanced*, so
/// `group_title("Terminal", "keyboard")` and
/// `group_title("Advanced", "keyboard")` must read different rows.
///
/// ## Why the fallback is the humanised id
///
/// The same rule [`crate::settings_page::category_title`] follows: a language
/// with no row must never show a person `settings-page.group-…`. The box id is
/// already the box's name in the table (`secret-store`), so `-` becomes a space
/// and the first letter is upper-cased — *Secret store*.
pub fn group_title(category: &str, box_id: &str) -> String {
    let id = format!(
        "settings-page.group-{}-{box_id}",
        category.to_lowercase().replace(' ', "-")
    );
    let text = translate(&id);
    if text == id {
        humanised(box_id)
    } else {
        text
    }
}

/// A box id as words: `-` and `_` become spaces, and the first letter is
/// upper-cased. `secret-store` → *Secret store*, `keyboard-interactive` →
/// *Keyboard interactive*.
fn humanised(id: &str) -> String {
    let spaced = id.replace(['-', '_'], " ");
    match spaced.chars().next() {
        Some(first) => first.to_uppercase().chain(spaced.chars().skip(1)).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_word_probe_is_not_reported_as_a_missing_key() {
        let probe = "settings-value-sftp-default_sort-name";
        assert_eq!(value_label("sftp.default_sort", "name"), "Name");
        let unknown = emuterra_session::i18n::current().unknown_keys();
        assert!(
            !unknown.iter().any(|k| k == probe),
            "the probe {probe} was recorded as unknown: {unknown:?}"
        );
    }

    #[test]
    fn a_catalogue_id_replaces_the_dots_and_keeps_the_underscores() {
        assert_eq!(
            catalogue_key("ui.dark_title_bar"),
            "settings-label-ui-dark_title_bar"
        );
        assert_eq!(
            catalogue_key("ssh.kbdint.max_exchanges"),
            "settings-label-ssh-kbdint-max_exchanges"
        );
    }

    #[test]
    fn a_generated_name_is_the_last_segment_in_sentence_case() {
        assert_eq!(generated_label("ui.dark_title_bar"), "Dark title bar");
        assert_eq!(generated_label("ssh.kbdint.max_exchanges"), "Max exchanges");
        assert_eq!(generated_label("ui.theme"), "Theme");
        // A key with no dot is not a schema key, and the fallback still answers.
        assert_eq!(generated_label("theme"), "Theme");
        // Nothing at all is the one input with no name to build, and it is empty
        // rather than a panic: the caller only ever passes a schema key.
        assert_eq!(generated_label(""), "");
    }

    #[test]
    fn a_box_is_the_longest_prefixs_and_an_unknown_key_has_none() {
        assert_eq!(group_box("terminal.font_size"), Some("text"));
        assert_eq!(group_box("terminal.no_such_thing"), None);
        // The narrow rule wins over the broad one: an exact key over a `*_key`
        // family over a namespace.
        assert_eq!(group_box("terminal.paste_key"), Some("terminal-shortcuts"));
        assert_eq!(group_box("ui.overlay_key"), Some("window-shortcuts"));
    }

    #[test]
    fn a_boxs_id_becomes_words_only_when_no_catalogue_has_its_row() {
        assert_eq!(humanised("secret-store"), "Secret store");
        assert_eq!(humanised("keyboard-interactive"), "Keyboard interactive");
    }

    #[test]
    fn a_description_is_the_schemas_own_doc_and_an_unknown_key_has_none() {
        let doc = description_for("ui.dark_title_bar").expect("a key of the schema");
        assert!(!doc.trim().is_empty());
        assert_eq!(description_for("ui.no_such_key"), None);
    }

    /// A key that needs a restart says so in its description, a live key does not.
    #[test]
    fn a_restart_key_says_so_under_its_control() {
        let restart = description_for("ui.renderer").expect("a key of the schema");
        assert!(
            restart.ends_with(&translate("settings.applies-restart")),
            "{restart}"
        );
        let new_session = description_for("terminal.scrollback_lines").expect("a key");
        assert!(
            new_session.ends_with(&translate("settings.applies-new-session")),
            "{new_session}"
        );
        let live = description_for("ui.dark_title_bar").expect("a key of the schema");
        assert!(!live.contains("applies-"), "{live}");
        assert!(
            !live.contains(&translate("settings.applies-restart")),
            "{live}"
        );
    }
}
