//! The *Export sessions* summary is the **catalogue's** own language.
//!
//! ## What was wrong
//!
//! The summary's rows were written in the **source**: the Serbian window
//! showed *1 host, without passwords* and *encrypted with an export
//! passphrase (argon2id + XChaCha20-Poly1305); without the passphrase the
//! file cannot be read* — English sentences in a Serbian panel, next to four
//! rows that were translated.
//!
//! ## What is claimed
//!
//! Every row of the summary comes from the catalogue, in the reader's
//! language, and the **counts** are counted the way the catalogue's plural
//! rule says: *1 host*, *2 hosta*, *5 hostova*.
//!
//! ## Its place in the layout
//!
//! This file installs the Serbian catalogue, and a test that installs one must
//! not run beside the tests that measure geometry — the panel's **width** is
//! its text's width, and a Serbian panel is a different size. That is why the
//! geometry tests are in `popup_keys.rs`, in the eight-thread `model` target, and
//! why this file is a module of the `language` group: every test here takes the
//! group's one process-wide language lock, so the swap is never seen by a
//! sibling, and the guard puts the previous catalogue back even when the test
//! panics.

use emuterra_session::exporters::{ExportFormat, ExportNote, ExportSummary, TreeCarriage};
use emuterra_session::i18n::Translator;

/// The summary of an export of **three** hosts, in one folder.
fn a_summary() -> ExportSummary {
    ExportSummary {
        format: ExportFormat::Emuterra,
        hosts: 3,
        folders: 1,
        with_passwords: true,
        with_password: 1,
        without_password: 2,
        tree: TreeCarriage::Whole,
        empty_folders: 0,
        notes: vec![
            ExportNote {
                key: "export-summary.note-encrypted",
                vars: Vec::new(),
                count: None,
            },
            ExportNote {
                key: "export-summary.note-aliases-",
                vars: vec![("count".to_string(), "2".to_string())],
                count: Some(2),
            },
        ],
    }
}

/// The rows of the summary, in the language that is installed.
fn the_rows() -> Vec<String> {
    a_summary().lines()
}

/// The Serbian window's summary carries **no English sentence**.
#[test]
fn the_serbian_summary_carries_no_english_sentence() {
    let _language = crate::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    let rows = the_rows();

    assert!(rows.len() >= 4, "the summary has its rows: {:?}", rows);
    for row in &rows {
        // The words only the English rows have. The **technical** names —
        // *host*, *emuterra*, *argon2id* — are the same in both languages and
        // are not what this test is about.
        for english in [
            "hosts",
            "folder",
            "folders",
            "password",
            "without",
            "encrypted",
            "passphrase",
            "the whole tree",
        ] {
            assert!(
                !row.contains(english),
                "the row is English ({english}): {row}"
            );
        }
    }
    // And the numbers are still there: a translated row that lost its count
    // would be a sentence about nothing.
    let hosts = rows
        .iter()
        .find(|row| row.contains("3"))
        .expect("the hosts row counts the hosts");
    assert!(
        hosts.contains("3"),
        "the hosts row counts the hosts: {hosts}"
    );
}

/// The counts are counted the **catalogue's** way.
///
/// Serbian says *jedan host*, *dva hosta* and *pet hostova*: the rule is
/// the catalogue's own (`plural.rule`), and the row a count takes is the one
/// the rule names.
#[test]
fn the_counts_are_counted_the_catalogues_way() {
    let _language = crate::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    let one = {
        let mut summary = a_summary();
        summary.hosts = 1;
        summary.with_passwords = false;
        summary.with_password = 0;
        summary.without_password = 0;
        summary.counts()
    };
    let two = {
        let mut summary = a_summary();
        summary.hosts = 2;
        summary.with_passwords = false;
        summary.with_password = 0;
        summary.without_password = 0;
        summary.counts()
    };
    let five = {
        let mut summary = a_summary();
        summary.hosts = 5;
        summary.with_passwords = false;
        summary.with_password = 0;
        summary.without_password = 0;
        summary.counts()
    };

    assert!(one.contains("1 host"), "one host: {one}");
    assert!(two.contains("2 hosta"), "two hosts: {two}");
    assert!(five.contains("5 hostova"), "five hosts: {five}");
}

/// The English rows are still **English**.
///
/// The command line's own output is English whatever the reader's language
/// is, and the two renderings come from the same catalogue — so the English
/// one says what it said before.
#[test]
fn the_english_rows_are_english() {
    let _language = crate::language::hold();
    let _english = _language.install(Translator::for_language("en"));
    let rows = a_summary().english_lines();

    assert!(
        rows[0].starts_with("format: "),
        "the format row: {:?}",
        rows[0]
    );
    assert!(
        rows[1] == "3 hosts, 1 with a password, 2 without",
        "the counts row: {:?}",
        rows[1]
    );
    assert!(
        rows[2].starts_with("1 folder — the whole tree"),
        "the folders row: {:?}",
        rows[2]
    );
    assert!(
        rows[3].contains("encrypted with an export passphrase"),
        "the first note: {:?}",
        rows[3]
    );
    assert!(
        rows[4].contains("2 hosts point at an ~/.ssh/config alias"),
        "the counted note: {:?}",
        rows[4]
    );
}
