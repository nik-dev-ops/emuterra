//! **One table of empty, error and loading states, and the remedy of each**.
//!
//! ## Why a table and not a sentence per panel
//!
//! Without it every list in the window would draw
//! `modal::list_empty_sentence()` — the one sentence *"nothing to choose from"* —
//! when it was empty, whatever the list was for and whatever had gone wrong.
//! That is the defect polish-bar #3 names: a sentence with **no remedy**, and
//! two different lists saying the same thing. The sidebar and the side tabs had
//! their own sentences beside it, so a third list could be added with a fourth
//! answer.
//!
//! The table is the one source. Its rows are the existing
//! [`crate::chrome::EmptyState`] — the type the sidebar, the side tabs and the
//! a11y tree already use — and the [`Remedy`] beside each row is what a person
//! can do about it.
//!
//! ## The three tables
//!
//! * [`EMPTY_STATES`] — one row per list that can have nothing in it.
//! * [`ERROR_STATES`] — the rows whose sentence has a `{path}` in it: the file
//!   that could not be read, named so a person can go and look at it.
//! * [`LOADING_STATES`] — the rows a list says while its data is still being
//!   read.
//!
//! `{path}` is substituted by [`error_state`] and never printed raw.

use std::sync::LazyLock;

use emuterra_session::tr;

use crate::chrome::EmptyState;

/// A list in the window that has an empty, an error and (where it reads
/// something) a loading state.
///
/// The enum is the discovery: a list that is added later and is not here has no
/// sentence, and `every_list_in_the_window_is_in_the_table` fails on the
/// missing row rather than on a screenshot somebody did not take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListId {
    /// The session tree in the sidebar.
    SessionTree,
    /// The **Tools** side tab — the tunnels of this window.
    ToolsTab,
    /// The **Macros** side tab — the macros of this machine.
    MacrosTab,
    /// The **SFTP** side tab — the remote side of the open session.
    SftpTab,
    /// The **remote file listing** itself — the SFTP side tab's rows and the
    /// Files tab's remote pane are two views over this one list.
    RemoteListing,
    /// The host manager's list of config hosts and bookmarks.
    HostManager,
    /// The import checklist's list of candidates.
    ImportChecklist,
    /// The folder checklist — the hosts directly in one folder.
    FolderChecklist,
    /// The list of saved presets in the new-host form.
    Presets,
    /// The SSH-config diagnostics list.
    Diagnostics,
    /// The keybindings panel's list of actions.
    Keybindings,
    /// The scrollback search's results.
    SearchResults,
    /// The **commands** the shell integration marked (the `OSC 133` list).
    Commands,
    /// The **Files tab**'s local pane.
    FilesLocal,
    /// The **transfer queue** in the Files tab.
    FilesQueue,
    /// The **command palette**'s list, when the filter matches nothing.
    CommandPalette,
}

impl ListId {
    /// Every list the table answers for.
    ///
    /// **One list, in one place**: the discovery test walks this and fails when
    /// a row is missing, so a variant added here without a [`StateRow`] is a
    /// test that goes red and not a list that says nothing.
    pub const ALL: &'static [ListId] = &[
        ListId::SessionTree,
        ListId::ToolsTab,
        ListId::MacrosTab,
        ListId::SftpTab,
        ListId::RemoteListing,
        ListId::HostManager,
        ListId::ImportChecklist,
        ListId::FolderChecklist,
        ListId::Presets,
        ListId::Diagnostics,
        ListId::Keybindings,
        ListId::SearchResults,
        ListId::Commands,
        ListId::FilesLocal,
        ListId::FilesQueue,
        ListId::CommandPalette,
    ];

    /// What the list is called in a test's failure message.
    ///
    /// An **identifier** and not a sentence: the name is a test's own label,
    /// written the way a key is written, and it is the same word in every
    /// language.
    pub fn name(self) -> &'static str {
        match self {
            ListId::SessionTree => "session-tree",
            ListId::ToolsTab => "tools-tab",
            ListId::MacrosTab => "macros-tab",
            ListId::SftpTab => "sftp-tab",
            ListId::RemoteListing => "remote-listing",
            ListId::HostManager => "host-manager",
            ListId::ImportChecklist => "import-checklist",
            ListId::FolderChecklist => "folder-checklist",
            ListId::Presets => "presets",
            ListId::Diagnostics => "diagnostics",
            ListId::Keybindings => "keybindings",
            ListId::SearchResults => "search-results",
            ListId::Commands => "commands",
            ListId::FilesLocal => "local-files",
            ListId::FilesQueue => "transfer-queue",
            ListId::CommandPalette => "command-palette",
        }
    }
}

/// How a person gets out of an empty or broken list.
///
/// The four kinds are listed here, and each is checked against the
/// program's own table rather than against a sentence written here:
///
/// * [`Remedy::Binding`] carries a **settings key** (for example
///   `ui.search_key`). The test finds it in `KEYBINDINGS` and parses its
///   default with `keybinds::is_sequence`.
/// * [`Remedy::MenuRow`] carries `"Menu → row"`. The menu before the arrow is
///   looked up in [`crate::chrome::MENU_ACTIONS`]; the row after it is the one
///   the sentence tells the person to open.
/// * [`Remedy::Command`] carries the command line without arguments, for
///   example `emt preset`. The test finds its command in the CLI's parser
///   tree — what `emt --help` prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// A key sequence: the settings key that holds it.
    Binding(&'static str),
    /// A menu row: `"Sessions → Import from SSH config…"`.
    MenuRow(&'static str),
    /// A command line, without arguments: `"emt preset"`.
    Command(&'static str),
    /// A feature that is not built yet.
    Phase(&'static str),
}

impl Remedy {
    /// The sentence a person reads for this remedy.
    ///
    /// A binding names the **key** and not the sequence: the sequence is the
    /// person's and may have been rebound, and a sentence that printed the
    /// default would be wrong for everyone who changed it.
    pub fn sentence(self) -> &'static str {
        match self {
            Remedy::Binding(key) => key,
            Remedy::MenuRow(row) => row,
            Remedy::Command(command) => command,
            Remedy::Phase(phase) => phase,
        }
    }
}

/// One row of [`EMPTY_STATES`] or [`ERROR_STATES`]: the list, its state and the
/// remedy.
///
/// The state is the **existing** [`crate::chrome::EmptyState`] and not a second
/// empty-state type: the sidebar already draws that type, and a second one
/// would be two answers to "what does an empty panel say".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateRow {
    /// The list this row answers for.
    pub list: ListId,
    /// The sentence, the action and the second line, as the window draws them.
    pub state: EmptyState,
    /// The way out, checked by the row's test.
    pub remedy: Remedy,
}

impl StateRow {
    /// The sentence alone, for a caller that draws one line.
    pub fn sentence(&self) -> &str {
        &self.state.sentence
    }
}

/// A row of [`LOADING_STATES`]: what a list says while it is still reading.
///
/// The row holds the **key** of its sentence and not the sentence: the thing
/// being read is named only where the row is drawn, so the sentence is read
/// out of the catalogue with the path filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadingRow {
    /// The list this row answers for.
    pub list: ListId,
    /// The **key** of the sentence, with `{ $path }` where the thing being read
    /// goes.
    pub sentence_key: &'static str,
}

impl LoadingRow {
    /// The sentence with `{ $path }` replaced by `path`.
    pub fn sentence_for(&self, path: &str) -> String {
        emuterra_session::i18n::translate_with(self.sentence_key, &[("path", path)])
    }
}

/// A row of [`ERROR_STATES`]: what a list says when it cannot be read.
///
/// The row holds the **key** of its sentence and not the sentence, for the
/// reason [`LoadingRow`] gives: the file that could not be read is named where
/// the error is built, and the key is checked against **both** catalogues by
/// the gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRow {
    /// The list this row answers for.
    pub list: ListId,
    /// The **key** of the sentence, with `{ $path }` where the file goes.
    pub sentence_key: &'static str,
    /// The action, when the row has one.
    pub action: Option<String>,
    /// The way out, checked by the row's test.
    pub remedy: Remedy,
}

impl ErrorRow {
    /// The sentence, with the path still in it.
    pub fn sentence(&self) -> String {
        emuterra_session::i18n::translate(self.sentence_key)
    }

    /// The sentence with `{ $path }` replaced by `path`.
    pub fn sentence_for(&self, path: &str) -> String {
        emuterra_session::i18n::translate_with(self.sentence_key, &[("path", path)])
    }
}

/// Builds a row. A small function and not a macro, so the table below reads as
/// a table.
fn row(
    list: ListId,
    sentence: impl Into<String>,
    action: Option<String>,
    action2: Option<String>,
    phase: Option<String>,
    remedy: Remedy,
) -> StateRow {
    StateRow {
        list,
        state: EmptyState {
            sentence: sentence.into(),
            icon: Some(empty_state_icon(list)),
            action,
            action2,
            phase,
        },
        remedy,
    }
}

/// The **icon** a list's empty state wears — 32 px, muted.
///
/// The list's **own** picture, and not a generic one: an empty list that wears
/// the picture of the thing it would hold says what it is for.
pub fn empty_state_icon(list: ListId) -> crate::icons::IconId {
    crate::icons::IconId(match list {
        ListId::SessionTree => "sessions",
        ListId::ToolsTab => "tunneling",
        ListId::MacrosTab => "macros",
        ListId::SftpTab => "sftp",
        ListId::RemoteListing => "sftp",
        ListId::HostManager => "servers",
        ListId::ImportChecklist => "import",
        ListId::FolderChecklist => "folder",
        ListId::Presets => "packages",
        ListId::Diagnostics => "config",
        ListId::Keybindings => "keyboard",
        ListId::SearchResults => "search",
        ListId::Commands => "commands",
        ListId::FilesLocal => "folder",
        ListId::FilesQueue => "sftp",
        ListId::CommandPalette => "search",
    })
}

/// **Every list's empty state, and its remedy.**
///
/// The table is a [`LazyLock`] and not a `const` because [`EmptyState`] holds
/// `String`s and because four of the sentences are the catalogue's own
/// (`tr!`) — a translated sentence has to be read when the table is first used,
/// not frozen into the binary. The lock is taken once and the table is then a
/// plain read.
fn build_empty_states() -> Vec<StateRow> {
    vec![
        row(
            ListId::SessionTree,
            tr!("empty-states.session-tree"),
            Some(tr!("empty-states.action.import-from-ssh-config")),
            Some(tr!("empty-states.action.new-session")),
            None,
            Remedy::MenuRow("Sessions → Import from SSH config…"),
        ),
        row(
            ListId::ToolsTab,
            tr!("empty-states.tools-tab"),
            Some(tr!("empty-states.action.add-a-tunnel")),
            None,
            None,
            Remedy::Command("emt tunnel"),
        ),
        row(
            ListId::MacrosTab,
            tr!("empty-states.macros-tab"),
            Some(tr!("empty-states.action.record-a-macro")),
            None,
            None,
            Remedy::Command("emt macro"),
        ),
        row(
            ListId::SftpTab,
            tr!("empty-states.sftp-tab"),
            Some(tr!("empty-states.action.new-session")),
            None,
            None,
            Remedy::MenuRow("Sessions → New session…"),
        ),
        row(
            ListId::RemoteListing,
            tr!("empty-states.remote-listing"),
            Some(tr!("empty-states.action.refresh-the-listing")),
            None,
            None,
            Remedy::Binding("sftp.refresh_key"),
        ),
        row(
            ListId::HostManager,
            tr!("empty-states.host-manager"),
            Some(tr!("empty-states.action.import-from-ssh-config")),
            None,
            None,
            Remedy::MenuRow("Sessions → Manage hosts…"),
        ),
        row(
            ListId::ImportChecklist,
            tr!("import-dialog.no-host-here-that-is"),
            Some(tr!("empty-states.action.import-from-another-program")),
            None,
            None,
            Remedy::MenuRow("Sessions → Import from another program…"),
        ),
        row(
            ListId::FolderChecklist,
            tr!("key-batch-dialog.no-host-is-directly-in"),
            Some(tr!("empty-states.action.new-session-in-this-folder")),
            None,
            None,
            Remedy::MenuRow("Sessions → New session…"),
        ),
        row(
            ListId::Presets,
            tr!("preset-dialog.none-saved-yet"),
            Some(tr!("empty-states.action.run-bookmark-preset")),
            None,
            None,
            Remedy::Command("emt bookmark preset"),
        ),
        row(
            ListId::Diagnostics,
            tr!(crate::diagnostics_page::CLEAN_SENTENCE),
            Some(tr!("empty-states.action.run-diagnostics")),
            None,
            None,
            Remedy::Command("emt diagnostics"),
        ),
        row(
            ListId::Keybindings,
            tr!("empty-states.keybindings"),
            Some(tr!("empty-states.action.run-keybinds-list")),
            None,
            None,
            Remedy::Command("emt keybinds"),
        ),
        row(
            ListId::SearchResults,
            tr!("empty-states.search-results"),
            Some(tr!("empty-states.action.esc-clears-the-search")),
            None,
            None,
            Remedy::Binding("ui.search_key"),
        ),
        row(
            ListId::Commands,
            tr!(crate::commands_page::EMPTY_SENTENCE),
            Some(tr!("empty-states.action.install-the-shell-integration")),
            None,
            None,
            Remedy::Command("emt shell-integration install"),
        ),
        row(
            ListId::FilesLocal,
            tr!("empty-states.files-local"),
            Some(tr!("empty-states.action.change-the-local-start-dir")),
            None,
            None,
            Remedy::Command("emt config"),
        ),
        row(
            ListId::FilesQueue,
            tr!("empty-states.files-queue"),
            Some(tr!("empty-states.action.select-a-file")),
            None,
            None,
            Remedy::Binding("sftp.copy_key"),
        ),
        row(
            ListId::CommandPalette,
            tr!("command-palette.empty"),
            Some(tr!("empty-states.action.esc-clears-the-search")),
            None,
            None,
            Remedy::Binding("ui.command_palette_key"),
        ),
    ]
}

/// The table as it was when it was first read — what a test iterates.
pub static EMPTY_STATES: LazyLock<Vec<StateRow>> = LazyLock::new(build_empty_states);

/// **The error rows.** Each sentence names the file that could not be read —
/// `{ $path }` — and an action a person can take.
pub static ERROR_STATES: LazyLock<Vec<ErrorRow>> = LazyLock::new(|| {
    vec![
        ErrorRow {
            list: ListId::HostManager,
            sentence_key: "empty-states.error.bookmarks",
            action: Some(tr!("empty-states.error-action.fix-or-diagnose")),
            remedy: Remedy::Command("emt diagnostics"),
        },
        ErrorRow {
            list: ListId::ImportChecklist,
            sentence_key: "empty-states.error.source",
            action: Some(tr!("empty-states.error-action.check-the-path")),
            remedy: Remedy::Command("emt import"),
        },
        ErrorRow {
            list: ListId::Diagnostics,
            sentence_key: "empty-states.error.ssh-config",
            action: Some(tr!("empty-states.error-action.fix-or-validate")),
            remedy: Remedy::Command("emt validate"),
        },
        ErrorRow {
            list: ListId::RemoteListing,
            sentence_key: "empty-states.error.remote-listing",
            action: Some(tr!("empty-states.action.refresh-the-listing")),
            remedy: Remedy::Binding("sftp.refresh_key"),
        },
        ErrorRow {
            list: ListId::FilesLocal,
            sentence_key: "empty-states.error.local-folder",
            action: Some(tr!("empty-states.error-action.fix-the-folder")),
            remedy: Remedy::Command("emt config"),
        },
    ]
});

/// **The loading rows**: what a list says while its data is being read.
pub static LOADING_STATES: LazyLock<Vec<LoadingRow>> = LazyLock::new(|| {
    vec![
        LoadingRow {
            list: ListId::ImportChecklist,
            sentence_key: "empty-states.loading.reading",
        },
        LoadingRow {
            list: ListId::Diagnostics,
            sentence_key: "empty-states.loading.reading-ssh-config",
        },
        LoadingRow {
            list: ListId::RemoteListing,
            sentence_key: "empty-states.loading.listing",
        },
    ]
});

/// The **button key** of a list's empty state's action, when the action is a
/// **button** the window can press.
///
/// ## Why only two lists have one
///
/// Because only two of the empty states say something the window can do from
/// **inside** the page that says it: the host manager's *Import from SSH
/// config…* opens the import checklist, and the checklist's *Import from
/// another program…* opens the step that asks where the hosts come from. Every
/// other action names a **key**, a **menu row** or a **command** — a way out
/// that is not a button on this page — and it stays a sentence.
///
/// ## Why a **key** and not the sentence
///
/// Because the button's **key** is what the window dispatches on, and the
/// sentence is what the button says: the two are different facts and a
/// button that carried its own words as its key would carry the catalogue's
/// sentence into the dispatch table.
pub fn empty_action_button(list: ListId) -> Option<&'static str> {
    match list {
        ListId::HostManager => Some(crate::hosts_page::IMPORT_FROM_CONFIG),
        ListId::ImportChecklist => Some(crate::hosts_page::IMPORT_FROM_OTHER),
        _ => None,
    }
}

/// The empty state of `list`.
///
/// Panics when the table has no row: a caller that names a list this table does
/// not answer for is a programming fault, and the discovery test is what keeps
/// it from shipping.
pub fn empty_state(list: ListId) -> EmptyState {
    // Built **now**, not read from the lazy table: the words are the catalogue's, and the
    // window changes its language while it runs.
    build_empty_states()
        .into_iter()
        .find(|row| row.list == list)
        .map(|row| row.state)
        .unwrap_or_else(|| panic!("`{}` has no empty state", list.name()))
}

/// The remedy of `list`.
pub fn remedy(list: ListId) -> Remedy {
    EMPTY_STATES
        .iter()
        .find(|row| row.list == list)
        .map(|row| row.remedy)
        .unwrap_or_else(|| panic!("`{}` has no empty state", list.name()))
}

/// The **error** state of `list`, with `path` put where the row says
/// `{ $path }`.
///
/// A list with no error row panics: an empty state that quietly stood in for a
/// failure would say "there is nothing here" about a file that could not be
/// read.
pub fn error_state(list: ListId, path: &str) -> EmptyState {
    let row = ERROR_STATES
        .iter()
        .find(|row| row.list == list)
        .unwrap_or_else(|| panic!("`{}` has no error state", list.name()));
    EmptyState {
        sentence: row.sentence_for(path),
        icon: Some(empty_state_icon(list)),
        action: row.action.clone(),
        action2: None,
        phase: None,
    }
}

/// The **action** of `list`'s error state — the words a person can act on.
///
/// The **sentence** names the file and the **action** is what a person does
/// about it, and a caller that wants only the action asks for it here instead
/// of building an [`EmptyState`] with a path it does not have.
pub fn error_action(list: ListId) -> Option<String> {
    ERROR_STATES
        .iter()
        .find(|row| row.list == list)
        .and_then(|row| row.action.clone())
}

/// The **loading** state of `list`, with `path` put where the row says
/// `{ $path }`; `None` when the list does not read anything.
pub fn loading_state(list: ListId, path: &str) -> Option<EmptyState> {
    LOADING_STATES
        .iter()
        .find(|row| row.list == list)
        .map(|row| EmptyState {
            sentence: row.sentence_for(path),
            icon: Some(empty_state_icon(list)),
            action: None,
            action2: None,
            phase: None,
        })
}
