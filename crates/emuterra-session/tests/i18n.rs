//! The catalogue and the reader.
//!
//! The three claims of the task are the first three tests, and the rest are
//! the rules the reader holds beside them: the file on disk is the file the
//! program carries, a missing key says so, and the `auto` mode follows the
//! **environment**.

use std::path::Path;

use emuterra_session::i18n::{self, Catalogue, Translator};
use emuterra_session::Settings;

/// The catalogue file on disk, beside the crate.
fn catalogue_path(language: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/i18n")
        .join(format!("{}.ftl", language))
}

/// The environment a test hands to the reader: a fixed table, not the
/// machine's own.
fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + use<'a> {
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_string())
    }
}

#[test]
fn every_key_is_in_every_catalogue() {
    let english = i18n::builtin("en").expect("the English catalogue");
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        let missing: Vec<&str> = english
            .keys()
            .filter(|key| catalogue.get(key).is_none())
            .collect();
        assert!(
            missing.is_empty(),
            "the {} catalogue does not have {}",
            language,
            missing.join(", ")
        );
        let extra: Vec<&str> = catalogue
            .keys()
            .filter(|key| english.get(key).is_none())
            .collect();
        assert!(
            extra.is_empty(),
            "the {} catalogue has keys the English one does not: {}",
            language,
            extra.join(", ")
        );
    }
}

/// No sentence a person reads names a path of the source tree (`assets/i18n`), and the
/// Serbian update-channel hint is not the English one.
#[test]
fn no_user_sentence_names_a_developer_path_and_the_channel_hint_is_translated() {
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        for key in catalogue.keys() {
            let text = catalogue.get(key).unwrap_or_default();
            assert!(
                !text.contains("assets/i18n"),
                "{language}: {key} names a developer path: {text}"
            );
        }
    }
    let sr = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    let hint = sr.get("settings-doc-update-channel").expect("the hint");
    assert!(!hint.starts_with("Stable |"), "the hint is English: {hint}");
}

/// **No sentence a person reads carries a markup asterisk**.
///
/// The unified design system asks for the *words* and not the emphasis
/// marks: the window draws no italics and no bold in a sentence, so an
/// asterisk in the catalogue is a character the person reads — "*Record*" is
/// not a button name, it is a pair of stars around one.
///
/// ## Why a **name** may still carry one
///
/// Because `SSH_ASKPASS` is a **name**: the asterisks in it are the
/// protocol's, and the sentence that quotes it in backticks is right. So the
/// rule is about the asterisks **outside** the code spans.
///
/// The **rule** is the whole catalogue and not the one sentence that started
/// it: a catalogue that may carry an asterisk is a catalogue where the next
/// one will.
#[test]
fn no_user_sentence_carries_a_markup_asterisk() {
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        for key in catalogue.keys() {
            let text = catalogue.get(key).unwrap_or_default();
            let outside: String = text
                .split('`')
                .enumerate()
                .filter(|(index, _)| index % 2 == 0)
                .map(|(_, part)| part.to_string())
                .collect();
            assert!(
                !outside.contains('*'),
                "{language}: {key} carries a markup asterisk: {text}"
            );
        }
    }
}

#[test]
fn auto_follows_the_os_locale() {
    // The environment decides, and the order is the POSIX one.
    assert_eq!(
        i18n::detect_language(&env_of(&[("LC_ALL", "sr_RS.UTF-8")])),
        "sr-Latn"
    );
    assert_eq!(
        i18n::detect_language(&env_of(&[
            ("LC_MESSAGES", "sr_RS.UTF-8"),
            ("LANG", "en_US")
        ])),
        "sr-Latn"
    );
    assert_eq!(
        i18n::detect_language(&env_of(&[("LANG", "en_GB.UTF-8")])),
        "en"
    );
    // `LC_ALL` wins over the other two.
    assert_eq!(
        i18n::detect_language(&env_of(&[
            ("LC_ALL", "en_US.UTF-8"),
            ("LC_MESSAGES", "sr_RS.UTF-8"),
            ("LANG", "sr_RS.UTF-8"),
        ])),
        "en"
    );
    // Nothing set at all: English, and not a guess about the machine.
    assert_eq!(i18n::detect_language(&env_of(&[])), "en");
    // The `auto` **setting** is what asks for the environment.
    assert_eq!(
        i18n::resolve_language("auto", &env_of(&[("LANG", "sr_RS.UTF-8")])),
        "sr-Latn"
    );
    assert_eq!(
        i18n::resolve_language("en", &env_of(&[("LANG", "sr_RS.UTF-8")])),
        "en"
    );
}

#[test]
fn a_missing_key_falls_back_to_english_and_says_so() {
    let (english, _problems) = Catalogue::parse("only-english = the English text\n");
    let translator = Translator::from_catalogues("sr-Latn", Catalogue::default(), english);

    assert_eq!(translator.t("only-english"), "the English text");

    // …**and says so**: the key is recorded, and the note names it.
    assert_eq!(translator.fallback_keys(), vec!["only-english".to_string()]);
    let note = translator.fallback_note().expect("a note");
    assert!(
        note.contains("only-english"),
        "the note names the key: {}",
        note
    );
    assert!(
        note.contains("English"),
        "the note says what is shown: {}",
        note
    );

    // A key **no** catalogue has is the key itself, and the note says that too.
    assert_eq!(
        translator.t("no-catalogue-has-this"),
        "no-catalogue-has-this"
    );
    assert!(translator
        .fallback_note()
        .unwrap()
        .contains("no catalogue has"));

    // A catalogue that has everything says nothing.
    let complete = Translator::for_language("en");
    assert!(complete.fallback_note().is_none());
}

#[test]
fn the_embedded_catalogue_is_the_file_on_disk() {
    for language in i18n::LANGUAGES {
        let on_disk = std::fs::read_to_string(catalogue_path(language))
            .unwrap_or_else(|e| panic!("{}: {}", language, e));
        assert_eq!(
            i18n::builtin_text(language),
            Some(on_disk.as_str()),
            "the copy the program carries is not the file on disk — the file was edited \
             and the program was not rebuilt"
        );
    }
}

#[test]
fn the_tr_macro_reads_the_global_translator() {
    let (catalogue, _problems) = Catalogue::parse("a-key = the text\n");
    let (english, _problems) = Catalogue::parse("a-key = the English text\n");
    i18n::install(Translator::from_catalogues(
        "xx",
        catalogue,
        english.clone(),
    ));

    assert_eq!(emuterra_session::tr!("a-key"), "the text");

    // The placeholders are filled through the same macro.
    let (catalogue, _problems) = Catalogue::parse("greet = hello { $name }\n");
    i18n::install(Translator::from_catalogues(
        "xx",
        catalogue,
        english.clone(),
    ));
    assert_eq!(
        emuterra_session::tr!("greet", "name" => "web-1"),
        "hello web-1"
    );
}

#[test]
fn an_override_file_replaces_the_sentences_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sr-Latn.ftl"),
        "menu-sessions = Sessions (my own)\n",
    )
    .unwrap();

    let translator = Translator::with_overrides("sr-Latn", dir.path());
    assert_eq!(translator.t("menu-sessions"), "Sessions (my own)");
    // The sentences the override does not mention are still there.
    assert!(!translator.t("menu-help").is_empty());
}

/// **A broken override file is reported** — and the built-in sentence is
/// still used.
///
/// ## Why this matters
///
/// An override file is a file **a person wrote** to correct a translation.
/// A line they got wrong is a line they have to fix, and the reader cannot
/// use that line — but the file's other lines are still good and the
/// built-in sentence for the broken row is still there. So the reader must
/// do three things at once: use the good lines, keep the built-in sentence
/// for the broken one, and **say** that the line was broken.
///
/// The third one is what the reader used to skip: the problems were parsed
/// and thrown away, so a person whose correction did not happen never heard
/// about it.
#[test]
fn a_broken_override_is_reported_and_the_builtin_sentence_is_still_used() {
    let dir = tempfile::tempdir().unwrap();
    // The first line is good, the second one has no `=` and cannot be read.
    std::fs::write(
        dir.path().join("sr-Latn.ftl"),
        "menu-sessions = Sessions (my own)\nthis line has no equals sign\n",
    )
    .unwrap();

    let translator = Translator::with_overrides("sr-Latn", dir.path());

    // The **good** line is used.
    assert_eq!(translator.t("menu-sessions"), "Sessions (my own)");

    // The **broken** line did not take the built-in sentence away: the row it
    // was meant to correct still reads the shipped Serbian sentence.
    let built_in = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    assert_eq!(
        translator.t("menu-help"),
        built_in.get("menu-help").expect("the built-in row"),
        "a broken override took the built-in sentence away"
    );

    // And the **problem is reported**: the file and the line are named, so
    // the person knows what to fix.
    let problems = translator.problems();
    assert!(
        !problems.is_empty(),
        "a broken override was read and nothing was said about it"
    );
    let problem = &problems[0];
    assert_eq!(problem.line, 2, "the line the problem is on");
    assert!(
        problem.file.ends_with("sr-Latn.ftl"),
        "the problem names the file it is in: {:?}",
        problem.file
    );
    assert!(
        problem.text.contains("no `=`"),
        "the problem says what is wrong: {}",
        problem.text
    );

    // The same list is readable **without** a translator — the command line's
    // doctor asks the question about a machine it is not running the window
    // on.
    let read = Translator::override_problems("sr-Latn", dir.path());
    assert_eq!(read, problems, "the two answers are the same list");
}

/// **A clean override file raises nothing** — a person who wrote a good file
/// is not told about a file they did not break.
#[test]
fn a_clean_override_raises_no_problem() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("sr-Latn.ftl"),
        "menu-sessions = Sessions (my own)\n",
    )
    .unwrap();

    let translator = Translator::with_overrides("sr-Latn", dir.path());
    assert!(
        translator.problems().is_empty(),
        "a good file raised a problem: {:?}",
        translator.problems()
    );
    assert!(
        translator.problems_note().is_none(),
        "a good file raised a note"
    );
}

#[test]
fn the_language_of_the_settings_is_the_one_the_catalogue_speaks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "ui.language = \"sr-Latn\"\n").unwrap();
    let settings = Settings::load(&path).unwrap();
    // The **environment** of the test machine is not consulted: the setting
    // names a catalogue and the setting wins.
    assert_eq!(i18n::language_from_settings(&settings), "sr-Latn");
}

#[test]
fn an_invalid_language_is_refused_and_the_default_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "ui.language = \"klingon\"\n").unwrap();
    let settings = Settings::load(&path).unwrap();
    // The schema drops an unknown enum value with a warning and keeps the
    // default, so the program speaks English rather than nothing — and it
    // **says** that it refused the value.
    assert_eq!(
        settings.get_str("ui.language"),
        Some(i18n::DEFAULT_LANGUAGE)
    );
    assert!(
        !settings.warnings().is_empty(),
        "the refusal is said: {:?}",
        settings.warnings()
    );
}

#[test]
fn the_schema_names_the_two_catalogues_and_auto() {
    let spec = emuterra_session::defaults::SPECS
        .iter()
        .find(|s| s.key == "ui.language")
        .expect("the key is in the schema");
    assert_eq!(spec.allowed, Some(i18n::LANGUAGE_CHOICES));
    assert_eq!(spec.default, i18n::DEFAULT_LANGUAGE);
}

/// The **Rust** form of a placeholder is filled as well as the house one.
///
/// A row that has to be the sentence a `format!` wrote, byte for byte, writes
/// its placeholder the Rust way (`Close {name}`); a row that is free to be
/// written the house way writes `{ $name }`. Both are filled.
#[test]
fn the_rust_form_of_a_placeholder_is_filled() {
    let (catalogue, problems) = Catalogue::parse("greet = Close {name}\n");
    assert!(problems.is_empty());
    let translator = Translator::from_catalogues("en", catalogue, Catalogue::default());

    assert_eq!(
        translator.t_with("greet", &[("name", "ssh-1")]),
        "Close ssh-1",
        "the Rust form of the placeholder is not filled"
    );
    assert_eq!(
        translator.t_with("greet", &[("name", "ssh-1"), ("names", "a, b")]),
        "Close ssh-1",
        "a longer name filled a shorter one's placeholder"
    );
}

/// The **plural category** of a count is the catalogue's own rule.
///
/// The rule is a row of the catalogue (`plural.rule`), so a language counts
/// the way its rule says and not the way the window's arithmetic says.
#[test]
fn the_plural_category_is_the_catalogues_own_rule() {
    use i18n::PluralCategory;

    // The shipped Serbian catalogue: one, two to four, five and more.
    let translator = Translator::for_language("sr-Latn");
    assert_eq!(translator.plural_category(1), PluralCategory::One);
    assert_eq!(translator.plural_category(2), PluralCategory::Few);
    assert_eq!(translator.plural_category(4), PluralCategory::Few);
    assert_eq!(translator.plural_category(5), PluralCategory::Many);
    assert_eq!(translator.plural_category(21), PluralCategory::Many);
    assert_eq!(
        translator.plural_category(0),
        PluralCategory::Many,
        "a count no category covers is *many*"
    );

    // A catalogue that counts differently says so in its own row.
    let (catalogue, problems) = Catalogue::parse("plural.rule = one=1;many=2+\n");
    assert!(problems.is_empty());
    let translator = Translator::from_catalogues("xx", catalogue, Catalogue::default());
    assert_eq!(translator.plural_category(1), PluralCategory::One);
    assert_eq!(
        translator.plural_category(2),
        PluralCategory::Many,
        "the rule of the catalogue decided, and not the Serbian one"
    );

    // A catalogue with no rule at all counts everything as *many* — the
    // category that says "not one".
    let translator = Translator::from_catalogues("xx", Catalogue::default(), Catalogue::default());
    assert_eq!(translator.plural_category(1), PluralCategory::Many);

    // And the global door reads the translator that is installed.
    i18n::install(Translator::for_language("sr-Latn"));
    assert_eq!(i18n::plural_category(2), PluralCategory::Few);
}

/// The **shipped** catalogues carry the plural rule, and the same key in both.
#[test]
fn both_catalogues_carry_the_plural_rule() {
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        let rule = catalogue
            .get(i18n::PLURAL_RULE_KEY)
            .unwrap_or_else(|| panic!("{language}: the catalogue has no plural rule"));
        assert!(
            rule.contains("one=") && rule.contains("many="),
            "{language}: the rule names no category: {rule}"
        );
    }
}

/// **Every setting has a description row in both catalogues**, and the English
/// row is the schema's `Spec.doc` word for word.
#[test]
fn every_setting_has_a_description_row_and_english_is_the_schema_doc() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    for spec in emuterra_session::defaults::SPECS {
        let id = format!("settings-doc-{}", spec.key.replace('.', "-"));
        assert_eq!(
            english.get(&id),
            Some(spec.doc),
            "the English row `{id}` is not `Spec.doc`"
        );
        let sr = serbian
            .get(&id)
            .unwrap_or_else(|| panic!("`{id}` is not in the Serbian catalogue"));
        assert!(!sr.trim().is_empty(), "`{id}` is empty in Serbian");
    }
}

/// **A description is a sentence**: it starts with a capital letter (or a
/// non-letter such as a back-tick) and ends with a full stop, in both catalogues
/// and in the schema (`ci/capitalise-descriptions.py` is the one rule).
#[test]
fn every_description_is_a_sentence() {
    let check = |where_: &str, id: &str, text: &str| {
        let first = text.chars().next().expect("a description is not empty");
        assert!(
            !first.is_lowercase(),
            "{where_}: `{id}` starts with a lower-case letter: {text}"
        );
        assert!(
            text.ends_with(['.', '!', '?']),
            "{where_}: `{id}` does not end with a full stop: {text}"
        );
    };
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        for spec in emuterra_session::defaults::SPECS {
            let id = format!("settings-doc-{}", spec.key.replace('.', "-"));
            if let Some(text) = catalogue.get(&id) {
                check(language, &id, text);
            }
        }
    }
    for spec in emuterra_session::defaults::SPECS {
        check("Spec.doc", spec.key, spec.doc);
    }
}

// ---------------------------------------------------------------------------
// The structure of the catalogues. The sentence-guessing scanner that used to
// live in `crates/emuterra-ui/tests` is gone: the pseudo-locale gate
// (`crates/emuterra-ui/tests/pseudo_locale.rs`) judges what is drawn, and
// these tests judge the files.
// ---------------------------------------------------------------------------

/// The placeholders of a value: every `{ ... }` expression, trimmed, sorted.
fn placeholders(value: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = value;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                found.push(after[..close].trim().to_string());
                rest = &after[close + 1..];
            }
            None => break,
        }
    }
    found.sort();
    found
}

#[test]
fn a_catalogue_has_no_duplicate_key_and_no_unreadable_line() {
    for language in i18n::LANGUAGES {
        let text = i18n::builtin_text(language).expect("a shipped catalogue");
        let (_, problems) = Catalogue::parse(text);
        let lines: Vec<String> = problems
            .iter()
            .map(|p| format!("{language}.ftl:{}: {}", p.line, p.text))
            .collect();
        assert!(lines.is_empty(), "{}", lines.join("\n"));
    }
}

#[test]
fn the_placeholders_of_a_key_agree_between_the_catalogues() {
    let english = i18n::builtin("en").expect("the English catalogue");
    for language in i18n::LANGUAGES {
        let catalogue = i18n::builtin(language).expect("a shipped catalogue");
        let mut differ = Vec::new();
        for key in english.keys() {
            let (Some(en), Some(other)) = (english.get(key), catalogue.get(key)) else {
                continue;
            };
            if placeholders(en) != placeholders(other) {
                differ.push(format!(
                    "{key}: {:?} vs {:?}",
                    placeholders(en),
                    placeholders(other)
                ));
            }
        }
        assert!(
            differ.is_empty(),
            "the {language} catalogue's placeholders differ from English:\n{}",
            differ.join("\n")
        );
    }
}

/// Keys built at run time (`format!("{prefix}-{name}")`), which no source
/// names whole. Each prefix covers every key that starts with it, and the test
/// below asserts that some source still writes the prefix, so the list cannot
/// outlive the code that needs it.
///
/// * `settings-label-` / `settings-doc-` — one row per setting, spelled from the
///   setting's key (`crates/emuterra-ui/src/setting_labels.rs`); the test below
///   also asserts that every such row names a setting that still exists.
/// * `key-batch-dialog.operation-` — the operation's own word
///   (`crates/emuterra-ui/src/key_batch_dialog.rs`, `operation-{}`).
/// * `settings-page.category-` / `settings-page.group-` — the Settings page's
///   categories and boxes, spelled from their identifiers
///   (`crates/emuterra-ui/src/settings_page.rs`, `setting_labels.rs`).
/// * `export-summary.hosts-` / `export-summary.passwords-` /
///   `export-summary.folders-` / `export-summary.empty-folders-` /
///   `export-summary.note-aliases-` — the **counted** rows of the *Export
///   sessions* summary, spelled from the count's category
///   (`crates/emuterra-session/src/exporters/mod.rs`).
const DYNAMIC_PREFIXES: &[&str] = &[
    // The **command line's** keys are built from the command's place in the
    // tree (`command.<command path>.about`, `command.<command path>.<flag>.help`) —
    // `crates/emuterra-cli/src/i18n.rs` composes them, so no source names
    // them one by one.
    "command.",
    "settings-page.category-",
    "settings-page.group-",
    "settings-label-",
    "settings-doc-",
    "settings-value-",
    "key-batch-dialog.operation-",
    "keybind-label-",
    "export-summary.hosts-",
    "export-summary.passwords-",
    "export-summary.folders-",
    "export-summary.empty-folders-",
    "export-summary.note-aliases-",
];

/// Every `.rs`, `.toml`, `.json` and `.md`-free source the keys can be read
/// from: `crates/*/src`, `crates/*/tests` and `assets` (the catalogues
/// themselves excluded).
fn source_texts() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) == Some("ftl") {
                continue;
            }
            if path.ends_with("tests/i18n.rs")
                && path.to_string_lossy().contains("emuterra-session")
            {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string(), text));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out = Vec::new();
    walk(&root.join("assets"), &mut out);
    if let Ok(crates) = std::fs::read_dir(root.join("crates")) {
        for krate in crates.flatten() {
            walk(&krate.path().join("src"), &mut out);
            walk(&krate.path().join("tests"), &mut out);
        }
    }
    out
}

/// The names a source mentions: every run of `[A-Za-z0-9_.-]`, with the
/// full-stop and hyphen cut from its ends.
fn tokens(text: &str) -> std::collections::HashSet<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'))
        .map(|t| t.trim_matches(|c| c == '.' || c == '-'))
        .filter(|t| !t.is_empty())
        .collect()
}

/// The **code** of a file — the part before its test module.
///
/// A file's `#[cfg(test)]` module holds **fixtures**: the keys it reads are
/// made up for the test, and a fixture is not a key the program looks for.
/// The marker is where the test module starts, and the test module is the
/// **last** thing in a file — the convention every file of the workspace
/// follows.
fn code_of(text: &str) -> &str {
    let Some(at) = text.find("#[cfg(test)]") else {
        return text;
    };
    let after = text[at..]
        .trim_start()
        .trim_start_matches("#[cfg(test)]")
        .trim_start();
    if after.starts_with("mod ")
        || after.starts_with("pub mod ")
        || after.starts_with("pub(crate) mod ")
    {
        return &text[..at];
    }
    text
}

/// The catalogue keys a **source** reads — the string literals the reading
/// calls hold.
///
/// The readers are the ones the program reads a catalogue through: the
/// `tr!` macro of the window and the `translate` family of the session, and
/// the command line's own `t` family. A call that is not one of them is not a
/// read of the catalogue.
const READERS: &[&str] = &[
    "tr!",
    "translate",
    "translate_with",
    "translate_counted_with",
    "t",
    "t_with",
    "t_counted",
    "t_word",
];

/// The keys the **sources** of the workspace read, and the file each was read
/// in.
///
/// The **comment** is cut before the scan: the code's own documentation
/// mentions keys without reading them, and a key in a comment is not a key
/// the program looks for.
fn read_keys(text: &str) -> std::collections::HashSet<String> {
    let mut keys = std::collections::HashSet::new();
    for line in text.lines() {
        let code = match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        };
        let chars: Vec<(usize, char)> = code.char_indices().collect();
        for index in 0..chars.len() {
            if chars[index].1 != '(' {
                continue;
            }
            // The name is the run of characters before the parenthesis: the
            // reader is `tr!` or `t_with`, and the name has to stand on its
            // own, so `format!` is not a `t`.
            let mut start = index;
            while start > 0 {
                let ch = chars[start - 1].1;
                if ch.is_alphanumeric() || ch == '_' || ch == '!' {
                    start -= 1;
                } else {
                    break;
                }
            }
            let name: String = chars[start..index].iter().map(|(_, ch)| *ch).collect();
            if !READERS.contains(&name.as_str()) {
                continue;
            }
            // The name has to start the call: nothing may be glued to it.
            if start > 0 {
                let before = chars[start - 1].1;
                if before.is_alphanumeric() || before == '_' || before == '!' {
                    continue;
                }
            }
            // The literal is the string right after the parenthesis.
            let mut at = index + 1;
            while at < chars.len() && chars[at].1.is_whitespace() {
                at += 1;
            }
            if at >= chars.len() || chars[at].1 != '"' {
                continue;
            }
            at += 1;
            let mut literal = String::new();
            while at < chars.len() && chars[at].1 != '"' {
                literal.push(chars[at].1);
                at += 1;
            }
            if literal.is_empty()
                || !literal
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
            {
                continue;
            }
            keys.insert(literal);
        }
    }
    keys
}

/// **Every key a source reads is in both catalogues**.
///
/// The other direction has a gate — `no_catalogue_row_is_an_orphan` says that
/// no row is unread. This one says the opposite: a key the program **reads**
/// is in the catalogue, in **both** languages.
///
/// A key that no catalogue has is shown as the key itself: a screen reader
/// announces *"a11y.scroll"*, and a person reads a key where a sentence
/// should be. That is how the window's scrollbar lost its name — the row was
/// never written, and nothing said so.
#[test]
fn every_key_a_source_reads_is_in_both_catalogues() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut sources: Vec<(String, String)> = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string(), text));
            }
        }
    }
    if let Ok(crates) = std::fs::read_dir(root.join("crates")) {
        for krate in crates.flatten() {
            walk(&krate.path().join("src"), &mut sources);
        }
    }
    assert!(!sources.is_empty(), "the scan found no source at all");
    let mut missing: Vec<String> = Vec::new();
    for (file, text) in &sources {
        for key in read_keys(code_of(text)) {
            if english.get(&key).is_none() || serbian.get(&key).is_none() {
                missing.push(format!("{file}: {key}"));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} key(s) a source reads are in no catalogue (write the row in both \
         catalogues, or the key is not a catalogue key):\n{}",
        missing.len(),
        missing.join("\n")
    );
}

/// The rows of a catalogue that **nobody** reads.
fn orphan_rows<'a>(
    catalogue: &[&'a str],
    mentioned: &std::collections::HashSet<String>,
) -> Vec<&'a str> {
    catalogue
        .iter()
        .copied()
        .filter(|key| {
            !mentioned.contains(*key) && !DYNAMIC_PREFIXES.iter().any(|p| key.starts_with(p))
        })
        .collect()
}

#[test]
fn a_key_no_source_reads_is_an_orphan() {
    let mentioned: std::collections::HashSet<String> =
        std::iter::once("read.key".to_string()).collect();
    assert_eq!(
        orphan_rows(&["unread.key", "read.key"], &mentioned),
        vec!["unread.key"]
    );
}

#[test]
fn no_catalogue_row_is_an_orphan() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let sources = source_texts();
    let mut mentioned: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (_, text) in &sources {
        mentioned.extend(tokens(text).into_iter().map(|token| token.to_string()));
    }
    let catalogue: Vec<&str> = english.keys().collect();
    let orphans = orphan_rows(&catalogue, &mentioned);
    assert!(
        orphans.is_empty(),
        "{} catalogue row(s) no source reads (delete them from both catalogues, or \
         add the prefix that builds them to DYNAMIC_PREFIXES):\n{}",
        orphans.len(),
        orphans.join("\n")
    );
}

#[test]
fn every_dynamic_prefix_is_written_by_some_source() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let sources = source_texts();
    for prefix in DYNAMIC_PREFIXES {
        assert!(
            sources.iter().any(|(_, text)| text.contains(prefix)),
            "no source writes the dynamic prefix `{prefix}`"
        );
        assert!(
            english.keys().any(|key| key.starts_with(prefix)),
            "no catalogue key starts with `{prefix}`"
        );
    }
}

#[test]
fn every_setting_row_names_a_setting_that_exists() {
    let english = i18n::builtin("en").expect("the English catalogue");
    let mut expected = std::collections::HashSet::new();
    for spec in emuterra_session::defaults::SPECS {
        let tail = spec.key.replace('.', "-");
        expected.insert(format!("settings-label-{tail}"));
        expected.insert(format!("settings-doc-{tail}"));
    }
    let stale: Vec<&str> = english
        .keys()
        .filter(|key| {
            (key.starts_with("settings-label-") || key.starts_with("settings-doc-"))
                && !expected.contains(*key)
        })
        .collect();
    assert!(
        stale.is_empty(),
        "rows of settings that are gone: {}",
        stale.join(", ")
    );
}

/// **One name per feature**: the tunnels feature is
/// *Tunnels* and the notices feature is *Licenses*, on every surface. The
/// retired terms must not come back into a sentence of either catalogue.
#[test]
fn the_retired_feature_names_are_not_in_the_catalogues() {
    let retired = [
        (
            "en",
            ["tunneling", "tunnelling", "port forwarding", "licence"].as_slice(),
        ),
        (
            "sr-Latn",
            ["tunelovanje", "prosleđivanje portova"].as_slice(),
        ),
    ];
    for (language, terms) in retired {
        let text = std::fs::read_to_string(catalogue_path(language)).expect("the catalogue");
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.to_lowercase();
            for term in terms {
                assert!(
                    !value.contains(term),
                    "{language}: `{}` still uses the retired term `{term}`",
                    key.trim()
                );
            }
        }
    }
}

/// The Serbian catalogue's **glossary**: a command shell is a **shell**.
///
/// The word the catalogue used was the literal translation of the English
/// *shell* — *"školjka"*, a seashell — and a person reading *"Prosleđeno u
/// školjku"* (forwarded into a seashell) learns nothing about where the text
/// went. The catalogue already says *shell* where it speaks of the shell
/// integration, and these rows now say the same word.
///
/// The rows are named one by one: the check is about **these** sentences, and
/// a blanket rule over the whole file would fail on a row that is being
/// written at the same time.
#[test]
fn the_serbian_catalogue_calls_the_shell_a_shell() {
    let sr = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    for key in [
        "syntax-preset.unix-shell",
        "paste-dialog.check.pipe-to-shell",
        "settings-page.category-shell",
        "settings-page.group-shell-shell",
        "drop.local-pane",
        "status.local-shell-failed",
    ] {
        let text = sr
            .get(key)
            .unwrap_or_else(|| panic!("the Serbian catalogue has no {key}"));
        assert!(
            !text.to_lowercase().contains("školjka"),
            "{key} calls the shell a seashell: {text}"
        );
        assert!(
            text.to_lowercase().contains("shell"),
            "{key} does not say what it is about: {text}"
        );
    }
}

/// The catalogue read the **plain way**, and the reader of the program must
/// agree with it.
///
/// ## Why a second reader
///
/// Because a test that asks the program whether the program is right asks
/// nothing. The reader of the program was rewritten, and a rewrite of the
/// reader needs a **witness** that is not the reader.
///
/// The witness is deliberately plain: a message is a column-0 `key = value`
/// line and the indented lines under it, and a blank line between two of them
/// is a paragraph break. It is the format the file's own header describes.
fn plain_catalogue(text: &str) -> std::collections::BTreeMap<String, String> {
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let mut out: std::collections::BTreeMap<String, String> = Default::default();
    let mut key: Option<String> = None;
    let mut value = String::new();
    let mut paragraph_break = false;
    for (index, line) in lines.iter().enumerate() {
        // A **comment** starts in the first column.
        if !line.starts_with(char::is_whitespace) && line.trim_start().starts_with('#') {
            continue;
        }
        if line.trim().is_empty() {
            // A blank line is a **paragraph break** when the message continues
            // after it, and a separator when it does not.
            let next = lines[index + 1..]
                .iter()
                .find(|next| !next.trim().is_empty());
            if let (Some(_), Some(next)) = (&key, next) {
                if next.starts_with(char::is_whitespace)
                    && !(next.trim().starts_with('.') && next.contains('='))
                {
                    paragraph_break = true;
                }
            }
            continue;
        }
        if line.starts_with(char::is_whitespace) {
            let trimmed = line.trim();
            if trimmed.starts_with('.') && trimmed.contains('=') {
                // An **attribute** belongs to the message above it.
                let attribute = trimmed
                    .split_once('=')
                    .map(|(left, _)| left.trim())
                    .unwrap_or_default()
                    .trim_start_matches('.');
                if let Some(owner) = &key {
                    let attribute_value = trimmed
                        .split_once('=')
                        .map(|(_, right)| right.trim())
                        .unwrap_or("");
                    out.insert(format!("{owner}.{attribute}"), attribute_value.to_string());
                }
                continue;
            }
            if key.is_some() {
                if paragraph_break {
                    value.push('\n');
                }
                paragraph_break = false;
                if !value.is_empty() {
                    value.push('\n');
                }
                value.push_str(trimmed);
            }
            continue;
        }
        // A **message**.
        if let Some(previous) = key.take() {
            out.insert(previous, std::mem::take(&mut value));
        }
        let (left, right) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("a message line has an `=`: {line}"));
        key = Some(left.trim().to_string());
        value = right.trim().to_string();
        paragraph_break = false;
    }
    if let Some(last) = key {
        out.insert(last, value);
    }
    out
}

#[test]
fn the_reader_agrees_with_a_plain_reading_of_the_shipped_catalogue() {
    for language in i18n::LANGUAGES {
        let text = i18n::builtin_text(language).expect("a shipped catalogue");
        let plain = plain_catalogue(text);
        let catalogue = i18n::builtin(language).expect("the catalogue");
        let mut wrong: Vec<String> = Vec::new();
        for (key, expected) in &plain {
            match catalogue.get(key) {
                Some(actual) if actual == expected => {}
                Some(actual) => wrong.push(format!("{key}: {actual:?} != {expected:?}")),
                None => wrong.push(format!("{key}: missing")),
            }
        }
        assert!(
            wrong.is_empty(),
            "the reader of {language} and the plain reading of the file disagree:\n{}",
            wrong.join("\n")
        );
        let extra: Vec<&str> = catalogue
            .keys()
            .filter(|key| !plain.contains_key(*key))
            .collect();
        assert!(
            extra.is_empty(),
            "the reader of {language} holds keys the file does not: {extra:?}"
        );
    }
}

/// **One ellipsis.** A label that opens a dialog ends in the typographic
/// ellipsis `…` (U+2026), never three full stops, in every catalogue.
/// Command syntax inside backticks and argument notation (`LOCAL...`) is
/// exempt: it is what a person types, not a label.
#[test]
fn every_label_uses_one_ellipsis() {
    for language in ["en", "sr-Latn"] {
        let text = std::fs::read_to_string(catalogue_path(language)).expect("the catalogue reads");
        let offenders: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("..."))
            .filter(|line| !line.contains('`'))
            .filter(|line| !line.contains("LOCAL...") && !line.contains("REMOTE..."))
            .collect();
        assert!(
            offenders.is_empty(),
            "{language}: three full stops where the ellipsis belongs: {offenders:#?}"
        );
    }
}
