use super::*;

/// One searchable key: the key, its label, its description and its category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEntry {
    /// The schema key the search finds.
    pub key: &'static str,
    /// The label the row shows.
    pub label: String,
    /// The schema's own description, when it has one.
    pub doc: Option<&'static str>,
    /// The category [`section_of_or_advanced`] puts the key in.
    pub category: &'static str,
}

/// One key the search found: its identity, its category and the **path** the
/// list shows beside its label.
///
/// The path is `General › CLI`-shaped — the category a person reads and its
/// box's display word. It is a `String` and not two fields because the list
/// draws one line; the two parts cannot be shown apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The schema key the hit selects.
    pub key: &'static str,
    /// The category [`section_of_or_advanced`] puts the key in — the
    /// identifier, as [`crate::settings_page::SettingsPage::select_row`] uses
    /// it.
    pub category: &'static str,
    /// What the list shows beside the label: `General › CLI`.
    pub path: String,
}

/// The keys of `index` that `query` matches, in the index's order.
///
/// ## The three fields, case-insensitively
///
/// The **label** (the catalogue's, localised), the **description** (the
/// schema's own `Spec.doc`) and the **key** (the schema's identifier). A
/// case-insensitive substring over each. The key and the description are what
/// make the **54 keys without a catalogue label** reachable: a person who knows
/// `sftp.invert_key` or reads "the sequence that selects everything" has
/// something to type even when no catalogue names the key.
///
/// ## Why an empty query answers nothing
///
/// The search is a **filter**, not a list: with no query the page shows the
/// category it is on, and the page is not a browser of all 429 keys. A query of
/// spaces is empty too — it is what a person has typed when the field only
/// holds whitespace.
///
/// ## Why it is pure
///
/// It reads the `index` it is handed and nothing else: no file, no global
/// state, no state of its own. The page's [`SearchEntry`] list is built once
/// ([`SettingsPage::search_index`]), so a keystroke is a scan of a list that
/// already exists.
pub fn search_hits(index: &[SearchEntry], query: &str) -> Vec<SearchHit> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    index
        .iter()
        .filter(|entry| entry_matches(entry, &needle))
        .map(|entry| SearchHit {
            key: entry.key,
            category: entry.category,
            path: hit_path(entry.category, entry.key),
        })
        .collect()
}

/// What the search field draws, and where its caret stands, when `room` pixels are
/// available.
///
/// ## Why the window is measured here and not in the field's `scroll`
///
/// [`Field::ensure_caret_visible`] scrolls in **characters**, and a character is
/// not a column: the page's face is a proportional one, so a capacity in
/// characters could draw a line of `W`s past the well and cut the caret off its
/// own right edge. The painter has the face, so it measures — the same rule the
/// scrollbar's bands follow — and this function is the **one**
/// place that decides how much of a long query is shown.
///
/// `caret` is [`Field::display_caret`]'s unit — **displayed graphemes** — and not
/// the field's character caret, because a combining mark is one column and two
/// `char`s. `width_of` measures one grapheme, so the answer is the start that keeps
/// the text **before the caret** inside `room`. Returns the first shown grapheme
/// and the shown text; a short query starts at zero and is drawn whole.
pub fn search_window(
    display: &str,
    caret: usize,
    room: f32,
    width_of: &dyn Fn(&str) -> f32,
) -> (usize, String) {
    use unicode_segmentation::UnicodeSegmentation;

    let graphemes: Vec<&str> = display.graphemes(true).collect();
    let caret = caret.min(graphemes.len());
    let before: String = graphemes[..caret].concat();
    if width_of(&before) <= room {
        return (0, display.to_string());
    }
    // Walk back from the caret until the prefix fits. The caret is what is being
    // moved, so the window shows the text just before it and as much after it as
    // the painter's own ellipsis leaves.
    let mut used = 0.0;
    let mut start = caret;
    while start > 0 {
        let width = width_of(graphemes[start - 1]);
        if used + width > room {
            break;
        }
        used += width;
        start -= 1;
    }
    (start, graphemes[start..].concat())
}

/// The first hit the plate draws, so the **selected** hit is always on it.
///
/// ## One place, and a stateless window
///
/// The layout is the one caller: the property page's scroll is the layout's for
/// the same reason — "what is on screen" is a measurement, and a second answer in
/// the painter or the app is how a selected row stops being visible. The window
/// needs no scroll of its own because the **selection** is the only thing that
/// moves it: a selection inside the first plateful leaves the window at the top,
/// and a selection past it sits on the plate's last row, so `Down` can walk to
/// every hit and each one is drawn as it is reached.
///
/// `fit` is how many rows the plate holds. A plate with no room (`fit == 0`) has
/// nothing to show and the window is the first hit.
pub fn hits_window_start(selection: Option<usize>, fit: usize) -> usize {
    match selection {
        Some(index) if fit > 0 && index >= fit => index + 1 - fit,
        _ => 0,
    }
}

/// Whether one entry carries `needle` in its label, its description or its key.
///
/// The three fields are checked in that order only because a label is the
/// shortest and most likely; the answer is a boolean and the order is not an
/// ordering of the hits — those keep the index's order.
pub(super) fn entry_matches(entry: &SearchEntry, needle: &str) -> bool {
    entry.label.to_lowercase().contains(needle)
        || entry
            .doc
            .is_some_and(|doc| doc.to_lowercase().contains(needle))
        || entry.key.to_lowercase().contains(needle)
}

/// The path a hit shows: the category a person reads and the key's box's
/// **display** word.
///
/// [`category_title`] is the catalogue's display name for the section;
/// [`group_box`] and [`group_title`] are the **one** answer to "which box is this
/// key in" and "what is it called" — the search keeps no table of its own, and it
/// does not read the schema's order by itself (the hits come in the index's
/// order). A key no box knows is a table gap the schema test names; the path then
/// carries the category alone rather than a made-up box.
pub(super) fn hit_path(category: &str, key: &str) -> String {
    match group_box(key) {
        Some(id) => format!(
            "{} › {}",
            category_title(category),
            group_title(category, id)
        ),
        None => category_title(category),
    }
}

/// The keys of `category`, **boxed** by [`crate::setting_labels::GROUP_BOXES`],
/// in the table's order.
///
/// Each box is filled with the category's keys that [`group_box`] puts in it, in
/// [`sections::section_keys`]'s (the schema's) order, and its legend is the box's
/// display word ([`group_title`]). A box with no key is not drawn, so a misspelt
/// category or a retired box cannot paint an empty frame.
///
/// This is the **one** answer to "what order are this category's rows in".
/// [`rows_for`] builds its boxes from it and [`SettingsPage::select_row`] asks
/// [`row_position`] for the key's place in it, so the layout's `row_tops` and the
/// jump's scroll are the same order by construction — a second derivation is
/// exactly how the two would drift apart.
pub(super) fn page_boxes(category: &str) -> Vec<(String, String, Vec<&'static str>)> {
    sections::groups_of(category)
        .into_iter()
        .map(|(id, keys)| {
            let keys: Vec<&'static str> = keys
                .into_iter()
                .filter(|k| !sections::is_internal(k))
                .collect();
            (id.to_string(), group_title(category, id), keys)
        })
        .filter(|(_, _, keys)| !keys.is_empty())
        .collect()
}

/// The position of `key` among the rows of `category`, in [`page_boxes`]'s
/// order — the page's own row order, the one `page_layout`'s `row_tops` is
/// indexed in and the one the painter draws.
///
/// `None` when the category does not hold the key.
pub(super) fn row_position(category: &str, key: &str) -> Option<usize> {
    page_boxes(category)
        .iter()
        .flat_map(|(_, _, keys)| keys)
        .position(|candidate| *candidate == key)
}

/// The rows of one category, boxed by [`crate::setting_labels::GROUP_BOXES`] —
/// **one box per table row**.
///
/// The boxes and their rows are `page_boxes`'s, so the sheet's order has one
/// home: the boxes appear in the **table's** order, and each box's rows keep the
/// schema's order.
///
/// The rows carry the value on disk and no pending value: this is the schema's
/// projection. [`SettingsPage::rows`] is the page's, with its pending values.
///
/// A category that holds no key — *About* — answers with no group, and that is
/// not a fault: it is not a property page. An unknown category answers the same
/// way, because [`sections::section_keys`] has no keys for it.
pub fn rows_for(category: &str, settings: &Settings, show_technical: bool) -> Vec<PageGroup> {
    page_boxes(category)
        .into_iter()
        .map(|(id, legend, keys)| PageGroup {
            id,
            legend,
            rows: keys
                .into_iter()
                .map(|key| {
                    let spec = spec_for(key).expect("a section key is a key of the schema");
                    row_for(spec, settings, show_technical)
                })
                .collect(),
        })
        .collect()
}

/// The index a search filters: every key of the schema, in the schema's order.
pub(super) fn schema_index() -> Vec<SearchEntry> {
    SPECS
        .iter()
        .filter(|spec| !sections::is_internal(spec.key))
        .map(|spec| SearchEntry {
            key: spec.key,
            label: label_for(spec.key),
            doc: description_for(spec.key),
            category: section_of_or_advanced(spec.key),
        })
        .collect()
}

/// The index of the category the page opens on.
///
/// [`sections::DEFAULT_SECTION`] is the section the panel opened on, and the
/// page keeps that decision: *Appearance* is the section whose changes a person
/// can see without scrolling.
pub(super) fn default_category() -> usize {
    SECTIONS
        .iter()
        .position(|category| *category == sections::DEFAULT_SECTION)
        .expect("DEFAULT_SECTION is one of SECTIONS")
}

/// The word that names the **terminal preview**.
///
/// The catalogue's, because a word a person reads is a word the translator
/// reaches — and the two catalogues carry the row.
pub fn preview_caption() -> String {
    emuterra_session::tr!("settings-page.preview")
}

/// The **display** name of a category — the catalogue's, or the identifier.
///
/// [`sections::SECTIONS`] stays the **identifier**. It is compared
/// against the schema's key prefixes across the session crate, so it stays
/// English; what a person reads is this function's answer, from the catalogue
/// row `settings-page.category-<identifier>` (the neighbouring `settings-page.*`
/// rows are this page's words). A language with no row reads the identifier,
/// which is the fallback for every category.
pub fn category_title(category: &str) -> String {
    let id = format!(
        "settings-page.category-{}",
        category.to_lowercase().replace(' ', "-")
    );
    let text = emuterra_session::i18n::translate(&id);
    if text == id {
        category.to_string()
    } else {
        text
    }
}
