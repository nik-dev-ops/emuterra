//! The menus' and the overlay's rows against the catalogues.
//!
//! What is left of the old `no_literal_strings.rs` once the pseudo-locale gate
//! (`pseudo_locale.rs`) took over the question "is every drawn word the
//! catalogue's": the tests that need no guess about a sentence. Every menu row
//! names a key both catalogues have and the Serbian row is a translation, the
//! mnemonic markers are valid and distinct per menu, the syntax submenu's rows
//! are the terminal's own labels, and the F12 overlay's one sentence is a row.
//! The catalogue's own structure (both files hold every key, placeholders agree,
//! no duplicate, no orphan) is `crates/emuterra-session/tests/i18n.rs`.

use std::collections::BTreeMap;
use std::path::Path;

use emuterra_session::i18n::Catalogue;

const EN_FTL: &str = include_str!("../../../assets/i18n/en.ftl");
const SR_LATN_FTL: &str = include_str!("../../../assets/i18n/sr-Latn.ftl");

fn catalogue_keys(text: &str) -> BTreeMap<String, String> {
    let (catalogue, _problems) = Catalogue::parse(text);
    catalogue
        .keys()
        .map(|key| {
            (
                key.to_string(),
                catalogue.get(key).unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Every `.rs` file of the window's `src`.
fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .expect("the window's src")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("a readable source");
            (path.display().to_string(), text)
        })
        .collect()
}

/// **The overlay's sentence is the catalogue's**.
///
/// The F12 overlay is the developer's instrument, but the one **sentence** it
/// can hold is drawn in the window, and a word the window draws is the
/// catalogue's. The row is in **both** catalogues, the English row is
/// byte-for-byte the sentence the overlay drew before, and the literal is
/// **gone** from the sources.
#[test]
fn the_overlays_sentence_is_the_catalogues() {
    let english = catalogue_keys(EN_FTL);
    let serbian = catalogue_keys(SR_LATN_FTL);
    assert_eq!(
        english.get("instrument.not-measured").map(String::as_str),
        Some("{ $label } — not measured"),
        "the English row is the sentence the overlay drew before: {english:?}"
    );
    let serbian_row = serbian
        .get("instrument.not-measured")
        .expect("the Serbian catalogue has the row");
    assert_ne!(
        serbian_row, "{ $label } — not measured",
        "the Serbian row is a translation and not a copy: {serbian_row:?}"
    );
    for (file, source) in sources() {
        assert!(
            !source.contains("— not measured"),
            "`{file}` still holds the overlay's own sentence"
        );
    }
}

/// **The six syntax-submenu rows are catalogued, and their English is the
/// terminal's own label**.
///
/// The submenu's rows used to be English sentences from
/// `emuterra_termcore::syntax::presets`, in neither catalogue. The menu's label
/// is the catalogue's now; the names and the English text are still the
/// terminal's one table, and this pins the two equal so a preset renamed in one
/// place fails the build.
#[test]
fn the_syntax_submenu_rows_are_catalogued_and_name_the_terminals_definitions() {
    use emuterra_termcore::syntax::presets::{NONE_LABEL, NONE_NAME, PRESETS};

    let english = catalogue_keys(EN_FTL);
    let serbian = catalogue_keys(SR_LATN_FTL);
    let keys = [
        "syntax-preset.none",
        "syntax-preset.standard",
        "syntax-preset.unix-shell",
        "syntax-preset.cisco",
        "syntax-preset.perl",
        "syntax-preset.sql",
    ];
    let texts = [
        NONE_LABEL,
        PRESETS[0].1,
        PRESETS[1].1,
        PRESETS[2].1,
        PRESETS[3].1,
        PRESETS[4].1,
    ];
    for (key, text) in keys.iter().zip(texts) {
        assert_eq!(
            english.get(*key).map(String::as_str),
            Some(text),
            "`{key}` is not the terminal's own English label"
        );
        let serbian_text = serbian
            .get(*key)
            .unwrap_or_else(|| panic!("`{key}` is not in the Serbian catalogue"));
        assert_ne!(
            serbian_text, text,
            "`{key}` is the English text in the Serbian catalogue: it is a copy"
        );
    }

    // The rows the submenu draws are those labels (the English catalogue is the
    // global translator's default in this test binary).
    let items = emuterra_ui::context_menu::built_in_items();
    assert_eq!(items.len(), 6, "the submenu's built-in rows");
    assert_eq!(items[0].name, NONE_NAME);
    assert_eq!(items[0].label, NONE_LABEL);
    for (item, (name, label)) in items.iter().skip(1).zip(PRESETS) {
        assert_eq!(item.name, name);
        assert_eq!(
            item.label, label,
            "the row `{name}` is not its English label"
        );
    }
}

/// **A catalogue's mnemonic markers are valid and its letters are distinct**
/// (the corrected plan's step 4, per catalogue).
///
/// For **each** shipped catalogue: a marked letter occurs in the text the marker
/// leaves behind, and within one menu (the bar's seven titles, one drop-down, or
/// one context table) the **effective** letters — the marked one, or the table's
/// English fallback for an unmarked value — are all different. A row whose
/// language has no free letter may stay unmarked; the fallback is then whatever
/// the table says, which is why the check is about distinctness and not about
/// every row carrying a letter.
#[test]
fn every_catalogue_marks_letters_that_are_in_its_text() {
    use emuterra_session::i18n::split_marker;
    use emuterra_ui::context_menu::{MenuRow as _, Rows};

    /// One menu's rows: each row's catalogue key and the table's fallback letter.
    type Table = (String, Vec<(&'static str, Option<char>)>);

    let mut tables: Vec<Table> = Vec::new();
    tables.push((
        "the bar's titles".to_string(),
        emuterra_ui::menu_bar::MENUS
            .iter()
            .map(|menu| (menu.key, Some(menu.mnemonic)))
            .collect(),
    ));
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        tables.push((
            menu.label.to_string(),
            menu.entries
                .iter()
                .map(|entry| (entry.label_key, entry.mnemonic))
                .collect(),
        ));
    }
    let context_tables = [
        Rows::Terminal,
        Rows::Host,
        Rows::HostNoKey,
        Rows::FolderRotate,
        Rows::FolderInstall,
        Rows::TreeEmpty,
        Rows::SftpRow,
        Rows::SftpFileRow,
        Rows::SftpEmpty,
        Rows::Tab,
        Rows::Split,
    ];
    for table in context_tables {
        tables.push((
            format!("{table:?}"),
            table
                .items()
                .iter()
                .map(|item| (item.label_key, item.mnemonic()))
                .collect(),
        ));
    }

    for (language, text) in [("en", EN_FTL), ("sr-Latn", SR_LATN_FTL)] {
        let catalogue = catalogue_keys(text);
        for (name, rows) in &tables {
            let mut seen = std::collections::BTreeMap::new();
            for (key, fallback) in rows {
                let value = catalogue
                    .get(*key)
                    .unwrap_or_else(|| panic!("{language}: `{key}` is not in the catalogue"));
                let marked = split_marker(value);
                if let Some(letter) = marked.letter {
                    assert!(
                        marked
                            .text
                            .to_lowercase()
                            .contains(&letter.to_lowercase().to_string()),
                        "{language}: `{key}` marks `{letter}` and its text \
                         `{}` does not carry it",
                        marked.text
                    );
                }
                if let Some(letter) = marked.letter.or(*fallback) {
                    if let Some(other) = seen.insert(letter.to_lowercase().to_string(), *key) {
                        panic!(
                            "{language}: `{name}` gives `{letter}` to both `{other}` and \
                             `{key}`"
                        );
                    }
                }
            }
        }
    }

    // The control: the Serbian catalogue really marks its rows. Without this a
    // future edit that quietly removes every `&` would turn the check above into
    // a check on the English fallback alone.
    let serbian = catalogue_keys(SR_LATN_FTL);
    let marked = serbian
        .iter()
        .filter(|(_, value)| split_marker(value).letter.is_some())
        .count();
    assert!(
        marked >= 80,
        "the Serbian catalogue marks only {marked} value(s); the rows' letters are gone"
    );
}

/// **Every menu row names a key both catalogues have**.
///
/// The tables hold the row's **key**; the sentence a person reads is the
/// catalogue's. This test is the other half of the scanner: the scanner proves
/// the tables hold keys and not sentences, and this proves the keys name
/// something — a row whose key names nothing would draw its own name.
///
/// The English is the row's **identity** for the parity table and for the
/// tests, and it lives in `en.ftl` (the catalogue's one home), which is why the
/// count of rows and the English texts are checked against the catalogues and
/// not against a second table.
#[test]
fn every_menu_row_names_a_key_both_catalogues_have() {
    use emuterra_ui::context_menu::Rows;

    let english = catalogue_keys(EN_FTL);
    let serbian = catalogue_keys(SR_LATN_FTL);

    let check = |key: &str| {
        let Some(english_text) = english.get(key) else {
            panic!("the row `{key}` is not in the English catalogue");
        };
        let Some(serbian_text) = serbian.get(key) else {
            panic!("the row `{key}` is not in the Serbian catalogue");
        };
        assert!(
            !english_text.is_empty(),
            "the row `{key}` has no English text"
        );
        assert_ne!(
            english_text, serbian_text,
            "the row `{key}` is the English text in the Serbian catalogue: it is a copy \
             and not a translation"
        );
    };

    // The bar's seven menus: their titles are the catalogue's keys, and the
    // English label is the bar's **identity** — the two must be the same text in
    // the English catalogue, or the parity table and the hit map would name a
    // title the catalogue does not draw.
    let mut bar_rows = 0usize;
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        assert_eq!(
            english.get(menu.key).map(String::as_str),
            Some(menu.label),
            "the `{}` menu's title is not its catalogue text",
            menu.label
        );
        for entry in menu.entries.iter() {
            check(entry.label_key);
            bar_rows += 1;
        }
    }
    assert_eq!(bar_rows, 42, "the bar's drop-downs hold 42 rows");

    // The context menu's ten tables: 77 rows, 52 distinct labels — a row that
    // appears in more than one table is one key with one sentence.
    let tables = [
        Rows::Terminal,
        Rows::Host,
        Rows::HostNoKey,
        Rows::FolderRotate,
        Rows::FolderInstall,
        Rows::TreeEmpty,
        Rows::SftpRow,
        Rows::SftpFileRow,
        Rows::SftpEmpty,
        Rows::Tab,
        Rows::Split,
    ];
    let mut context_rows = 0usize;
    let mut distinct = std::collections::BTreeSet::new();
    for table in tables {
        for item in table.items() {
            check(item.label_key);
            context_rows += 1;
            distinct.insert(item.label_key);
        }
    }
    assert_eq!(
        context_rows, 108,
        "the context menu's eleven tables hold 108 rows (the tunnel table is not one of the eleven walked here)"
    );
    assert_eq!(distinct.len(), 67, "108 rows name 67 distinct sentences");
}
