//! The **file-operation panels**.
//!
//! ## What these panels are
//!
//! Five panels of the browser: **rename**, **new folder**, **delete**,
//! **properties** and the **permission editor**. They are the window's half of
//! the operations the command line's `emt sftp` performs — and they are
//! **panels**, not event handlers: every rule here is a **pure function** over
//! the panel's rows, so every rule is a test without a display.
//!
//! ## The rules that matter
//!
//! * **Delete asks, and it is not the default.** The panel names the **number**
//!   of entries and *Cancel* is the button the `Enter` key picks — a stray
//!   `Enter` must not destroy anything.
//! * **The permission editor's boxes and its octal field are one value.** A
//!   box that is ticked and an octal field that says something else are two
//!   answers to "what are the permissions", and the panel would write one of
//!   them and show the other. [`ChmodState`] holds the one value and
//!   [`fold`] folds the panel's rows back into it.
//! * **The symbolic mode is `chmod(1)`'s** — including a **multi-letter `who`**
//!   (`ug=rw` touches the user and the group and not the world). The rule is
//!   [`emuterra_core::mode`]'s, and the command line calls the same function.
//! * **A rename onto a name that is already there is refused** — the v3
//!   `RENAME` refuses an existing target, and the panel says so **before** the
//!   server is asked.
//! * **The field sentences are help lines**: each panel's one sentence explains
//!   its field, so it hides with the shared help toggle and the panel shrinks.
//!   The delete panel's count sentence is the deliberate **exception** — it is
//!   the confirmation the buttons answer, and a reason the toggle can hide is a
//!   reason that will not be read.
//!
//! ## What this module does **not** do
//!
//! It does not talk to a server. The operations go through the **worker**
//! ([`crate::sftp_worker`]), which holds the client the command line's own
//! operations use — one operation for both.

use emuterra_core::mode::{mode_string, octal_permissions, octal_string};
use emuterra_core::sftp::{RemoteEntry, RemoteEntryKind};
use emuterra_session::tr;
use emuterra_session::tr_counted;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow};

/// The key of the row that holds the **name**.
pub const NAME: &str = "name";

/// The key of the row that holds the **path a move takes the entry to**.
///
/// It is not [`NAME`], and the reason is the value and not the button: the move
/// panel edits a **path** (`/srv/logs/report.txt`), while the rename and duplicate
/// panels edit a **name**. `control_width` sizes a field by what the value *is*,
/// and a path takes the value column because its ends are what a person reads.
pub const MOVE_PATH: &str = "move-path";

/// The key of the row that holds the **octal mode**.
pub const MODE: &str = "mode";

/// The key of the row that holds the **filter** — the text the listing is
/// narrowed by.
pub const NEEDLE: &str = "needle";

/// The button that applies a **filter**.
pub const FILTER: &str = "filter";

/// The button that applies a rename.
pub const RENAME: &str = "rename";
/// The button that applies a **move**.
pub const MOVE: &str = "move";
/// The button of the **duplicate** panel.
pub const DUPLICATE: &str = "duplicate";

/// The button that creates a folder.
pub const CREATE: &str = "create";

/// The button that deletes.
pub const DELETE: &str = "delete";

/// The button that applies the permissions.
pub const APPLY: &str = "apply";

/// The button that cancels — and the **default** of the delete panel.
pub const CANCEL: &str = "cancel";

/// The delete panel's **title**, counted: the question with the count — "Delete 3 files?" — in the catalogue's plural form.
pub const DELETE_TITLE_KEYS: [&str; 3] = [
    "file-ops.delete.title-one",
    "file-ops.delete.title-few",
    "file-ops.delete.title-many",
];

/// The **nine** boxes of the permission editor: three classes and three
/// permissions each.
///
/// The order is the order the panel draws them in — user, group, other; read,
/// write, execute — and it is the order of the bits in a mode.
pub const BOXES: [&str; 9] = [
    "u_read",
    "u_write",
    "u_execute",
    "g_read",
    "g_write",
    "g_execute",
    "o_read",
    "o_write",
    "o_execute",
];

/// The nine boxes of a mode — one value, nine answers.
///
/// ## Why a struct and not a bitmask
///
/// Because the editor shows **nine boxes** and the field shows **three
/// digits**, and the two must be one value. A bitmask with a bit per box is
/// that value — and the conversion is the whole rule, in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PermissionBoxes {
    /// The user may read it.
    pub user_read: bool,
    /// The user may write it.
    pub user_write: bool,
    /// The user may execute it.
    pub user_execute: bool,
    /// The group may read it.
    pub group_read: bool,
    /// The group may write it.
    pub group_write: bool,
    /// The group may execute it.
    pub group_execute: bool,
    /// The others may read it.
    pub other_read: bool,
    /// The others may write it.
    pub other_write: bool,
    /// The others may execute it.
    pub other_execute: bool,
}

impl PermissionBoxes {
    /// The boxes of a mode.
    ///
    /// Only the **permission** bits are read: the type bits of a mode say
    /// what the thing **is**, and the editor has no box for them.
    pub fn from_mode(mode: u32) -> PermissionBoxes {
        let bits = mode & 0o777;
        PermissionBoxes {
            user_read: bits & 0o400 != 0,
            user_write: bits & 0o200 != 0,
            user_execute: bits & 0o100 != 0,
            group_read: bits & 0o040 != 0,
            group_write: bits & 0o020 != 0,
            group_execute: bits & 0o010 != 0,
            other_read: bits & 0o004 != 0,
            other_write: bits & 0o002 != 0,
            other_execute: bits & 0o001 != 0,
        }
    }

    /// The mode the boxes are.
    pub fn to_mode(self) -> u32 {
        let mut bits = 0u32;
        if self.user_read {
            bits |= 0o400;
        }
        if self.user_write {
            bits |= 0o200;
        }
        if self.user_execute {
            bits |= 0o100;
        }
        if self.group_read {
            bits |= 0o040;
        }
        if self.group_write {
            bits |= 0o020;
        }
        if self.group_execute {
            bits |= 0o010;
        }
        if self.other_read {
            bits |= 0o004;
        }
        if self.other_write {
            bits |= 0o002;
        }
        if self.other_execute {
            bits |= 0o001;
        }
        bits
    }

    /// The value of the box with this key.
    pub fn get(&self, key: &str) -> Option<bool> {
        Some(match key {
            "u_read" => self.user_read,
            "u_write" => self.user_write,
            "u_execute" => self.user_execute,
            "g_read" => self.group_read,
            "g_write" => self.group_write,
            "g_execute" => self.group_execute,
            "o_read" => self.other_read,
            "o_write" => self.other_write,
            "o_execute" => self.other_execute,
            _ => return None,
        })
    }

    /// The box with this key, turned on or off.
    ///
    /// `None` for a key that is not one of the nine — a panel that answered
    /// for a row it does not know would be a panel answering for the future.
    pub fn set(&mut self, key: &str, on: bool) -> bool {
        match key {
            "u_read" => self.user_read = on,
            "u_write" => self.user_write = on,
            "u_execute" => self.user_execute = on,
            "g_read" => self.group_read = on,
            "g_write" => self.group_write = on,
            "g_execute" => self.group_execute = on,
            "o_read" => self.other_read = on,
            "o_write" => self.other_write = on,
            "o_execute" => self.other_execute = on,
            _ => return false,
        }
        true
    }
}

/// The **one value** of the permission editor: the mode and the kind of the
/// thing it belongs to.
///
/// The kind is here because the `X` of `chmod(1)` asks about it: the execute
/// bit is set on a directory and on a file that already has it — and not on
/// every file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChmodState {
    /// The **permission** bits — the low twelve, without the type bits.
    mode: u32,
    /// Whether the thing is a directory.
    is_directory: bool,
}

impl ChmodState {
    /// The state of a thing with this mode.
    pub fn new(mode: u32, is_directory: bool) -> ChmodState {
        ChmodState {
            mode: mode & 0o7777,
            is_directory,
        }
    }

    /// The state of a thing with this whole mode — the type bits included.
    ///
    /// The kind is read from the type bits, and the permissions from the low
    /// twelve: one mode, one answer.
    pub fn from_whole_mode(mode: u32) -> ChmodState {
        ChmodState {
            mode: mode & 0o7777,
            is_directory: mode & 0o170_000 == 0o040_000,
        }
    }

    /// The permissions.
    pub fn mode(&self) -> u32 {
        self.mode
    }

    /// Whether the thing is a directory.
    pub fn is_directory(&self) -> bool {
        self.is_directory
    }

    /// The boxes of the permissions.
    pub fn boxes(&self) -> PermissionBoxes {
        PermissionBoxes::from_mode(self.mode)
    }

    /// The octal digits the field shows.
    pub fn octal(&self) -> String {
        octal_string(self.mode)
    }

    /// A box was turned on or off.
    ///
    /// The mode follows the box — and only the box: the octal field is
    /// rebuilt from the mode by the panel.
    pub fn set_box(&mut self, key: &str, on: bool) -> bool {
        let mut boxes = self.boxes();
        if !boxes.set(key, on) {
            return false;
        }
        self.mode = (self.mode & !0o777) | boxes.to_mode();
        true
    }

    /// The octal field was typed into.
    ///
    /// `None` when the text is not a mode: a panel that guessed would write a
    /// mode nobody asked for.
    pub fn set_octal(&mut self, text: &str) -> Option<()> {
        let permissions = octal_permissions(text)?;
        self.mode = (self.mode & !0o7777) | (permissions & 0o7777);
        Some(())
    }
}

/// The **subject** a file operation's title names: the thing's own name, and not
/// the path it is in.
///
/// The rename panel already does this (`Rename “alpha.txt”`, and the gallery has
/// the picture of it), and the rule that a title is the goal
/// **and** the subject says the other panels that act on one named thing owe it
/// too. A path is not the subject: `/srv/logs/handover-notes-07.txt` in a title
/// says nothing a person can read at a glance, and the field under it already
/// holds the whole path.
fn subject_name(path_or_name: &str) -> String {
    path_or_name
        .rsplit(['/', '\\'])
        .next()
        .filter(|last| !last.is_empty())
        .unwrap_or(path_or_name)
        .to_string()
}

/// The **rename** panel.
///
/// The name is the **whole** name — the panel edits a name and not a path,
/// because a path with a `/` in it is a move and not a rename.
pub fn rename_panel(current_name: &str) -> Modal {
    Modal::new(
        tr!("file-ops.rename.title", "name" => current_name),
        vec![
            ModalRow::Input {
                key: NAME.to_string(),
                label: tr!("file-ops.rename.label"),
                field: Field::with_text(current_name),
            },
            // The sentence explains the field — a help line under it.
            ModalRow::Help(tr!("file-ops.rename.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(RENAME, tr!("file-ops.rename.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-rename-panel")
}

/// The **move** panel: one field holding the entry's whole path, to be edited
/// into the place it should go to.
pub fn move_panel(current_path: &str) -> Modal {
    Modal::new(
        // The goal **and** the subject: the panel moves one named thing, and
        // its title says which.
        tr!(
            "file-ops.move.title-for",
            "name" => subject_name(current_path).as_str()
        ),
        vec![
            ModalRow::Input {
                // The row's key says what the value **is** — a path, not a name — and
                // the field is sized by `control_width` for a path.
                key: MOVE_PATH.to_string(),
                label: tr!("file-ops.move.label"),
                field: Field::with_text(current_path),
            },
            // The sentence says **how** to edit the path — a help line under
            // the field, so it hides with the shared help
            // toggle.
            ModalRow::Help(tr!("file-ops.move.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(MOVE, tr!("file-ops.move.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-move-panel")
}

/// The path an entry is **moved to**, or why it may not be.
///
/// * An empty answer is refused.
/// * A relative answer is taken from the folder the entry is in; an absolute
///   one is taken as it is.
/// * An answer ending in a separator names a **folder**, and the entry keeps
///   its name inside it.
/// * The place it already is in is refused.
///
/// `local` picks the path rules: the machine's own for a local entry, the
/// server's (`/`) for a remote one.
pub fn move_target(
    local: bool,
    directory: &str,
    current: &str,
    answer: &str,
) -> Result<String, FileOpsError> {
    let answer = answer.trim();
    if answer.is_empty() {
        return Err(FileOpsError::MoveEmpty);
    }
    let into_folder =
        answer.ends_with('/') || (local && answer.ends_with(std::path::MAIN_SEPARATOR));
    let joined = if local {
        let p = std::path::Path::new(answer);
        let mut full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::path::Path::new(directory).join(p)
        };
        if into_folder {
            full.push(current);
        }
        full.to_string_lossy().into_owned()
    } else {
        let mut full = if answer.starts_with('/') {
            answer.to_string()
        } else {
            join_remote(directory, answer)
        };
        if into_folder {
            full = join_remote(&full, current);
        }
        full
    };
    let old = if local {
        std::path::Path::new(directory)
            .join(current)
            .to_string_lossy()
            .into_owned()
    } else {
        join_remote(directory, current)
    };
    if joined == old {
        return Err(FileOpsError::SameName);
    }
    Ok(joined)
}

/// Why a file operation was refused.
///
/// Each variant is **one** rule of the file panels, and `Display` prints the
/// panel's own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOpsError {
    /// The new location is empty.
    MoveEmpty,
    /// The new name is empty.
    RenameEmpty,
    /// The new name holds a path.
    RenamePath,
    /// The new name is the name the entry already has.
    SameName,
    /// The new name is already there.
    RenameExists {
        /// The name that is already there.
        name: String,
    },
    /// The mode is not three digits, each at most 7.
    BadOctal,
}

impl std::fmt::Display for FileOpsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MoveEmpty => f.write_str(&tr!("file-ops.move.empty")),
            Self::RenameEmpty => f.write_str(&tr!("file-ops.rename.empty")),
            Self::RenamePath => f.write_str(&tr!("file-ops.rename.path")),
            Self::SameName => f.write_str(&tr!("file-ops.rename.same")),
            Self::RenameExists { name } => {
                f.write_str(&tr!("file-ops.rename.exists", "name" => name.as_str()))
            }
            Self::BadOctal => f.write_str(&tr!("file-ops.chmod.bad-octal")),
        }
    }
}

impl std::error::Error for FileOpsError {}

impl From<FileOpsError> for String {
    fn from(error: FileOpsError) -> String {
        error.to_string()
    }
}

/// The **duplicate** panel — the name prompt of *Rename*, with the copy's
/// suggested name in it.
pub fn duplicate_panel(suggested_name: &str) -> Modal {
    Modal::new(
        // The goal **and** the subject, the name the panel is about to create.
        tr!("file-ops.duplicate.title-for", "name" => suggested_name),
        vec![
            ModalRow::Input {
                key: NAME.to_string(),
                label: tr!("file-ops.duplicate.label"),
                field: Field::with_text(suggested_name),
            },
            // The sentence explains where the copy lands — a help line under
            // the field.
            ModalRow::Help(tr!("file-ops.duplicate.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(DUPLICATE, tr!("file-ops.duplicate.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-duplicate-panel")
}

/// The suggested name of a file's copy: `<stem> copy<.ext>` (`<stem> kopija<.ext>`
/// in a Serbian window), numbered (`copy 2`) while the name is taken.
pub fn duplicate_name(current: &str, existing: &[String]) -> String {
    let suffix = tr!("file-ops.duplicate.suffix");
    let (stem, extension) = match current.rfind('.') {
        Some(at) if at > 0 => (&current[..at], &current[at..]),
        _ => (current, ""),
    };
    let mut candidate = format!("{stem} {suffix}{extension}");
    let mut number = 2;
    while existing.contains(&candidate) {
        candidate = format!("{stem} {suffix} {number}{extension}");
        number += 1;
    }
    candidate
}

/// The **new folder** panel.
pub fn new_folder_panel() -> Modal {
    Modal::new(
        // The goal **and** the subject: the panel creates a folder, and the
        // *Create* button names the same act. The folder has no name yet — the
        // field under the title is where it gets one.
        tr!("file-ops.new-folder.title"),
        vec![
            ModalRow::Input {
                key: NAME.to_string(),
                label: tr!("file-ops.new-folder.label"),
                field: Field::with_text(""),
            },
            // The sentence explains where the folder is made — a help line
            // under the field.
            ModalRow::Help(tr!("file-ops.new-folder.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(CREATE, tr!("file-ops.new-folder.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-new-folder-panel")
}

/// The **new file** panel: the new folder panel's twin, for an empty file.
pub fn new_file_panel() -> Modal {
    Modal::new(
        tr!("file-ops.new-file.title"),
        vec![
            ModalRow::Input {
                key: NAME.to_string(),
                label: tr!("file-ops.new-file.label"),
                field: Field::with_text(""),
            },
            ModalRow::Help(tr!("file-ops.new-file.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(CREATE, tr!("file-ops.new-file.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-new-file-panel")
}

/// The **filter** panel.
///
/// The panel asks for the text the listing is narrowed by, and it starts with
/// the filter the pane already has: a person who wants to **change** the
/// filter does not have to type it again.
///
/// The *Filter* button is the default: the answer the person wants is the
/// filter, and *Cancel* is there for the answer they do not.
pub fn filter_panel(current: &str) -> Modal {
    Modal::new(
        // The goal **and** the subject: the panel narrows a listing, and
        // the *Filter* button names the same act.
        tr!("file-ops.filter.title"),
        vec![
            ModalRow::Input {
                key: NEEDLE.to_string(),
                label: tr!("file-ops.filter.label"),
                field: Field::with_text(current),
            },
            // The sentence explains what the filter does — a help line under
            // the field.
            ModalRow::Help(tr!("file-ops.filter.text")),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new(FILTER, tr!("file-ops.filter.button")).primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                selected: 0,
            },
        ],
    )
    .with_help_kind("file-ops-dialog-filter-panel")
}

/// The **delete** panel.
///
/// ## The rules
///
/// * the **title** is the question, with the count — *Delete 3 files?*;
/// * the **body** names what goes — up to eight names, then *and N more* —
///   and never repeats the title;
/// * *Cancel* is the **default** — the button `Enter` picks — because the
///   wrong answer here costs something.
pub fn delete_panel(names: &[String]) -> Modal {
    let count = names.len();
    let text = count.to_string();
    let sentence = tr!(
        "file-ops.delete.body",
        "names" => &delete_names(names)
    );
    Modal::new_with_first_row(
        tr_counted!(DELETE_TITLE_KEYS, count, "count" => &text),
        vec![
            // The names stand in a **`Text` row** and are **not** a help line: they are what the *Delete* button answers, and a
            // person deciding whether to press it must read what goes with
            // the help toggle off as well as on.
            ModalRow::Text(sentence),
            ModalRow::Buttons {
                buttons: vec![
                    // **Delete** is the destructive answer, so it wears the
                    // danger fill — and it is **not** the default: *Cancel*
                    // is.
                    ModalButton::new(DELETE, tr!("file-ops.delete.button")).destructive_primary(),
                    ModalButton::new(CANCEL, tr!("button-cancel")),
                ],
                // **Cancel** is the default: the delete is the one button
                // whose answer cannot be taken back.
                selected: 1,
            },
        ],
        crate::modal::FirstRowKind::Question,
    )
    .with_help_kind("file-ops-dialog-delete-panel")
}

/// The body's names: the file-name of each path, up to eight, then *and N
/// more*.
fn delete_names(names: &[String]) -> String {
    const SHOWN: usize = 8;
    let short = |name: &str| -> String {
        name.rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or(name)
            .to_string()
    };
    let list: Vec<String> = names.iter().take(SHOWN).map(|name| short(name)).collect();
    if names.len() > SHOWN {
        tr!(
            "file-ops.delete.and-more",
            "names" => &list.join(", "),
            "count" => &(names.len() - SHOWN).to_string()
        )
    } else {
        list.join(", ")
    }
}

/// What the properties panel shows about a thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Properties {
    /// The name.
    pub name: String,
    /// What it is — `file`, `directory`, `symlink` or `other`.
    pub kind: String,
    /// The owner — `uid:gid`, when the server sent them.
    pub owner: Option<String>,
    /// The size in bytes.
    pub size: u64,
    /// The modification time, in seconds since the epoch.
    pub modified: Option<i64>,
    /// The whole mode — the type bits included — when the server sent it.
    pub mode: Option<u32>,
}

impl Properties {
    /// The properties of an entry of this machine.
    pub fn local(name: String, metadata: &std::fs::Metadata) -> Properties {
        let kind = if metadata.is_dir() {
            RemoteEntryKind::Directory
        } else if metadata.is_symlink() {
            RemoteEntryKind::Symlink
        } else {
            RemoteEntryKind::File
        };
        #[cfg(unix)]
        let mode = Some(std::os::unix::fs::MetadataExt::mode(metadata));
        #[cfg(not(unix))]
        let mode = None;
        Properties {
            name,
            kind: kind_name(kind),
            owner: None,
            size: metadata.len(),
            modified: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|age| age.as_secs() as i64),
            mode,
        }
    }

    /// The properties of a remote entry.
    pub fn of(entry: &RemoteEntry) -> Properties {
        Properties {
            name: entry.name.clone(),
            kind: kind_name(entry.kind),
            owner: match (entry.uid, entry.gid) {
                (Some(uid), Some(gid)) => Some(format!("{uid}:{gid}")),
                (Some(uid), None) => Some(uid.to_string()),
                _ => None,
            },
            size: entry.size,
            modified: entry.modified,
            mode: entry.permissions,
        }
    }
}

/// The **properties** panel.
///
/// The panel says the **owner**, the **size** and the **modified** time — the
/// three a person asks about a file — and the **mode** too.
///
/// Every fact is a **labelled** row: the catalogue's word in the label column
/// and the entry's own data in the control column, because a label and a value
/// **glued into one sentence** is one column the painter cannot align — the
/// same two-column rule the *Paste* panel's findings follow.
pub fn properties_panel(properties: &Properties) -> Modal {
    let mut rows = vec![
        ModalRow::Heading(tr!("file-ops.properties.title")),
        ModalRow::Labelled {
            label: tr!("file-ops.properties.name"),
            value: properties.name.clone(),
        },
        ModalRow::Labelled {
            label: tr!("file-ops.properties.kind"),
            value: properties.kind.clone(),
        },
    ];
    if let Some(owner) = &properties.owner {
        rows.push(ModalRow::Labelled {
            label: tr!("file-ops.properties.owner"),
            value: owner.clone(),
        });
    }
    rows.push(ModalRow::Labelled {
        label: tr!("file-ops.properties.size"),
        value: properties.size.to_string(),
    });
    if let Some(modified) = properties.modified {
        let stamp = crate::clock::from_unix(modified);
        rows.push(ModalRow::Labelled {
            label: tr!("file-ops.properties.modified"),
            value: format!("{} {}", stamp.date(), stamp.time()),
        });
    }
    if let Some(mode) = properties.mode {
        rows.push(ModalRow::Labelled {
            label: tr!("file-ops.properties.mode"),
            value: format!("{} ({})", mode_string(mode), octal_string(mode)),
        });
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new(CANCEL, tr!("button-close"))],
        selected: 0,
    });
    Modal::new(
        // The goal **and** the subject. The **heading inside** the panel keeps the
        // bare word: it names the group of rows under it, which is what a heading is
        // for, and the title is what names the file.
        tr!("file-ops.properties.title-for", "name" => properties.name.as_str()),
        rows,
    )
    .with_help_kind("file-ops-dialog-properties-panel")
}

/// The **permission editor**.
///
/// Nine **boxes** and one **octal field**, and they are one value: the boxes
/// are [`ChmodState::boxes`] and the field is [`ChmodState::octal`].
///
/// `path` is the entry's path; the title names the **last element**, the way the
/// move panel's does, because a path in a title says nothing a person reads at a
/// glance and the pane's listing already holds it.
pub fn chmod_panel(path: &str, state: &ChmodState) -> Modal {
    let boxes = state.boxes();
    // There is **no** row-0 `Heading` here. The builder used to make one from the
    // title's own key, which `Modal::new` drops as a leading repeat, so that row
    // was never drawn. `sync_dialog.rs` has no such row either.
    let mut rows = Vec::new();
    // A **3 x 3 grid**: one line per class (User, Group, Others), one column
    // per permission (Read, Write, Execute). The class is the line's own word,
    // in the label column, and the three boxes of the line share one row of
    // the panel.
    for class in BOXES.chunks(3) {
        for (column, key) in class.iter().enumerate() {
            rows.push(ModalRow::ChoiceColumn {
                key: key.to_string(),
                label: permission_label(key),
                selected: boxes.get(key).unwrap_or(false),
                right: column > 0,
                // The class stands in the label column of its line.
                lead: if column == 0 {
                    class_label(class[0])
                } else {
                    String::new()
                },
            });
        }
    }
    rows.push(ModalRow::Input {
        key: MODE.to_string(),
        label: tr!("file-ops.chmod.mode"),
        field: Field::with_text(&state.octal()),
    });
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(APPLY, tr!("file-ops.chmod.button")).primary(),
            ModalButton::new(CANCEL, tr!("button-cancel")),
        ],
        selected: 0,
    });
    Modal::new(
        // The goal **and** the entry — the properties panel's `title-for`
        // route: the title says which thing the boxes are about.
        tr!(
            "file-ops.chmod.title-for",
            "name" => subject_name(path).as_str()
        ),
        rows,
    )
    .with_help_kind("file-ops-dialog-chmod-panel")
}

/// The word of a class of boxes — User, Group or Others.
fn class_label(key: &str) -> String {
    match key.as_bytes().first() {
        Some(b'u') => tr!("file-ops.chmod.user"),
        Some(b'g') => tr!("file-ops.chmod.group"),
        _ => tr!("file-ops.chmod.other"),
    }
}

/// The word of a box — the permission it names.
fn permission_label(key: &str) -> String {
    match key.rsplit('_').next().unwrap_or("") {
        "read" => tr!("file-ops.chmod.read"),
        "write" => tr!("file-ops.chmod.write"),
        _ => tr!("file-ops.chmod.execute"),
    }
}

/// Folds the panel's rows back into the **one value** — and writes the value
/// back into the panel.
///
/// ## The rule
///
/// The octal field and the boxes are one value, and this is where the panel
/// says **which** of the two the person touched:
///
/// * the field's text is **not** the state's octal → the person typed, and
///   the field wins;
/// * otherwise a box changed → the boxes win.
///
/// The value is then written back into the panel, so the two halves **show**
/// one value and not two.
///
/// ## Why the panel is **not** rebuilt
///
/// Because a rebuilt panel is a new form: the caret of the octal field would
/// jump to the end on every keystroke, and a person typing `644` would get
/// `446`. The rows are changed **in place** instead, and the caret is kept.
///
/// A field that is not a mode is **refused**: the state keeps its value and
/// the caller says so.
pub fn fold(state: &mut ChmodState, panel: &mut Modal) -> Result<(), FileOpsError> {
    let octal = panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. } if key == MODE => Some(field.value().to_string()),
            _ => None,
        })
        .unwrap_or_default();
    let typed = octal.trim() != state.octal();
    if typed {
        state.set_octal(&octal).ok_or(FileOpsError::BadOctal)?;
        write_boxes(state, panel);
        return Ok(());
    }
    for row in &panel.rows {
        if let ModalRow::Choice { key, selected, .. }
        | ModalRow::ChoiceColumn { key, selected, .. } = row
        {
            if BOXES.contains(&key.as_str()) {
                state.set_box(key, *selected);
            }
        }
    }
    write_octal(state, panel);
    Ok(())
}

/// The boxes of the value, written into the panel.
fn write_boxes(state: &ChmodState, panel: &mut Modal) {
    let boxes = state.boxes();
    for row in &mut panel.rows {
        if let ModalRow::Choice { key, selected, .. }
        | ModalRow::ChoiceColumn { key, selected, .. } = row
        {
            if let Some(on) = boxes.get(key) {
                *selected = on;
            }
        }
    }
}

/// The octal of the value, written into the panel — with the **caret kept**.
fn write_octal(state: &ChmodState, panel: &mut Modal) {
    let octal = state.octal();
    for row in &mut panel.rows {
        if let ModalRow::Input { key, field, .. } = row {
            if key == MODE {
                let caret = field.caret();
                field.set_text(&octal);
                field.set_caret(caret.min(field.value().chars().count()));
            }
        }
    }
}

/// One entry the **delete** panel is about to remove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTarget {
    /// The path of the entry.
    pub path: String,
    /// Whether it is a directory — the server has two operations for it.
    pub directory: bool,
}

/// The file operation the window is **waiting for**.
///
/// The panel is a drawing and this is the **question** behind it: what the
/// person asked, and of which entry. The window holds it while the panel is
/// open, and the answer it produces is the operation the worker performs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOp {
    /// The entry under the cursor is to be renamed.
    Rename {
        /// Whether the entry is on the **local** side (`std::fs`); otherwise it
        /// is on the server (SFTP `rename`).
        ///
        /// The **Files page** renames in whichever pane the keyboard is in, and
        /// the two sides are two operations: the local one is this machine's
        /// own `rename`, and the remote one is the server's.
        local: bool,
        /// The folder the entry is in.
        directory: String,
        /// The name it has now.
        current: String,
        /// The names that are **already** there — the v3 rename refuses a
        /// target that exists, and the panel says so before the server is
        /// asked.
        existing: Vec<String>,
    },
    /// The entry under the cursor is to be **moved** — to another folder, or to
    /// another name — on the side it is on (the Files tab's *Move*).
    Move {
        /// Whether the entry is on the **local** side (`std::fs`); otherwise it
        /// is on the server (SFTP `rename`).
        local: bool,
        /// The folder the entry is in.
        directory: String,
        /// The name it has now.
        current: String,
    },
    /// The file under the cursor is to be **copied** on the server.
    Duplicate {
        /// The folder the file is in.
        directory: String,
        /// The file's name.
        current: String,
        /// The names already there — a copy never overwrites.
        existing: Vec<String>,
    },
    /// A folder is to be made.
    NewFolder {
        /// Whether the folder is on this machine.
        local: bool,
        /// The folder it is to be made in.
        directory: String,
    },
    /// An empty file is to be made (the browser's *New file*).
    NewFile {
        /// The folder it is to be made in.
        directory: String,
    },
    /// The entries are to be removed.
    Delete {
        /// Whether the entries are on the **local** side (`std::fs`); otherwise
        /// they are on the server (SFTP `remove`).
        ///
        /// The **Files page** removes in whichever pane the keyboard is in, and
        /// the two sides are two operations: the local one is this machine's
        /// own `remove`, and the remote one is the server's.
        local: bool,
        /// The folder the entries are in.
        directory: String,
        /// The entries — the panel names **how many**.
        targets: Vec<DeleteTarget>,
    },
    /// The properties of one entry.
    Properties {
        /// The entry's own facts.
        properties: Properties,
    },
    /// The permissions of one entry.
    Chmod {
        /// The path whose permissions change.
        path: String,
        /// The **one value** — the boxes and the octal field.
        state: ChmodState,
    },
    /// The listing is **filtered** by name.
    ///
    /// The panel is the window's own question and the answer is the model's
    /// own `set_filter`: the text the person typed is the text the pane is
    /// narrowed by.
    Filter {
        /// Whether the pane the keyboard is in is the **local** one.
        local: bool,
        /// The filter the pane already has — the panel starts with it.
        current: String,
    },
}

impl FileOp {
    /// Whether the operation is on a server.
    pub fn is_remote(&self) -> bool {
        match self {
            FileOp::Rename { local, .. }
            | FileOp::Move { local, .. }
            | FileOp::NewFolder { local, .. }
            | FileOp::Delete { local, .. } => !local,
            FileOp::Duplicate { .. } | FileOp::NewFile { .. } | FileOp::Chmod { .. } => true,
            // Read or set on screen; nothing is sent after the dialog opens.
            FileOp::Properties { .. } | FileOp::Filter { .. } => false,
        }
    }
}

impl FileOp {
    /// The **name** of the operation, as a person reads it.
    ///
    /// The words are the **catalogue's**, because a person reads them.
    pub fn name(&self) -> String {
        match self {
            FileOp::Rename { .. } => tr!("file-ops.operation.rename"),
            FileOp::Move { .. } => tr!("file-ops.operation.move"),
            FileOp::Duplicate { .. } => tr!("file-ops.operation.copy"),
            FileOp::NewFolder { .. } => tr!("file-ops.operation.mkdir"),
            FileOp::NewFile { .. } => tr!("file-ops.operation.create-file"),
            FileOp::Delete { .. } => tr!("file-ops.operation.remove"),
            FileOp::Properties { .. } => tr!("file-ops.operation.properties"),
            FileOp::Chmod { .. } => tr!("file-ops.operation.permissions"),
            FileOp::Filter { .. } => tr!("file-ops.operation.filter"),
        }
    }

    /// The **button** that applies the operation — and the one `Enter` picks.
    ///
    /// The **delete** has none: its answer is *Cancel*, because the wrong
    /// answer there costs something.
    pub fn default_button(&self) -> &'static str {
        match self {
            FileOp::Rename { .. } => RENAME,
            FileOp::Move { .. } => MOVE,
            FileOp::Duplicate { .. } => DUPLICATE,
            FileOp::NewFolder { .. } | FileOp::NewFile { .. } => CREATE,
            FileOp::Delete { .. } => CANCEL,
            FileOp::Properties { .. } => CANCEL,
            FileOp::Chmod { .. } => APPLY,
            FileOp::Filter { .. } => FILTER,
        }
    }
}

/// What the window is waiting for the server's **attributes** for.
///
/// The attributes are **not** in the listing — the pane's model has no field
/// for a mode — so the panel opens when the answer arrives, and this says
/// which panel it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatPurpose {
    /// The **properties** panel.
    Properties,
    /// The **permission editor**.
    Permissions,
}

/// The **new path** of a new folder — or why the folder may not be made.
///
/// ## The rules
///
/// * the name may not be **empty**;
/// * the name may not hold a `/` — a path is a move and not a name;
/// * the name may not be **one that is already there**.
pub fn new_folder_target(
    directory: &str,
    new_name: &str,
    existing: &[String],
) -> Result<String, FileOpsError> {
    let name = new_name.trim();
    if name.is_empty() {
        return Err(FileOpsError::RenameEmpty);
    }
    if name.contains('/') || name.contains('\\') {
        return Err(FileOpsError::RenamePath);
    }
    if existing.iter().any(|other| other == name) {
        return Err(FileOpsError::RenameExists {
            name: name.to_string(),
        });
    }
    Ok(join_remote(directory, name))
}

/// The **new path** of a renamed entry — or why it may not be renamed.///
/// ## The rules
///
/// * the name may not be **empty**;
/// * the name may not hold a `/` — a path is a move and not a rename;
/// * the name may not be **the name that is already there** — and not the
///   name of another entry of the same directory, because the v3 `RENAME`
///   refuses a target that exists.
pub fn rename_target(
    directory: &str,
    current_name: &str,
    new_name: &str,
    existing: &[String],
) -> Result<String, FileOpsError> {
    let name = new_name.trim();
    if name.is_empty() {
        return Err(FileOpsError::RenameEmpty);
    }
    if name.contains('/') || name.contains('\\') {
        return Err(FileOpsError::RenamePath);
    }
    if name == current_name {
        return Err(FileOpsError::SameName);
    }
    if existing.iter().any(|other| other == name) {
        return Err(FileOpsError::RenameExists {
            name: name.to_string(),
        });
    }
    Ok(join_remote(directory, name))
}

/// The path of a name in a directory — the **server's** separator.
pub fn join_remote(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// The path of a name in a directory — **this machine's** separator.
///
/// The **local** side of the Files page: the path is this machine's own, so
/// the separator is the platform's and not the server's.
pub fn join_local(directory: &str, name: &str) -> String {
    std::path::Path::new(directory)
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// The name of a kind — the word a person reads.
///
/// The words are the **catalogue's**, because a person reads them and a
/// translator must be able to reach them.
fn kind_name(kind: RemoteEntryKind) -> String {
    match kind {
        RemoteEntryKind::Directory => tr!("file-ops.kind.directory"),
        RemoteEntryKind::File => tr!("file-ops.kind.file"),
        RemoteEntryKind::Symlink => tr!("file-ops.kind.symlink"),
        RemoteEntryKind::Other => tr!("file-ops.kind.other"),
    }
}
