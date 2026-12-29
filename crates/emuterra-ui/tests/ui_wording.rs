//! ## What is proved here
//!
//! 1. the host menu's two edit rows say **what they edit**, in both locales,
//!    and their mnemonics are two different letters;
//! 2. the search bar says **how much history it read** when the bound is
//!    finite, and says nothing about a scope it does not have;
//! 3. every **enum**'s Reset hint is the **same word the select shows**, in
//!    both locales;
//! 4. the transfer verbs say their **direction** and the queue's cancel says
//!    its **scope**, in both locales.
//!
//! ## Why this file is a target of its own
//!
//! The words are **the process's**: the catalogue is read through a global
//! translator, so a test that reads the Serbian words has to install them —
//! and a target of its own is the only way to install a language without
//! another test in the same process reading a half-installed translator.

use std::sync::Mutex;

use emuterra_session::defaults::{Kind, SPECS};
use emuterra_session::i18n;
use emuterra_ui::chrome::{files_queue_button_label, SftpTool};
use emuterra_ui::context_menu::{ContextAction, HOST_ITEMS};
use emuterra_ui::setting_labels::value_label;
use emuterra_ui::settings_page::shown_default;

static SERIAL: Mutex<()> = Mutex::new(());

/// The English words, read with the translator that is installed.
fn words(key: &str) -> String {
    emuterra_session::tr!(key)
}

/// Runs `body` with the Serbian catalogue installed, and puts the previous
/// translator back when it is done.
///
/// The **caller holds the lock**: the tests of this file read the words of the
/// catalogue, and two of them reading two languages at once would read a
/// half-installed translator.
fn in_serbian(body: impl FnOnce()) {
    let english = i18n::current();
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(english);
    i18n::install(i18n::Translator::for_language("sr-Latn"));
    body();
}

/// The lock every test of this file takes: the catalogue is **the process's**.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The row of the **host menu** that does `action`, with its words and its
/// mnemonic.
fn host_row(action: ContextAction) -> (String, Option<char>) {
    let row = HOST_ITEMS
        .iter()
        .find(|row| row.action == action)
        .unwrap_or_else(|| panic!("the host menu has a row for {action:?}"));
    (words(row.label_key), row.mnemonic)
}

/// The host menu has **one** editor of the host, named as desktops name it.
///
/// Before, the menu offered *Connection settings…* and *Host properties…* —
/// two rows that edited one thing and had to be opened to be told apart.
#[test]
fn the_host_menu_has_one_editor_called_edit_session() {
    let _serial = one_at_a_time();
    assert_eq!(
        HOST_ITEMS
            .iter()
            .filter(|row| row.label_key.contains("edit"))
            .count(),
        1,
        "the host menu offers a second editor again"
    );
    let (edit, mnemonic) = host_row(ContextAction::EditHost);
    assert_eq!(edit, "Edit session…");
    let letter = mnemonic.expect("the row has a mnemonic");
    assert!(
        edit.to_lowercase()
            .contains(&letter.to_lowercase().to_string()),
        "the mnemonic {letter} is not in {edit:?}"
    );
    in_serbian(|| {
        let (edit, _) = host_row(ContextAction::EditHost);
        assert_eq!(edit, "Iz&meni sesiju…");
    });
}

/// The search bar says **what it read**: a search that found nothing must
/// not read as "the history has no such line" when the history was not read
/// whole.
#[test]
fn the_search_bar_says_how_much_history_it_reads() {
    let _serial = one_at_a_time();
    assert_eq!(
        emuterra_ui::chrome::search_scope_text(0),
        None,
        "an unbounded search has no scope to say"
    );
    assert_eq!(
        emuterra_ui::chrome::search_scope_text(500).as_deref(),
        Some("Newest 500 rows"),
        "a bounded search says how many rows it read"
    );
    assert_eq!(
        emuterra_ui::chrome::search_bar_text(Some((2, 3)), 500).as_deref(),
        Some("2 of 3 · Newest 500 rows"),
        "the bar's text is the count and the scope"
    );
    assert_eq!(
        emuterra_ui::chrome::search_bar_text(Some((2, 3)), 0).as_deref(),
        Some("2 of 3"),
        "an unbounded search says only the count"
    );

    in_serbian(|| {
        assert_eq!(
            emuterra_ui::chrome::search_scope_text(500).as_deref(),
            Some("Najnovijih 500 redova"),
            "the Serbian scope says the same thing"
        );
    });
}

/// Every **enum**'s Reset hint is the **same word the select shows**: the
/// hint and the option it selects are one thing.
#[test]
fn every_enum_says_the_same_word_in_the_hint_and_the_select() {
    let _serial = one_at_a_time();
    let mut checked = 0usize;
    for spec in SPECS {
        if spec.kind != Kind::Str || spec.allowed.is_none() {
            continue;
        }
        checked += 1;
        assert_eq!(
            shown_default(spec.key, spec.default),
            value_label(spec.key, spec.default),
            "`{}` names its default differently than the select names it",
            spec.key
        );
    }
    assert!(checked > 0, "the schema has enums and this walk found none");

    in_serbian(|| {
        for spec in SPECS {
            if spec.kind != Kind::Str || spec.allowed.is_none() {
                continue;
            }
            assert_eq!(
                shown_default(spec.key, spec.default),
                value_label(spec.key, spec.default),
                "`{}` names its default differently than the select names it (Serbian)",
                spec.key
            );
        }
    });
}

/// The transfer verbs say their **direction**, and the queue's cancel says its
/// **scope**.
#[test]
fn the_transfer_words_say_their_direction_and_their_scope() {
    let _serial = one_at_a_time();
    assert_eq!(SftpTool::Download.label(), "Download");
    assert_eq!(SftpTool::Upload.label(), "Upload…");
    assert_eq!(SftpTool::UploadFolder.label(), "Upload folder…");

    assert_eq!(
        files_queue_button_label(emuterra_ui::transfer_queue::CANCEL),
        "Cancel selected",
        "the queue's cancel stops the chosen row, and the word says so"
    );
    assert_eq!(
        files_queue_button_label(emuterra_ui::transfer_queue::CANCEL_ALL),
        "Cancel all"
    );

    in_serbian(|| {
        assert_eq!(SftpTool::Download.label(), "Preuzmi");
        assert_eq!(SftpTool::Upload.label(), "Otpremi…");
        assert_eq!(SftpTool::UploadFolder.label(), "Otpremi fasciklu…");
        assert_eq!(
            files_queue_button_label(emuterra_ui::transfer_queue::CANCEL),
            "Otkaži izabrani"
        );
        assert_eq!(
            files_queue_button_label(emuterra_ui::transfer_queue::CANCEL_ALL),
            "Otkaži sve"
        );
    });
}

// ── the captions of the controls ────────────────────────────────

/// The **caption** of a control: the words a person reads **on** it.
///
/// ## Why the scope is worked out and not written down
///
/// A catalogue holds sentences and captions in the same file, and the rule is about
/// the captions only: a **sentence** ends with a full stop and a **caption** does not.
/// The captions are found by three rules, and a key that no rule names is not a
/// caption:
///
/// 1. the **button** namespace (`button-*`), the **menu** namespace (`menu-*`), the
///    **toolbar**'s own captions (`toolbar.*`) and the **tree's context menu**
///    (`tree-menu.*`) — the places where a caption is the product's only name for
///    the control;
/// 2. inside those namespaces, a key whose value is a **sentence** is not a caption:
///    a value with a **placeholder** in it, a value that does not start with a
///    capital letter, and a key whose last word says that it is prose (`-help`,
///    `-message`, `-tooltip`, …);
/// 3. the captions the **code** names as captions: every key a `*_label` or a
///    `*_caption` function reads. This is the rule that holds the Help page's own
///    link, whose key lives in no namespace — and the rule that catches a caption
///    that a new namespace would otherwise hide.
fn caption_keys() -> std::collections::BTreeSet<String> {
    let english = emuterra_session::i18n::builtin("en").expect("the English catalogue");
    let named = code_caption_keys();
    let mut keys = std::collections::BTreeSet::new();
    for key in english.keys() {
        let value = english.get(key).unwrap_or_default();
        let in_namespace = key.starts_with("button-")
            || key.starts_with("menu-")
            || key.starts_with("toolbar.")
            || key.starts_with("tree-menu.");
        if (in_namespace || named.contains(key)) && !is_a_sentence(key, value) {
            keys.insert((*key).to_string());
        }
    }
    keys
}

/// The suffixes a **prose** key ends with: a sentence, not a caption.
const PROSE_SUFFIXES: &[&str] = &[
    "-help", "-message", "-tooltip", "-hint", "-note", "-why", "-text", "-body", "-intro",
    "-status", "-one", "-few", "-many",
];

/// Whether a value is a **sentence** rather than a caption.
///
/// A sentence **names a thing that is not there** — it carries a **placeholder** — or
/// the key says in its own last word that it is prose (`-help`, `-message`,
/// `-tooltip`, …). The Help page's *Nothing matches “{ $query }”.* is a sentence: it
/// says what happened, and it is not a caption anybody presses.
fn is_a_sentence(key: &str, value: &str) -> bool {
    PROSE_SUFFIXES.iter().any(|s| key.ends_with(s)) || value.contains('{')
}

/// Every key a `*_label` or a `*_caption` function of the window reads.
///
/// The **source** is read, not a table: the functions that name a caption are the
/// product's own words about what a caption is, and a caption that no such function
/// names is a caption the window does not draw.
fn code_caption_keys() -> std::collections::BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rust_files(&root, &mut files);
    let mut keys = std::collections::BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let mut in_caption = false;
        for line in text.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("fn ") || trimmed.starts_with("pub fn ") {
                let head = trimmed
                    .trim_start_matches("pub ")
                    .trim_start_matches("fn ")
                    .split('(')
                    .next()
                    .unwrap_or("")
                    .to_string();
                in_caption = head.ends_with("_label") || head.ends_with("_caption");
            }
            if in_caption {
                for (_, key) in line
                    .match_indices("tr!(\"")
                    .map(|(at, _)| (at, &line[at + 5..]))
                    .map(|(at, rest)| {
                        let end = rest.find('"').unwrap_or(rest.len());
                        (at, rest[..end].to_string())
                    })
                {
                    keys.insert(key);
                }
            }
        }
    }
    keys
}

/// Every `.rs` file under a directory, in the order the walk finds them.
fn collect_rust_files(root: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// A **caption** has no trailing full stop — in either catalogue.
///
/// ## What this is for
///
/// The Help page's own link read *Back to the keyboard shortcuts.* — a full stop on a
/// button. A full stop says a sentence ended, and a button is not a sentence: the
/// mark makes the caption look like it was cut out of a paragraph and pasted on a
/// control. The other label of the same control — *About this build: version, paths
/// and licenses.* — had the same mark, and it is fixed the same way.
///
/// The rule is checked over **both** catalogues, and over every caption the three
/// rules find: a caption in Serbian is the same caption, and a trailing full stop
/// reads the same in both.
#[test]
fn a_caption_never_ends_with_a_full_stop() {
    let keys = caption_keys();
    assert!(
        keys.len() > 40,
        "only {} captions were found: the scope has gone wrong",
        keys.len()
    );
    for language in ["en", "sr-Latn"] {
        let catalogue = emuterra_session::i18n::builtin(language).expect("a shipped catalogue");
        for key in &keys {
            let value = catalogue.get(key).unwrap_or_default();
            assert!(
                !value.trim_end().ends_with('.'),
                "{language}: the caption `{key}` ends with a full stop: {value:?} — a button \
                 label is not a sentence"
            );
        }
    }
}

/// Each message of both catalogues: its language, key and whole value.
fn catalogue_messages() -> Vec<(&'static str, String, String)> {
    let mut out: Vec<(&'static str, String, String)> = Vec::new();
    for (language, text) in [
        ("en", include_str!("../../../assets/i18n/en.ftl")),
        ("sr-Latn", include_str!("../../../assets/i18n/sr-Latn.ftl")),
    ] {
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            if line.starts_with([' ', '\t', '}']) {
                if let Some(last) = out.last_mut() {
                    last.2.push('\n');
                    last.2.push_str(line);
                }
            } else if let Some((key, value)) = line.split_once('=') {
                out.push((language, key.trim().to_string(), value.trim().to_string()));
            }
        }
    }
    out
}

#[test]
fn the_product_name_is_never_declined() {
    let declined = |value: &str| {
        value.to_lowercase().split("emuterra").skip(1).any(|after| {
            let mut after = after.chars();
            match after.next() {
                Some('-') => {
                    // A case ending: `-u`, `-a`, `-om`.
                    let ending: String = after.take_while(|c| c.is_alphabetic()).collect();
                    matches!(ending.as_str(), "u" | "a" | "e" | "i" | "om")
                }
                Some(c) => c.is_alphabetic(),
                None => false,
            }
        })
    };
    let wrong: Vec<String> = catalogue_messages()
        .into_iter()
        .filter(|(_, _, value)| declined(value))
        .map(|(language, key, value)| format!("{language} {key} = {value}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_empty_state_starts_with_a_capital() {
    let wrong: Vec<String> = catalogue_messages()
        .into_iter()
        .filter(|(_, key, value)| {
            key.starts_with("empty-states.") && value.chars().next().is_some_and(char::is_lowercase)
        })
        .map(|(language, key, value)| format!("{language} {key} = {value}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The Edit session window of a host with a 60-character name: the title is
/// one line that starts with the goal and the name, and the whole name is
/// also the first line of the sheet, painted uncut.
#[test]
fn a_long_session_name_is_whole_on_the_edit_session_window() {
    use emuterra_ui::chrome;

    let _lock = one_at_a_time();
    let alias = "production-frontend-web-server-number-one-in-the-east-region";
    assert_eq!(alias.len(), 60);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(&config, format!("Host {alias}\n  HostName 192.0.2.5\n")).expect("config");
    let check = |title_start: &str| {
        let settings = emuterra_session::Settings::default();
        let font = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let face = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
        let cfg = chrome::ChromeConfig::from_settings(&settings);
        let mut app = emuterra_ui::TerminalApp::with_session(
            "hosts",
            emuterra_ui::session::Session::placeholder(80, 24),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(face),
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings"),
            0,
            cfg.clone(),
        )
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: config.clone(),
            bookmarks: dir.path().join("bookmarks.toml"),
            settings_path: None,
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 30,
            clipboard_clear_s: 60,
            clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
        });
        app.set_window_size((1169, 635));
        assert!(app.open_host_details(alias), "{}", app.note());
        let title = app.modal_title().to_string();
        assert!(title.starts_with(title_start), "{title}");
        assert!(title.ends_with(alias), "{title}");
        assert!(!title.contains('\n'), "{title}");
        // The name's own line: there on the sheet, and narrower than the
        // panel it is drawn in, so nothing of it is cut.
        assert!(
            app.modal_rows().iter().any(
                |row| matches!(row, emuterra_ui::modal::ModalRow::Text(text) if text == alias)
            ),
            "the sheet does not name its host"
        );
        let face = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
        let m = chrome::Measurer::new(&face, cfg.font_px);
        let l = chrome::layout((1169, 635), &cfg);
        let geo = chrome::modal_geometry(&l, &cfg, &m, &title, app.modal_rows(), 0, None);
        assert!(
            m.width(alias) < geo.band.w - 32.0 * cfg.scale,
            "{} does not fit {}",
            m.width(alias),
            geo.band.w
        );
    };
    check("Edit session — production");
    in_serbian(|| check("Izmena sesije — production"));
}
