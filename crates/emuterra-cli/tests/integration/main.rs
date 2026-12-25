// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../common/profile.rs"]
pub(crate) mod test_profile;

#[path = "../askpass.rs"]
mod askpass;
#[path = "../bookmark.rs"]
mod bookmark;
#[path = "../broken_pipe.rs"]
mod broken_pipe;
#[path = "../budget.rs"]
mod budget;
#[path = "../budget_table.rs"]
mod budget_table;
#[path = "../cli.rs"]
mod cli;
#[path = "../cli_i18n.rs"]
mod cli_i18n;
#[path = "../completions.rs"]
mod completions;
#[path = "../config_sections.rs"]
mod config_sections;
#[path = "../config_wrong_type.rs"]
mod config_wrong_type;
#[path = "../connect.rs"]
mod connect;
#[path = "../crash.rs"]
mod crash;
#[path = "../docs.rs"]
mod docs;
#[path = "../doctor.rs"]
mod doctor;
// The shared pty/ConPTY walk helpers — one copy, see its own header.
//
// The **trust** feature owns them: the tests that drive the program under a
// terminal are the secret reader's, the password's, the ssh one's and the key
// generator's, and all four are behind the feature.
#[cfg(feature = "trust")]
mod drive;
#[path = "../exec.rs"]
mod exec;
#[path = "../export.rs"]
mod export;
#[path = "../history.rs"]
mod history;
#[path = "../hosts_badges.rs"]
mod hosts_badges;
#[path = "../hosts_filter.rs"]
mod hosts_filter;
#[path = "../import.rs"]
mod import;
#[path = "../importers.rs"]
mod importers;
#[path = "../stored_password.rs"]
mod stored_password;
// The two IPC modules **left** this target: both need a real window, and a
// window is `emuterra-ui` — the renderer (`wgpu`) entered the command
// line's test graph only for them. They are now
// `crates/emuterra-ui/tests/{ipc_commands,ipc_round_trip}.rs`.
#[path = "../hints_and_faults.rs"]
mod hints_and_faults;
#[path = "../jump_chain.rs"]
mod jump_chain;
#[path = "../kbdint.rs"]
mod kbdint;
#[path = "../key.rs"]
mod key;
#[path = "../key_generate.rs"]
mod key_generate;
#[path = "../key_remote.rs"]
mod key_remote;
#[path = "../key_stdin.rs"]
mod key_stdin;
#[path = "../keybinds.rs"]
mod keybinds;
#[path = "../launch.rs"]
mod launch;
#[path = "../licenses.rs"]
mod licenses;
#[path = "../macro.rs"]
mod r#macro;
#[path = "../mcp.rs"]
mod mcp;
#[path = "../multi_alias.rs"]
mod multi_alias;
#[path = "../pager.rs"]
mod pager;
#[path = "../password.rs"]
mod password;
#[path = "../paste_check.rs"]
mod paste_check;
#[path = "../presets.rs"]
mod presets;
#[path = "../profile.rs"]
mod profile;
#[path = "../real_host.rs"]
mod real_host;
#[path = "../run.rs"]
mod run;
#[path = "../scp_mode.rs"]
mod scp_mode;
#[path = "../secret.rs"]
mod secret;
#[path = "../serial.rs"]
mod serial;
#[path = "../sftp.rs"]
mod sftp;
#[path = "../show.rs"]
mod show;
#[path = "../ssh.rs"]
mod ssh;
#[path = "../sync.rs"]
mod sync;
#[path = "../syntax.rs"]
mod syntax;
#[path = "../transfer.rs"]
mod transfer;
#[path = "../tree_commands.rs"]
mod tree_commands;
#[path = "../tunnel.rs"]
mod tunnel;
#[path = "../update.rs"]
mod update;
#[path = "../validate_output.rs"]
mod validate_output;
#[path = "../vault.rs"]
mod vault;

/// The path of a settings file that is **not there**.
///
/// ## Why a test needs it
///
/// The program reads the settings of the **person** who runs it, and on
/// Windows there is no environment variable that moves the settings
/// directory — `dirs` asks the shell for `FOLDERID_RoamingAppData` — so a
/// test that drives the **real binary** reads the **machine's** settings,
/// its language included, and its answer depends on the machine the suite
/// runs on. A machine whose settings say `sr-Latn` answers in Serbian, and
/// a test that reads the English bytes fails on it and passes elsewhere.
///
/// `--config` names the settings file, and a file that is **not there** is
/// the defaults: the English catalogue every run of this suite expects, and
/// no file of the person's own is read or written.
pub(crate) fn an_absent_settings_file() -> std::path::PathBuf {
    std::env::temp_dir().join("emuterra-cli-integration-absent-settings.toml")
}
