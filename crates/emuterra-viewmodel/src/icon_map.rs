//! The **command table**: which icon every command of the window draws.
//!
//! ## Why a table and not a `match` in every painter
//!
//! Because the question "do two different commands draw the same picture?" is a
//! question about **the whole window**, and a `match` in every painter answers it
//! only one painter at a time. A table is one list, and the question is one loop.
//!
//! ## The three columns
//!
//! * `id` — the **command**: what the control *does*. Two controls that do the
//!   same thing carry the same `id`, on whatever surfaces they are drawn.
//! * `key` — the **identity the code asks with**. Every row's key is unique, and
//!   the painters ask with it, so a painter and the table cannot disagree about
//!   which control is which.
//! * `icon` — the **use** the manifest answers ([`crate::icons::IconId`]).
//!
//! ## The rules the guard test checks
//!
//! * One command draws **one** picture on **every** surface it is on.
//! * Two **different** commands draw different pictures — unless the pair is
//!   listed in [`INTENDED_SHARING`], which says *why* the two are one picture.
//!
//! The manifest's own uses (the file behind a use, the badges) are **not** in
//! this table: a badge is a mark on a row, not a command, and the manifest's
//! `*_selected` uses are the selected variant of a row's own use.

use crate::icons::IconId;

/// One command's icon, and the key the code asks with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandIcon {
    /// The **command** — what the control does.
    pub id: &'static str,
    /// The **key** the code asks with. Unique in the table.
    pub key: &'static str,
    /// The **use** the manifest answers.
    pub icon: &'static str,
}

/// The window's **chrome**: the toolbar, the side tabs, the tab strip, the
/// session tree, the Files strip and the Settings categories.
///
/// Every row here is a **command** a person can press.
pub const COMMAND_ICONS: &[CommandIcon] = &[
    // --- the toolbar, left to right ---------------------------------------
    CommandIcon {
        id: "session.new",
        key: "toolbar.session",
        icon: "session_new",
    },
    CommandIcon {
        id: "sessions.show",
        key: "toolbar.sessions",
        icon: "sessions",
    },
    CommandIcon {
        id: "view.open",
        key: "toolbar.view",
        icon: "view",
    },
    CommandIcon {
        id: "split.menu",
        key: "toolbar.split",
        icon: "split",
    },
    CommandIcon {
        id: "multiexec.open",
        key: "toolbar.multi-exec",
        icon: "multiexec",
    },
    CommandIcon {
        id: "tunnel.open",
        key: "toolbar.tunneling",
        icon: "tunneling",
    },
    CommandIcon {
        id: "tabs.close-all",
        key: "toolbar.close-all-tabs",
        icon: "close",
    },
    CommandIcon {
        id: "settings.open",
        key: "toolbar.settings",
        icon: "settings",
    },
    CommandIcon {
        id: "help.open",
        key: "toolbar.help",
        icon: "help",
    },
    // --- the side tabs -----------------------------------------------------
    CommandIcon {
        id: "sessions.show",
        key: "side-tab.sessions",
        icon: "sessions",
    },
    CommandIcon {
        id: "tools.open",
        key: "side-tab.tools",
        icon: "tools",
    },
    CommandIcon {
        id: "macros.open",
        key: "side-tab.macros",
        icon: "macros",
    },
    CommandIcon {
        id: "files.open",
        key: "side-tab.sftp",
        icon: "sftp",
    },
    // --- the tab strip -----------------------------------------------------
    CommandIcon {
        id: "session.local",
        key: "tab.local",
        icon: "local",
    },
    CommandIcon {
        id: "host.open",
        key: "tab.remote",
        icon: "host",
    },
    CommandIcon {
        id: "session.serial",
        key: "tab.serial",
        icon: "serial",
    },
    CommandIcon {
        id: "settings.open",
        key: "tab.settings",
        icon: "settings",
    },
    CommandIcon {
        id: "files.open",
        key: "tab.files",
        icon: "sftp",
    },
    CommandIcon {
        id: "help.open",
        key: "tab.help",
        icon: "help",
    },
    CommandIcon {
        id: "diagnostics.open",
        key: "tab.diagnostics",
        // Not the gear-with-a-mark ("config"): at tab size it reads as the
        // Settings tab's gear.
        icon: "diagnostics",
    },
    CommandIcon {
        id: "commands.open",
        key: "tab.commands",
        icon: "commands",
    },
    CommandIcon {
        id: "form.open",
        key: "tab.form",
        icon: "form",
    },
    // The **Hosts page** and the **Keybindings page** are tabs in the strip
    // now, and each tab carries its own picture — the same rule the other
    // pages' tabs keep.
    CommandIcon {
        // The **same command** as the host manager's pop-up: the page is the
        // manager, drawn in the band — one command, one picture.
        id: "host.open",
        key: "tab.hosts",
        icon: "host",
    },
    CommandIcon {
        id: "keybindings.open",
        key: "tab.keybindings",
        icon: "keyboard",
    },
    // --- the session tree's rows -------------------------------------------
    CommandIcon {
        id: "row.folder.closed",
        key: "row.folder",
        icon: "folder",
    },
    CommandIcon {
        id: "row.folder.expanded",
        key: "row.folder-open",
        icon: "folder_open",
    },
    CommandIcon {
        id: "host.open",
        key: "row.session",
        icon: "host",
    },
    CommandIcon {
        id: "session.local",
        key: "row.local",
        icon: "local",
    },
    CommandIcon {
        id: "session.serial",
        key: "row.serial",
        icon: "serial",
    },
    // --- the Files strip's buttons -----------------------------------------
    CommandIcon {
        id: "files.up",
        key: "sftp-tool.up",
        icon: "sftp_up",
    },
    CommandIcon {
        id: "files.refresh",
        key: "sftp-tool.refresh",
        icon: "sftp_refresh",
    },
    CommandIcon {
        id: "files.download",
        key: "sftp-tool.download",
        icon: "sftp_download",
    },
    CommandIcon {
        id: "files.upload",
        key: "sftp-tool.upload",
        icon: "sftp_upload",
    },
    CommandIcon {
        id: "files.upload-folder",
        key: "sftp-tool.upload-folder",
        icon: "sftp_upload_folder",
    },
    CommandIcon {
        id: "files.new-folder",
        key: "sftp-tool.new-folder",
        icon: "sftp_new_folder",
    },
    CommandIcon {
        id: "files.new-file-tool",
        key: "sftp-tool.new-file",
        icon: "sftp_new_file",
    },
    CommandIcon {
        id: "files.delete-tool",
        key: "sftp-tool.delete",
        icon: "sftp_delete",
    },
    CommandIcon {
        id: "files.hidden-tool",
        key: "sftp-tool.hidden",
        icon: "sftp_hidden",
    },
    CommandIcon {
        id: "files.sudo-tool",
        key: "sftp-tool.sudo",
        icon: "sftp_sudo",
    },
    CommandIcon {
        id: "files.copy-path-tool",
        key: "sftp-tool.copy-path",
        icon: "sftp_copy_path",
    },
    CommandIcon {
        id: "files.path-to-terminal-tool",
        key: "sftp-tool.path-to-terminal",
        icon: "sftp_path_to_terminal",
    },
    CommandIcon {
        id: "files.follow-tool",
        key: "sftp-tool.follow",
        icon: "sftp_follow",
    },
    // --- the Files page's own toolbar ---------------------------------------
    CommandIcon {
        id: "files.rename",
        key: "files-tool.rename",
        icon: "files_rename",
    },
    CommandIcon {
        id: "files.copy",
        key: "files-tool.copy",
        icon: "files_copy",
    },
    CommandIcon {
        id: "files.move",
        key: "files-tool.move",
        icon: "files_move",
    },
    CommandIcon {
        id: "files.sync",
        key: "files-tool.sync",
        icon: "files_sync",
    },
    CommandIcon {
        id: "files.properties",
        key: "files-tool.properties",
        icon: "files_properties",
    },
    CommandIcon {
        id: "files.permissions",
        key: "files-tool.permissions",
        icon: "files_permissions",
    },
    CommandIcon {
        id: "files.edit",
        key: "files-tool.edit",
        icon: "files_edit",
    },
    CommandIcon {
        id: "files.delete",
        key: "files-tool.delete",
        icon: "files_delete",
    },
    // The Files page's **More** button — the menu that holds the pane's
    // commands that do not fit in the row.
    CommandIcon {
        id: "files.more",
        key: "files-tool.more",
        icon: "files_more",
    },
    // --- the Files pane's rows ---------------------------------------------
    CommandIcon {
        id: "files.entry-file",
        key: "entry.file",
        icon: "entry_file",
    },
    CommandIcon {
        id: "files.entry-symlink",
        key: "entry.symlink",
        icon: "entry_symlink",
    },
    // --- the Settings categories -------------------------------------------
    CommandIcon {
        id: "settings.general",
        key: "settings.general",
        icon: "settings",
    },
    CommandIcon {
        id: "settings.appearance",
        key: "settings.appearance",
        icon: "appearance",
    },
    CommandIcon {
        id: "settings.terminal",
        key: "settings.terminal",
        icon: "terminal",
    },
    CommandIcon {
        id: "settings.mouse",
        key: "settings.mouse",
        icon: "mouse",
    },
    CommandIcon {
        id: "settings.keyboard",
        key: "settings.keyboard",
        icon: "keyboard",
    },
    CommandIcon {
        id: "settings.shell",
        key: "settings.shell",
        icon: "shell",
    },
    CommandIcon {
        id: "settings.ssh",
        key: "settings.ssh",
        icon: "ssh",
    },
    CommandIcon {
        id: "files.open",
        key: "settings.transfer",
        icon: "sftp",
    },
    CommandIcon {
        id: "tunnel.open",
        key: "settings.tunnels",
        icon: "tunneling",
    },
    CommandIcon {
        id: "assistant.open",
        key: "settings.ai",
        icon: "ai",
    },
    CommandIcon {
        id: "settings.search",
        key: "settings.search",
        icon: "search",
    },
    CommandIcon {
        id: "settings.advanced",
        key: "settings.advanced",
        icon: "advanced",
    },
];

/// The window's **dialogs**: the picture in the panel's own frame.
///
/// A dialog is a command's *answer*, and the picture says **what the panel is
/// about** — the same command the panel belongs to, and nothing more.
pub const DIALOG_ICONS: &[CommandIcon] = &[
    // --- the assistant -----------------------------------------------------
    CommandIcon {
        id: "assistant.open",
        key: "dialog.ai-palette",
        icon: "ai",
    },
    CommandIcon {
        id: "assistant.open",
        key: "dialog.ai-suggestion",
        icon: "ai",
    },
    CommandIcon {
        id: "assistant.open",
        key: "dialog.ai-no-profile",
        icon: "ai",
    },
    // --- the command palette ------------------------------------------------
    CommandIcon {
        id: "commands.open",
        key: "dialog.command-palette",
        icon: "commands",
    },
    // --- the clipboard ------------------------------------------------------
    CommandIcon {
        id: "clipboard.open",
        key: "dialog.copy-limit",
        icon: "clipboard",
    },
    CommandIcon {
        id: "clipboard.open",
        key: "dialog.paste",
        icon: "clipboard",
    },
    CommandIcon {
        id: "clipboard.open",
        key: "dialog.osc52",
        icon: "clipboard",
    },
    // --- the parallel run ----------------------------------------------------
    CommandIcon {
        id: "multiexec.open",
        key: "dialog.parallel",
        icon: "multiexec",
    },
    // --- the hosts -----------------------------------------------------------
    CommandIcon {
        id: "host.open",
        key: "dialog.host-picker",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.connect",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.typed-ssh",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.edit-session",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.host-details",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.host-manager",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.new-host",
        icon: "host",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.tree-prompt",
        icon: "host",
    },
    // --- the import and the export ------------------------------------------
    CommandIcon {
        id: "import.open",
        key: "dialog.import-source",
        icon: "import",
    },
    CommandIcon {
        id: "download.open",
        key: "dialog.export",
        icon: "download",
    },
    // --- the keys ------------------------------------------------------------
    CommandIcon {
        id: "keys.open",
        key: "dialog.keygen",
        icon: "key",
    },
    CommandIcon {
        id: "keys.open",
        key: "dialog.key-rotation",
        icon: "key",
    },
    CommandIcon {
        id: "keys.open",
        key: "dialog.key-run",
        icon: "key",
    },
    CommandIcon {
        id: "keys.open",
        key: "dialog.key-batch",
        icon: "key",
    },
    CommandIcon {
        id: "keybindings.open",
        key: "dialog.keybindings",
        icon: "keyboard",
    },
    // --- the folders ----------------------------------------------------------
    CommandIcon {
        id: "folder.open",
        key: "dialog.folder-key",
        icon: "folder",
    },
    CommandIcon {
        id: "folder.open",
        key: "dialog.drop-prompt",
        icon: "folder",
    },
    // --- the macros -----------------------------------------------------------
    CommandIcon {
        id: "macros.open",
        key: "dialog.macro-name",
        icon: "macros",
    },
    CommandIcon {
        id: "macros.open",
        key: "dialog.macro-edit",
        icon: "macros",
    },
    CommandIcon {
        id: "macros.open",
        key: "dialog.macro-steps",
        icon: "macros",
    },
    CommandIcon {
        id: "macros.open",
        key: "dialog.macro-export",
        icon: "macros",
    },
    // --- the presets -----------------------------------------------------------
    CommandIcon {
        id: "packages.open",
        key: "dialog.preset-save",
        icon: "packages",
    },
    // --- the tunnels -----------------------------------------------------------
    CommandIcon {
        id: "tunnel.open",
        key: "dialog.tunnel-form",
        icon: "tunneling",
    },
    CommandIcon {
        id: "tunnel.open",
        key: "dialog.tunnel-edit",
        icon: "tunneling",
    },
    CommandIcon {
        id: "tunnel.open",
        key: "dialog.tunnel-save",
        icon: "tunneling",
    },
    CommandIcon {
        id: "tunnel.open",
        key: "dialog.tunnel-action",
        icon: "tunneling",
    },
    // --- the shell --------------------------------------------------------------
    CommandIcon {
        id: "shell.open",
        key: "dialog.shell-integration",
        icon: "shell",
    },
    // --- the settings and the pages ----------------------------------------------
    CommandIcon {
        id: "settings.open",
        key: "dialog.syntax-editor",
        icon: "settings",
    },
    CommandIcon {
        id: "status.open",
        key: "dialog.status-details",
        icon: "status",
    },
    CommandIcon {
        id: "info.open",
        key: "dialog.licences",
        icon: "info",
    },
    CommandIcon {
        id: "download.open",
        key: "dialog.update",
        icon: "download",
    },
    CommandIcon {
        id: "warning.open",
        key: "dialog.crash-report",
        icon: "warning",
    },
    // --- the window ---------------------------------------------------------------
    CommandIcon {
        id: "view.open",
        key: "dialog.move-to-window",
        icon: "view",
    },
    CommandIcon {
        id: "view.open",
        key: "dialog.split-bookmark",
        icon: "view",
    },
    CommandIcon {
        id: "exit.open",
        key: "dialog.close-confirm",
        icon: "exit",
    },
    // --- the session and the files -------------------------------------------------
    CommandIcon {
        id: "session.prompt",
        key: "dialog.prompt",
        icon: "session",
    },
    // The two panels the **demo** configuration opens: the copy that is over
    // the limit and the SSH offer the demo host makes.
    CommandIcon {
        id: "clipboard.open",
        key: "dialog.demo-copy-limit",
        icon: "clipboard",
    },
    CommandIcon {
        id: "host.open",
        key: "dialog.demo-typed-ssh",
        icon: "host",
    },
    CommandIcon {
        id: "files.open",
        key: "dialog.files-edit",
        icon: "sftp",
    },
    CommandIcon {
        id: "files.open",
        key: "dialog.files-conflict",
        icon: "sftp",
    },
    CommandIcon {
        id: "files.open",
        key: "dialog.files-sync",
        icon: "sftp",
    },
    CommandIcon {
        id: "files.open",
        key: "dialog.file-ops",
        icon: "sftp",
    },
];

/// The pairs of commands that **do** share a picture, and why.
///
/// Every pair here is one *subject* drawn by two commands: the gear is the
/// settings family's mark and the General category is part of the settings
/// family, and the console picture is both "a session" and "the terminal".
/// A pair that is not one subject is a finding, not an exception.
pub const INTENDED_SHARING: &[(&str, &str)] = &[
    // The gear is the settings family's mark: the Settings **button** and the
    // **General** category are the same subject seen from two sides.
    ("settings.general", "settings.open"),
    ("settings.terminal", "session.prompt"),
    ("keybindings.open", "settings.keyboard"),
    // A **folder** is a folder: the tree's closed group row and the panel that
    // asks for a folder are one subject.
    ("folder.open", "row.folder.closed"),
    ("shell.open", "settings.shell"),
    ("assistant.open", "settings.ai"),
];

/// The **use** the command with the given **key** draws, or `None` when the
/// table has no such key.
///
/// `None` is a **defect**, not an outcome: the guard test says so, and a
/// painter that asked for a key the table does not have has nothing to draw.
pub fn icon_for_key(key: &str) -> Option<IconId> {
    all_rows()
        .find(|row| row.key == key)
        .map(|row| IconId(row.icon))
}

/// The **use** the command draws, or `None` when the table has no such command.
pub fn icon_for_command(id: &str) -> Option<IconId> {
    all_rows()
        .find(|row| row.id == id)
        .map(|row| IconId(row.icon))
}

/// Every row of both tables.
pub fn all_rows() -> impl Iterator<Item = &'static CommandIcon> {
    COMMAND_ICONS.iter().chain(DIALOG_ICONS.iter())
}
