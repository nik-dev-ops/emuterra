// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../support/mod.rs"]
mod support;

#[path = "../connect_round_trips.rs"]
mod connect_round_trips;
#[path = "../connect_timeout.rs"]
mod connect_timeout;
#[path = "../crash.rs"]
mod crash;
#[path = "../edit.rs"]
mod edit;
#[path = "../export.rs"]
mod export;
#[path = "../host_details.rs"]
mod host_details;
#[path = "../host_key.rs"]
mod host_key;
#[path = "../host_key_connect.rs"]
mod host_key_connect;
#[path = "../identity_files.rs"]
mod identity_files;
#[path = "../install.rs"]
mod install;
#[path = "../keepalive.rs"]
mod keepalive;
#[path = "../known_hosts.rs"]
mod known_hosts;
#[path = "../legacy.rs"]
mod legacy;
#[path = "../log_file.rs"]
mod log_file;
#[path = "../macro_seal.rs"]
mod macro_seal;
#[path = "../no_gui_dependencies.rs"]
mod no_gui_dependencies;
#[path = "../ntfs_reality.rs"]
mod ntfs_reality;
#[path = "../passphrase.rs"]
mod passphrase;
#[path = "../remote_keys.rs"]
mod remote_keys;
#[path = "../resolve_alias.rs"]
mod resolve_alias;
#[path = "../rotate.rs"]
mod rotate;
#[path = "../scp_files.rs"]
mod scp_files;
#[path = "../scp_ls.rs"]
mod scp_ls;
#[path = "../scp_mode.rs"]
mod scp_mode;
#[path = "../scp_transfer.rs"]
mod scp_transfer;
#[path = "../sftp.rs"]
mod sftp;
#[path = "../sftp_copy.rs"]
mod sftp_copy;
#[path = "../sftp_remove.rs"]
mod sftp_remove;
#[path = "../sftp_sudo.rs"]
mod sftp_sudo;
#[path = "../ssh_settings.rs"]
mod ssh_settings;
#[path = "../target.rs"]
mod target;
#[path = "../target_for.rs"]
mod target_for;
#[path = "../transfer.rs"]
mod transfer;
#[path = "../transfer_queue.rs"]
mod transfer_queue;
#[path = "../tunnel_runtime.rs"]
mod tunnel_runtime;
#[path = "../tunnels.rs"]
mod tunnels;
