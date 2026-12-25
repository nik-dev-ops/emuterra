//! The **session tree's** right-click menu — the model and the two panels it
//! needs.
//!
//! ## What this module is
//!
//! The tree of the sidebar has three kinds of place a person can point at:
//! the **empty space** below the rows, a **folder**, and a **host**. Each of
//! them has its own menu, and this module holds **the decisions** about what
//! those menus do — which target a click was on, what a name may be, what a
//! **delete** asks and what a **duplicate** is called.
//!
//! It is a module of **pure functions** for the reason every other panel in
//! this crate is one: a rule that lives in an event handler is a rule no test
//! can reach, and the rules here are the ones a person would state out loud
//! ("a folder that holds hosts is not deleted", "a duplicate gets a name that
//! is not taken").
//!
//! ## The menu itself is the **existing** widget
//!
//! The rows are [`crate::context_menu::ContextItem`]s and the panel is the
//! same context menu the terminal uses — the same look, the same keyboard
//! (arrows, `Enter`, `Esc`) and the same layer in the renderer. A second menu
//! widget would be a second answer to "what does a menu look like", and the
//! project keeps finding that defect.
//!
//! ## The writes go through **one** writer
//!
//! Every change this menu makes is written through
//! [`emuterra_session::bookmarks::BookmarkStore`] — the one place in the
//! program allowed to write `bookmarks.toml` (atomic, locked, with rotated
//! backups). The window and the shell write the same file the same way, and
//! the sidebar is re-read after every write, because the tree **is** the
//! visible proof that the change happened.

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow, SelectOption};
use emuterra_session::tr;

// ---------------------------------------------------------------------------
// The target
// ---------------------------------------------------------------------------

/// What the menu was opened **on**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The empty space of the sidebar — below the rows, or beside them.
    Empty,
    /// A **folder**, by its full path (`B/C`).
    Folder(String),
    /// A **host**, by its alias.
    Host(String),
}

impl Target {
    /// The folder's path, when this target is a folder.
    pub fn folder(&self) -> Option<&str> {
        match self {
            Target::Folder(path) => Some(path.as_str()),
            _ => None,
        }
    }

    /// The host's alias, when this target is a host.
    pub fn host(&self) -> Option<&str> {
        match self {
            Target::Host(alias) => Some(alias.as_str()),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// The names
// ---------------------------------------------------------------------------

/// Why a name cannot be used — and `None` when it can.
///
/// ## The rules, and each one is a **refusal** with a reason
///
/// * **An empty name is refused.** A folder or a host with no name cannot be
///   drawn and cannot be found again.
/// * **A name with a path separator in it is refused** for a **host's** name:
///   a folder is named by its path, and a host whose name carries a `/` would
///   be a folder of its own in every place that reads the name as a path.
/// * **A name that ends in a separator is refused** for a **folder**: `B/` and
///   `B` are one folder, and a name that says two spellings of one folder is
///   a name that cannot be compared.
pub fn name_problem(name: &str, folder: bool) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some(tr!("tree-menu.name-empty-message"));
    }
    if folder {
        if trimmed.ends_with('/') {
            return Some(tr!(
                "tree-menu.folder-name-ends-with-separator",
                "name" => trimmed,
                "plain" => trimmed.trim_end_matches('/')
            ));
        }
    } else if trimmed.contains('/') {
        return Some(tr!(
            "tree-menu.host-name-with-separator",
            "name" => trimmed
        ));
    }
    None
}

/// The name a **duplicate** of `name` gets.
///
/// It is `name` and the word *copy*, and then a number — because the copy of
/// a copy is still a copy, and a program that refused to copy a copy would
/// be a program that refuses to copy anything twice.
///
/// `taken` says whether a name is already used; it is an **argument** and not
/// a lookup inside this function, because the window and the shell must ask
/// the **same** store and not two different ones.
pub fn duplicate_name(name: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    let first = tr!("tree-menu.duplicate-name", "name" => name);
    if !taken(&first) {
        return first;
    }
    for n in 2..1000 {
        let candidate = tr!(
            "tree-menu.duplicate-name-numbered",
            "name" => name,
            "n" => &n.to_string()
        );
        if !taken(&candidate) {
            return candidate;
        }
    }
    tr!("tree-menu.duplicate-name", "name" => name)
}

// ---------------------------------------------------------------------------
// The prompt
// ---------------------------------------------------------------------------

/// What the tree's menu asks the person.
///
/// Two shapes — a **name** and a **confirmation** — and the **kind** says
/// what the answer means. The kind is a separate field and not a flag on the
/// panel, because "a name for a new folder" and "a name for a host" are the
/// same question with different consequences, and a panel that could not tell
/// them apart would write a folder where a host was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    /// A **name** is asked for.
    Name(NamePrompt),
    /// A **confirmation** is asked for.
    Confirm(ConfirmPrompt),
}

/// The question of a **name**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamePrompt {
    /// The panel's title.
    pub title: String,
    /// The label of the name row.
    pub label: String,
    /// The name the field starts with.
    pub initial: String,
    /// What the name is **for**.
    pub kind: NameKind,
}

/// What a name is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameKind {
    /// A **new folder** — under `parent`, or at the root when there is none.
    NewFolder { parent: Option<String> },
    /// A **new subfolder** — under `parent`.
    NewSubfolder { parent: String },
    /// The **folder's** new name.
    RenameFolder { path: String },
    /// The **host's** new name.
    RenameHost { alias: String },
    /// A session tab's display title.
    RenameTab { tab: usize },
    /// The **folder** the host moves into — empty means "no folder".
    MoveToFolder { alias: String },
}

/// The question of a **confirmation**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmPrompt {
    /// The panel's title.
    pub title: String,
    /// What is deleted, in a sentence.
    pub message: String,
    /// The label of the button that does it.
    pub ok_label: String,
    /// What is confirmed.
    pub kind: ConfirmKind,
}

/// What is confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    /// The **folder** — and it holds nothing, or the question would not be
    /// asked.
    DeleteFolder { path: String },
    /// The **host**.
    DeleteHost { alias: String },
}

/// The prompt that asks for a **new folder**'s name.
pub fn new_folder_prompt(parent: Option<&str>) -> Prompt {
    let (title, label) = match parent {
        Some(_) => (tr!("tree-menu.new-subfolder"), tr!("tree-menu.subfolder")),
        None => (tr!("tree-menu.new-folder"), tr!("tree-menu.folder")),
    };
    let kind = match parent {
        Some(p) => NameKind::NewSubfolder {
            parent: p.to_string(),
        },
        None => NameKind::NewFolder { parent: None },
    };
    Prompt::Name(NamePrompt {
        title,
        label,
        initial: String::new(),
        kind,
    })
}

/// The prompt that asks for a **folder's** new name.
pub fn rename_folder_prompt(path: &str) -> Prompt {
    Prompt::Name(NamePrompt {
        title: tr!("tree-menu.rename-folder"),
        label: tr!("tree-menu.name"),
        initial: path.to_string(),
        kind: NameKind::RenameFolder {
            path: path.to_string(),
        },
    })
}

/// The prompt that asks for a **host's** new name.
pub fn rename_host_prompt(alias: &str) -> Prompt {
    Prompt::Name(NamePrompt {
        title: tr!("tree-menu.rename-host"),
        label: tr!("tree-menu.name"),
        initial: alias.to_string(),
        kind: NameKind::RenameHost {
            alias: alias.to_string(),
        },
    })
}

/// The prompt that asks for a session tab's display title.
pub fn rename_tab_prompt(tab: usize, title: &str) -> Prompt {
    Prompt::Name(NamePrompt {
        title: tr!("tree-menu.rename-tab-title", "name" => title),
        label: tr!("tree-menu.name"),
        initial: title.to_string(),
        kind: NameKind::RenameTab { tab },
    })
}

/// The prompt that asks for the **folder** a host moves into.
pub fn move_to_folder_prompt(alias: &str) -> Prompt {
    Prompt::Name(NamePrompt {
        title: tr!("tree-menu.move-to-folder"),
        label: tr!("tree-menu.folder"),
        // Empty means "no folder": the host goes to the top of the tree.
        initial: String::new(),
        kind: NameKind::MoveToFolder {
            alias: alias.to_string(),
        },
    })
}

/// The prompt that asks whether a **folder** is deleted.
///
/// The message says **how many hosts** are in it, so the answer is informed —
/// and a folder that holds hosts is never asked about: the store refuses it
/// before this question is reached.
pub fn delete_folder_prompt(path: &str, hosts: usize) -> Prompt {
    let message = if hosts == 0 {
        tr!("tree-menu.delete-empty-message")
    } else {
        tr!(
            delete_folder_message_key(hosts),
            "hosts" => &hosts.to_string()
        )
    };
    Prompt::Confirm(ConfirmPrompt {
        title: tr!("tree-menu.delete-folder", "path" => path),
        message,
        ok_label: tr!("tree-menu.delete"),
        kind: ConfirmKind::DeleteFolder {
            path: path.to_string(),
        },
    })
}

/// The **key** of the sentence that says how many hosts a deleted folder holds.
///
/// The count is a **plural**, and the plural is the catalogue's business: the
/// English sentence says *host* and *hosts*, the Serbian one says *host*,
/// *hosta* and *hostova*. The window asks the catalogue which category the
/// count is and reads the row that category names.
fn delete_folder_message_key(hosts: usize) -> &'static str {
    match emuterra_session::i18n::plural_category(hosts as u64) {
        emuterra_session::i18n::PluralCategory::One => "tree-menu.delete-folder-one",
        emuterra_session::i18n::PluralCategory::Few => "tree-menu.delete-folder-few",
        emuterra_session::i18n::PluralCategory::Many => "tree-menu.delete-folder-many",
    }
}

/// The prompt that asks whether a **host** is deleted.
pub fn delete_host_prompt(alias: &str) -> Prompt {
    Prompt::Confirm(ConfirmPrompt {
        title: tr!("tree-menu.delete-host", "alias" => alias),
        message: tr!("tree-menu.delete-host-message"),
        ok_label: tr!("tree-menu.delete"),
        kind: ConfirmKind::DeleteHost {
            alias: alias.to_string(),
        },
    })
}

/// The **path** of a folder inside another one.
///
/// `None` as the parent means the root, and the name is then the whole path.
/// The separator is the store's own (`/`), so the path the window writes and
/// the path the store compares are the same string.
pub fn child_path(parent: Option<&str>, name: &str) -> String {
    let name = name.trim();
    match parent.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => format!("{p}{}{name}", emuterra_session::bookmarks::FOLDER_SEPARATOR),
        None => name.to_string(),
    }
}

// ---------------------------------------------------------------------------
// The panels
// ---------------------------------------------------------------------------

/// The key of the **name** row.
pub const NAME: &str = "name";
/// The key of the **OK** button.
pub const OK: &str = "ok";
/// The key of the **Cancel** button.
pub const CANCEL: &str = "cancel";

/// The prompt that edits a tab's visible title. Empty clears the custom title.
pub fn rename_tab_modal(title: &str, initial: &str) -> Modal {
    let mut modal = name_modal(title, &tr!("tree-menu.name"), initial);
    if let Some(index) = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Buttons { .. }))
    {
        if let Some(ModalRow::Buttons { buttons, .. }) = modal.rows.get_mut(index) {
            buttons[0].label = tr!("tree-menu.rename-action");
        }
        modal
            .rows
            .insert(index, ModalRow::Help(tr!("tree-menu.rename-tab-help")));
    }
    modal
}

/// The panel that asks for a **name**.
///
/// One input and two buttons, and **no new kind of control**: the window has
/// two form primitives ([`crate::modal::Modal`] and [`crate::field::Field`])
/// and a third would be a second answer to "how does a person type a value
/// into this window".
///
/// The first focusable row is the **name**: a panel whose first keypress goes
/// somewhere else is a panel a person has to hunt in, and the name is the one
/// value every one of these panels asks for.
pub fn name_modal(title: &str, label: &str, initial: &str) -> Modal {
    name_modal_with_choices(title, label, initial, &[])
}

/// The key of the pick list of existing folders in a move prompt.
pub const FOLDER_PICK: &str = "folder-pick";

/// As [`name_modal`], with a pick list of existing `folders` above the name row
/// (the first choice is "no folder"). The typed name still wins when it is not
/// empty. The title is the panel's own title bar: it is not repeated as a heading.
pub fn name_modal_with_choices(
    title: &str,
    label: &str,
    initial: &str,
    folders: &[String],
) -> Modal {
    name_modal_with_verb(
        title,
        label,
        initial,
        folders,
        ModalButton::new(OK, tr!("button-save")),
    )
}

impl NameKind {
    /// The verb of the panel's primary button (never "OK").
    pub fn verb(&self) -> String {
        match self {
            NameKind::NewFolder { .. } | NameKind::NewSubfolder { .. } => tr!("button-create"),
            NameKind::RenameFolder { .. }
            | NameKind::RenameHost { .. }
            | NameKind::RenameTab { .. } => tr!("tree-menu.rename-action"),
            NameKind::MoveToFolder { .. } => tr!("tree-menu.move-action"),
        }
    }

    /// The panel's primary button, named by [`NameKind::verb`].
    pub fn verb_button(&self) -> ModalButton {
        match self {
            NameKind::NewFolder { .. } | NameKind::NewSubfolder { .. } => {
                ModalButton::new(OK, tr!("button-create"))
            }
            NameKind::RenameFolder { .. }
            | NameKind::RenameHost { .. }
            | NameKind::RenameTab { .. } => ModalButton::new(OK, tr!("tree-menu.rename-action")),
            NameKind::MoveToFolder { .. } => ModalButton::new(OK, tr!("tree-menu.move-action")),
        }
    }
}

/// As [`name_modal_with_choices`], with the primary button named `verb`.
pub fn name_modal_with_verb(
    title: &str,
    label: &str,
    initial: &str,
    folders: &[String],
    primary: ModalButton,
) -> Modal {
    let mut rows = Vec::new();
    if !folders.is_empty() {
        let mut options = vec![SelectOption::new("", tr!("tree-menu.top-of-tree"))];
        options.extend(folders.iter().map(|f| SelectOption::new(f, f.clone())));
        rows.push(ModalRow::Select {
            key: FOLDER_PICK.to_string(),
            label: tr!("tree-menu.existing-folders"),
            options,
            selected: 0,
        });
    }
    rows.extend([
        ModalRow::Input {
            key: NAME.to_string(),
            label: label.to_string(),
            field: Field::with_text(initial),
        },
        ModalRow::Buttons {
            buttons: vec![
                // The verb is the action the panel exists for.
                primary.primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            // **OK** is the default: the panel exists to answer a question, and
            // a default of *Cancel* would throw the answer away on a stray
            // `Enter`.
            selected: 0,
        },
    ]);
    Modal::new(title, rows).with_help_kind("tree-menu-name-modal-with-choices")
}

/// The panel that asks **"are you sure?"**.
///
/// ## Why **Cancel** is the default here
///
/// Because this panel is the one that **destroys** something. Every other
/// panel in the program has a default that *does* the thing it was opened
/// for, and this one is the exception on purpose: a stray `Enter` must not
/// delete a host.
///
/// The message is **the whole** of the panel's warning: what is deleted, and
/// how many things go with it, so the answer is informed.
pub fn confirm_modal(title: &str, message: &str, ok_label: &str) -> Modal {
    let rows = vec![
        ModalRow::Text(message.to_string()),
        ModalRow::Buttons {
            buttons: vec![
                // The **OK** of this panel is always *Delete* — the panel
                // exists to destroy something — so it is the **destructive
                // primary**: it wears the danger fill and it stands where the
                // panel's action stands.
                ModalButton::new(OK, ok_label).destructive_primary(),
                ModalButton::new(CANCEL, tr!("button-cancel")),
            ],
            // **Cancel** is the default — the reason this module's own doc
            // gives.
            selected: 1,
        },
    ];
    Modal::new_with_first_row(title, rows, crate::modal::FirstRowKind::Question)
        .with_help_kind("tree-menu-confirm-modal")
}

/// The name the panel collected, trimmed.
///
/// `None` when the name is empty — the caller refuses it with the panel's own
/// reason, and a panel that closed on an empty name would throw away what
/// the person typed.
pub fn read_name(values: &[(String, String)]) -> Option<String> {
    values
        .iter()
        .find(|(k, _)| k == NAME)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_name_is_refused() {
        assert!(name_problem("", false).is_some());
        assert!(name_problem("   ", false).is_some());
        assert!(name_problem("", true).is_some());
    }

    #[test]
    fn a_host_name_cannot_carry_a_separator() {
        assert!(name_problem("a/b", false).is_some());
        assert!(name_problem("a/b", true).is_none(), "a folder may");
    }

    #[test]
    fn a_duplicates_name_is_not_taken() {
        let name = duplicate_name("web-1", |_| false);
        assert_eq!(name, "web-1 copy");
        let second = duplicate_name("web-1", |c| c == "web-1 copy");
        assert_eq!(second, "web-1 copy 2");
    }

    #[test]
    fn the_confirm_panel_defaults_to_cancel() {
        let modal = confirm_modal("Delete", "the host `web-1`", "Delete");
        let buttons = modal
            .rows
            .iter()
            .find_map(|r| match r {
                ModalRow::Buttons { buttons, selected } => Some((buttons, *selected)),
                _ => None,
            })
            .expect("the panel has a button row");
        assert_eq!(
            buttons.1, 1,
            "the second button is the default, and it is Cancel"
        );
        assert_eq!(buttons.0[1].key, CANCEL);
    }

    /// The delete questions are questions with the name, and their
    /// bodies never repeat that name.
    #[test]
    fn the_delete_questions_name_the_subject_and_the_body_does_not_repeat_it() {
        let Prompt::Confirm(folder) = delete_folder_prompt("PROD/EU", 0) else {
            panic!("a folder delete question")
        };
        assert_eq!(folder.title, "Delete folder \"PROD/EU\"?");
        assert!(!folder.message.contains("PROD/EU"), "{}", folder.message);
        let Prompt::Confirm(host) = delete_host_prompt("web-1") else {
            panic!("a host delete question")
        };
        assert_eq!(host.title, "Delete host \"web-1\"?");
        assert!(!host.message.contains("web-1"), "{}", host.message);
    }
}
