//! When a written setting takes effect in a running window (re-exported as
//! `defaults::applies`).

/// When a written value takes effect in a **running** window.
///
/// A key that cannot says so beside its control, in `config set`'s output and
/// in the schema dump — and all three read [`applies`], so they cannot
/// disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applies {
    /// The running window follows the write (or reads the value on each use).
    Live,
    /// Sessions opened after the write use it; open ones keep their values.
    NewSession,
    /// Read once when the process, the window or its renderer starts.
    Restart,
}

/// The keys that are read once at start and need a restart.
///
/// Each one was checked against its reader: the window's renderer and display
/// backend are chosen when the window is created, the IPC endpoint and the
/// single-instance claim are made before it exists, the crash handler, the
/// credential store and the vault's idle lock are installed at start, the
/// accessibility adapter must be attached before the window is mapped, and the
/// layout's restore and start-tab choices are *about* the start. The onboarding
/// flags are the window's own state (no Settings row) and are read at start.
pub const APPLIES_AFTER_RESTART: &[&str] = &[
    "cli.ipc_dedup_entries",
    "cli.ipc_max_message_bytes",
    "cli.ipc_path",
    "general.lock_stale_ms",
    "general.restore_connect",
    "general.restore_layout_on_start",
    "general.single_instance",
    "general.start_tab",
    "secrets.backend",
    "secrets.vault.idle_lock_seconds",
    "telemetry.crash_reports",
    "ui.display_backend",
    "ui.onboarding_connect_done",
    "ui.onboarding_do_not_show",
    "ui.onboarding_find_files_done",
    "ui.onboarding_import_hosts_done",
    "ui.onboarding_started",
    "ui.renderer",
    "ui.rss_log_seconds",
    "ui.screen_reader",
];

/// The terminal keys a **new** session reads and an open one keeps.
///
/// Only the ones where that is not obvious from the key: an SSH, transfer or
/// serial key is plainly a property of the connection it opens. These are the
/// engine's own configuration (`session::config_from_settings`): the window
/// refreshes it on every write, so the next pane has the value, but a grid that
/// is already built keeps the bounds it was built with.
pub const APPLIES_TO_NEW_SESSIONS: &[&str] = &[
    "images.max_decode_bytes",
    "images.protocols",
    "terminal.cwd_tracking",
    "terminal.grapheme_clustering",
    "terminal.hyperlink_table_max",
    "terminal.hyperlinks",
    "terminal.max_sequence_len",
    "terminal.reflow",
    "terminal.reflow_budget_ms",
    "terminal.scrollback_block_lines",
    "terminal.scrollback_hot_lines",
    "terminal.scrollback_lines",
    "terminal.scrollback_spill_dir",
    "terminal.scrollback_spill_lines",
    "terminal.shell_marks_max",
    "terminal.sync_output_timeout_ms",
    "terminal.underlines",
    "terminal.url_detection",
];

/// When a write of `key` takes effect in a running window.
pub fn applies(key: &str) -> Applies {
    if APPLIES_AFTER_RESTART.contains(&key) {
        Applies::Restart
    } else if APPLIES_TO_NEW_SESSIONS.contains(&key) {
        Applies::NewSession
    } else {
        Applies::Live
    }
}

/// The English sentence for a key that does not apply live, as the schema dump
/// prints it; `None` for a live key. The window and the CLI translate the same
/// meaning through the catalogue (`settings.applies-restart`,
/// `settings.applies-new-session`).
pub fn applies_note(key: &str) -> Option<&'static str> {
    match applies(key) {
        Applies::Live => None,
        Applies::NewSession => Some("Applies to new sessions."),
        Applies::Restart => Some("Applies after restart."),
    }
}
