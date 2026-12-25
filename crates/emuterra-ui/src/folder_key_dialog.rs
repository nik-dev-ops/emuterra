//! The **folder key** panel — the key a sidebar folder chose for the hosts
//! directly in it, the window's half of `emt key folder <path>`.
//!
//! ## What it shows and changes
//!
//! The folder's choice as `bookmarks.toml` records it (`[[folder]]`, keyed by
//! the folder's **full path**), what that means for its hosts (the answer of
//! [`emuterra_core::key_scope::effective_key`] with no explicit choice), and
//! three ways to change it: **use an existing key file**, **generate one for
//! this folder**, **clear** (back to `ssh.key_scope`'s default).
//!
//! The line that says the folder's current choice is a `Text` row and **not** a
//! help one: with no choice the field holds the *default* key location, so the
//! choice line is the **only** place that tells whether a choice was ever made,
//! and a panel may not hide with the help toggle the very state it exists to
//! show. The explanation of what the choice **means** is the expander row's,
//! where it already sits, and the note of what the last button did is feedback
//! an error or a confirmation rides on — both stay visible too.
//!
//! A module of pure functions over a [`Modal`], because a dialog is a drawing
//! and a rule in an event handler is a rule no test can reach.

use emuterra_core::key_scope::effective_key;
use emuterra_session::bookmarks::FolderKey;
use emuterra_session::tr;

use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use crate::rotate_dialog::RotationSource;

/// The panel's title.
pub const TITLE: &str = "folder-key-dialog.title";
/// The file row.
pub const FILE_FIELD: &str = "file";
/// Use the file in the file row.
pub const USE_FILE: &str = "use-file";
/// Generate one key for this folder.
pub const GENERATE: &str = "generate";
/// Forget the folder's choice.
pub const CLEAR: &str = "clear";
/// Close the panel.
pub const CLOSE: &str = "close";
/// **Browse…** for the key file.
pub const BROWSE: &str = "browse";

/// The **default key file**: where a key of this kind lives on this machine.
///
/// `~/.ssh/id_ed25519` on Linux and `%USERPROFILE%\.ssh\id_ed25519` on
/// Windows — the **one** place that answers it
/// ([`emuterra_core::keygen_file::default_path`]), and not a copy of the path
/// written out here.
///
/// ## Why the panel shows it
///
/// Because the panel's field is **the path of the key the folder's hosts would
/// use**, and the person has to see it: a field that starts empty says "there
/// is no key" and a field that says `~/.ssh/id_ed25519` says "this is the one,
/// unless you choose another". The **Browse…** button opens the OS's own
/// dialog **in that directory** ([`crate::rotate_dialog::browse_request`]), so
/// the two agree about where the keys are.
pub fn default_key_file(source: &RotationSource) -> Option<std::path::PathBuf> {
    emuterra_core::keygen_file::default_path(&source.key_type)
}

/// The panel for the folder at `path`, with `note` — what the last button did.
pub fn modal(path: &str, source: &RotationSource, note: Option<&str>) -> Modal {
    let store = source.store();
    let path = emuterra_session::bookmarks::normalise_folder(path);
    let choice = store.folder_key(&path).ok().flatten();
    let target = effective_key(None, Some(&path), choice.as_ref(), source.scope());
    let said = match &choice {
        None => tr!("folder-key-dialog.value-none"),
        Some(FolderKey::Generate) => tr!("folder-key-dialog.value-generate"),
        Some(FolderKey::File(f)) => f.clone(),
    };
    let current_file = match &choice {
        Some(FolderKey::File(f)) => f.clone(),
        // **No choice yet**: the field shows the **default key location** — the
        // key a host of this machine would use if it had none of its own — so
        // the person sees the path they are about to choose and can press
        // *Use this file* without typing it.
        _ => default_key_file(source)
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
    };
    let mut rows = vec![
        // The folder's current choice: **state**, not an explanation — the
        // module doc's rule; with no choice the field alone cannot
        // say so, and this row is the only place that can.
        // A **state** line, not a message: it stays a text row (the 800x600
        // height cap leaves no room for a bar here).
        ModalRow::Labelled {
            label: tr!("folder-key-dialog.key-label"),
            value: said,
        },
        // What the choice **means** is an expander whose summary is the answer
        // itself: the person reads what their hosts get without opening it.
        ModalRow::Expander {
            key: "folder-key-details".to_string(),
            title: tr!("folder-key-dialog.details-label"),
            summary: target.describe(),
            open: false,
            rows: vec![
                ModalRow::Text(tr!(
                    "folder-key-dialog.its-hosts-get",
                    "target" => &target.describe()
                )),
                ModalRow::Text(tr!("folder-key-dialog.only-the-hosts-directly-in")),
            ],
        },
        ModalRow::Input {
            key: FILE_FIELD.to_string(),
            label: tr!("folder-key-dialog.key-file").to_string(),
            field: crate::field::Field::with_text(&current_file),
        },
        // **Browse…** is a **button** in the body: it opens the OS's own file
        // dialog — the same picker the *Install key* form's *Browse…* opens —
        // and it opens it **in the keys directory**, so the choice is one
        // click away from the default key the field already shows.
        //
        // The button **trails the field's row**, as the *Install key* form's
        // *Browse…* does.
        ModalRow::Buttons {
            buttons: vec![ModalButton::new(BROWSE, tr!("folder-key-dialog.browse")).trailing()],
            selected: 0,
        },
    ];
    if let Some(note) = note {
        rows.push(ModalRow::InfoBar {
            tone: crate::modal::Tone::Plain,
            text: note.to_string(),
        });
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            // The foot's **order** is the window's one rule: the **primary** first,
            // then the secondary actions, right-aligned — `button_paint_order`, the
            // Windows order.
            ModalButton::new(CLOSE, tr!("button-close")),
            ModalButton::new(GENERATE, tr!("folder-key-dialog.generate-for-this-folder")),
            // **Clear** throws the folder's choice away, so it wears the
            // danger fill.
            ModalButton::new(CLEAR, tr!("folder-key-dialog.clear")).danger(),
            // **Use this file** is the action the panel exists for: the
            // folder's key is the file this panel names.
            ModalButton::new(USE_FILE, tr!("folder-key-dialog.use-this-file")).primary(),
        ],
        selected: 0,
    });
    Modal::new(
        tr!("folder-key-dialog.title-for", "path" => path.as_str()),
        rows,
    )
    .with_purpose(ModalPurpose::Rotate)
}

/// Applies a button, and says what happened in a sentence.
///
/// The **same** store call `emt key folder` makes
/// ([`emuterra_session::bookmarks::BookmarkStore::set_folder_key`]), and the
/// same refusal: a file that is not there is not a key.
pub fn apply(
    path: &str,
    source: &RotationSource,
    button: &str,
    values: &[(String, String)],
) -> String {
    let store = source.store();
    let change = match button {
        USE_FILE => {
            let file = values
                .iter()
                .find(|(k, _)| k == FILE_FIELD)
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default();
            if file.is_empty() {
                return tr!("folder-key-dialog.type-the-path");
            }
            if !emuterra_core::connect::expand_identity(&file).is_file() {
                return tr!(
                    "folder-key-dialog.file-does-not-exist",
                    "file" => &file
                );
            }
            Some(FolderKey::File(file))
        }
        GENERATE => Some(FolderKey::Generate),
        CLEAR => None,
        _ => return String::new(),
    };
    match store.set_folder_key(path, change.clone()) {
        Ok(()) => match change {
            Some(FolderKey::File(f)) => {
                tr!("folder-key-dialog.now-get", "file" => f.as_str())
            }
            Some(FolderKey::Generate) => tr!("folder-key-dialog.now-share"),
            None => tr!("folder-key-dialog.was-cleared"),
        },
        Err(e) => tr!("folder-key-dialog.not-saved", "why" => &e.to_string()),
    }
}
