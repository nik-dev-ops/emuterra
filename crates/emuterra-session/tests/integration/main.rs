#[path = "../common/profile.rs"]
mod test_profile;
// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../applies.rs"]
mod applies;
#[path = "../badges.rs"]
mod badges;
#[path = "../bookmark_identity.rs"]
mod bookmark_identity;
#[path = "../bookmarks.rs"]
mod bookmarks;
#[path = "../broken_files.rs"]
mod broken_files;
#[path = "../colour.rs"]
mod colour;
#[path = "../concurrent.rs"]
mod concurrent;
#[path = "../design_readers.rs"]
mod design_readers;
#[path = "../exporters.rs"]
mod exporters;
#[path = "../folders.rs"]
mod folders;
#[path = "../host_key_audit.rs"]
mod host_key_audit;
#[path = "../hosts.rs"]
mod hosts;
#[path = "../image_settings.rs"]
mod image_settings;
#[path = "../import.rs"]
mod import;
#[path = "../importers.rs"]
mod importers;
#[path = "../ipc.rs"]
mod ipc;
#[path = "../keybinds.rs"]
mod keybinds;
#[path = "../layout.rs"]
mod layout;
#[path = "../licence_field.rs"]
mod licence_field;
#[path = "../log_settings.rs"]
mod log_settings;
#[path = "../macros.rs"]
mod macros;
#[path = "../migrate.rs"]
mod migrate;
#[path = "../notices.rs"]
mod notices;
#[path = "../portable.rs"]
mod portable;
#[path = "../presets.rs"]
mod presets;
#[path = "../schema_defaults_are_not_copied.rs"]
mod schema_defaults_are_not_copied;
#[path = "../schema_quoting.rs"]
mod schema_quoting;
#[path = "../sections.rs"]
mod sections;
#[path = "../serial_profiles.rs"]
mod serial_profiles;
#[path = "../settings.rs"]
mod settings;
#[path = "../settings_readers.rs"]
mod settings_readers;
#[path = "../shell_integration_install.rs"]
mod shell_integration_install;
#[path = "../shell_integration_scripts.rs"]
mod shell_integration_scripts;
#[path = "../theme_contrast.rs"]
mod theme_contrast;
#[path = "../tree_store.rs"]
mod tree_store;
#[path = "../tunnels_file.rs"]
mod tunnels_file;
#[path = "../typed_ssh.rs"]
mod typed_ssh;
