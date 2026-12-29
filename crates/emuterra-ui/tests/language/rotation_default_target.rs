//! The rotation dialog's **default target**, in both catalogues.
//!
//! ## Why this test is here and not in the model group
//!
//! The test swaps the **process-wide** catalogue: it installs the English one,
//! then the Serbian one, and reads the dialog's own sentence each time. The
//! installed translator is a single process-wide value, so a swap is visible
//! to every **other thread in the same binary** — and the model group has
//! thousands of readers, among them the menu chords, which read the state line
//! and failed with `meni je zatvoren` while the swap was up.
//!
//! So the test lives in the **language** group, where every test holds the one
//! process-wide lock of `support/language.rs` before it reads or writes the
//! translator, and the swap cannot be seen by a sibling. The lock is what
//! makes the swap safe — not the one-thread flag.
//!
//! The guard that keeps the model group free of swaps is
//! `support/language.rs::the_model_group_installs_no_catalogue`.

use emuterra_session::i18n::Translator;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::rotate_dialog::{setup_modal, HostKeyFacts, Operation};

use emuterra_core::key_scope::KeyTarget;

#[test]
fn the_rotation_default_target_is_localized_in_both_catalogues() {
    let _language = crate::language::hold();

    for (language, folder_label, file_label) in [
        (
            "en",
            "the generated key of the folder PROD",
            "the key file /tmp/keys/deploy_ed25519",
        ),
        (
            "sr-Latn",
            "generisani ključ fascikle PROD",
            "fajl ključa /tmp/keys/deploy_ed25519",
        ),
    ] {
        // The guard puts the previous catalogue back when the block ends, and
        // it puts it back on a panic too.
        let _installed = _language.install(Translator::for_language(language));
        for (target, expected) in [
            (KeyTarget::Folder("PROD".to_string()), folder_label),
            (
                KeyTarget::File(std::path::PathBuf::from("/tmp/keys/deploy_ed25519")),
                file_label,
            ),
        ] {
            let facts = HostKeyFacts {
                name: "web-1".to_string(),
                alias: "web-1".to_string(),
                identity: Some(std::path::PathBuf::from("/tmp/keys/old")),
                operation: Operation::Rotate,
                folder: Some("PROD".to_string()),
                default_target: target,
                key_type: Default::default(),
            };
            let modal = setup_modal(&facts);
            assert!(
                modal
                    .rows
                    .iter()
                    .any(|row| matches!(row, ModalRow::Help(text) if text.contains(expected))),
                "{language}: expected the localized default target {expected:?} in {:?}",
                modal.rows
            );
        }
    }
}
