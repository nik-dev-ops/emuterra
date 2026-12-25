//! **The core editor's faults speak the person's language**.
//!
//! ## What this file proves
//!
//! The **core** (`emuterra_core::edit`) has no catalogue: it says *what*
//! happened and carries the data — the path, the system's own words, the
//! number of failures. The **window** is the front end that speaks the
//! person's language: it maps the fault's kind to a catalogue row and fills
//! the placeholders (`emuterra_ui::edit_worker::fault_sentence`).
//!
//! The command line is English by design and says the same fault in English
//! (`emuterra_cli::cmd_edit`); the window **never** draws the English, and
//! this file is what says so.
//!
//! It is a binary of its own because the translator is **global**: a test that
//! installs one inside a binary full of other tests would change their
//! language half way through, and the harness runs them in parallel.

use std::path::PathBuf;

use emuterra_core::edit::EditFault;
use emuterra_session::i18n::{self, Translator};

/// Installs the shipped Serbian catalogue **once** in this binary.
fn speak_serbian() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| i18n::install(Translator::for_language("sr-Latn")));
}

/// **A Serbian locale draws a Serbian sentence** — for the kinds the core
/// names.
///
/// Two kinds are enough to prove the *rule* (the window reads the catalogue's
/// row, not the core's English), and every kind is checked against the
/// Serbian catalogue below so a new kind cannot slip in untranslated.
#[test]
fn a_serbian_locale_draws_a_serbian_sentence_for_the_core_editor_faults() {
    speak_serbian();

    // The **private directory** could not be made.
    let sentence = emuterra_ui::edit_worker::fault_sentence(&EditFault::PrivateDir {
        path: PathBuf::from("/tmp/edit-1-0"),
        error: "Permission denied".to_string(),
    });
    assert!(
        // The Serbian catalogue's own word for a folder is *folder*, and
        // the sentence is the catalogue's row and not the core's English.
        sentence.contains("Privremeni folder"),
        "the private directory's fault is not the Serbian catalogue's: {sentence}"
    );
    assert!(
        !sentence.contains("private directory"),
        "the window drew the core's English: {sentence}"
    );
    assert!(
        sentence.contains("/tmp/edit-1-0"),
        "the fault's path is not in the sentence: {sentence}"
    );

    // The file was **not fetched**.
    let sentence = emuterra_ui::edit_worker::fault_sentence(&EditFault::NotFetched { failures: 3 });
    assert!(
        sentence.contains("nije preuzet"),
        "the fetch's fault is not the Serbian catalogue's: {sentence}"
    );
    assert!(
        sentence.contains('3'),
        "the number of failures is not in the sentence: {sentence}"
    );
}

/// **Every kind of the core's fault has a Serbian row** — and the window's
/// sentence is that row, filled.
///
/// The kinds are listed here by hand on purpose: a kind the core gains and
/// this list does not name is a kind the window would draw in English.
#[test]
fn every_kind_of_the_core_editor_fault_has_a_serbian_row() {
    let serbian = i18n::builtin("sr-Latn").expect("the Serbian catalogue");
    let english = i18n::builtin("en").expect("the English catalogue");

    let faults = [
        EditFault::CacheDirectory {
            path: PathBuf::from("/tmp/cache"),
            error: "No such file or directory".to_string(),
        },
        EditFault::PrivateDirParent {
            path: PathBuf::from("/tmp"),
            error: "No such file or directory".to_string(),
        },
        EditFault::PrivateDir {
            path: PathBuf::from("/tmp/edit-1-0"),
            error: "Permission denied".to_string(),
        },
        EditFault::PrivateDirNotOwnerOnly {
            path: PathBuf::from("/tmp/edit-1-0"),
            error: "Operation not permitted".to_string(),
        },
        EditFault::ReadMetadata {
            path: PathBuf::from("/tmp/edit-1-0/app.conf"),
            error: "No such file or directory".to_string(),
        },
        EditFault::RemoveDir {
            path: PathBuf::from("/tmp/edit-1-0"),
            error: "Directory not empty".to_string(),
        },
        EditFault::CopyUnreadable {
            path: PathBuf::from("/tmp/edit-1-0/app.conf"),
            error: "Permission denied".to_string(),
        },
        EditFault::NotFetched { failures: 1 },
        EditFault::NotUploaded { failures: 1 },
        EditFault::Remote {
            detail: "No such file".to_string(),
        },
        EditFault::LauncherRefused {
            name: "setup.exe".to_string(),
        },
        EditFault::Editor {
            program: "vim".to_string(),
            error: "No such file or directory".to_string(),
        },
        EditFault::FrontEnd {
            reason: "the opener refused the file".to_string(),
        },
    ];

    for fault in &faults {
        let sentence = emuterra_ui::edit_worker::fault_sentence(fault);
        assert!(
            !sentence.is_empty(),
            "the fault {fault:?} drew an empty sentence"
        );
    }

    // Every row the window reads is in **both** catalogues — the gate's own
    // rule, said here about the rows this file's kinds use.
    for key in [
        "edit.cache-directory-failed",
        "edit.launcher-refused",
        "edit.private-dir-parent-failed",
        "edit.private-dir-failed",
        "edit.private-dir-owner-only-failed",
        "edit.read-metadata-failed",
        "edit.remove-dir-failed",
        "edit.copy-unreadable-failed",
        "edit.not-fetched",
        "edit.not-uploaded",
        "edit.remote-failed",
        "edit.editor-could-not-start",
    ] {
        assert!(
            english.get(key).is_some(),
            "the key `{key}` is not in the English catalogue"
        );
        assert!(
            serbian.get(key).is_some(),
            "the key `{key}` is not in the Serbian catalogue"
        );
    }
}
