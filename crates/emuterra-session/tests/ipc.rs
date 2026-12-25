//! The IPC settings and the paths they name.
//!
//! The tests build the [`Paths`] by hand — three temporary directories — so
//! nothing of the person's own machine is read, and they read the settings
//! out of a file they wrote themselves.

use std::path::PathBuf;

use emuterra_session::{IpcSettings, Paths, Settings};
use tempfile::TempDir;

/// The three directories, in a temporary place.
fn paths_in(dir: &TempDir) -> Paths {
    Paths {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        cache: dir.path().join("cache"),
        portable_base: None,
    }
}

/// The settings with the given `cli.ipc_path`.
fn settings_with_ipc_path(value: &str) -> Settings {
    let mut settings = Settings::default();
    if !value.is_empty() {
        settings
            .set("cli.ipc_path", value)
            .expect("the schema accepts a path");
    }
    settings
}

#[test]
fn the_ipc_settings_read_the_schema() {
    let dir = TempDir::new().expect("a temporary directory");
    let paths = paths_in(&dir);
    let settings = Settings::default();

    let ipc = IpcSettings::from_settings(&paths, &settings);
    assert_eq!(ipc.max_message_bytes, 1_048_576, "the schema's default");
    assert_eq!(ipc.dedup_entries, 256, "the schema's default");
    assert_eq!(ipc.timeout_ms, 2000, "the schema's default");
    assert_eq!(ipc.retries, 1, "the schema's default");
    assert_eq!(ipc.timeout(), std::time::Duration::from_millis(2000));
    assert!(
        ipc.socket.ends_with("emuterra.sock"),
        "the default socket is the runtime directory's: {:?}",
        ipc.socket
    );
}

#[test]
fn the_ipc_path_setting_overrides_the_default() {
    let dir = TempDir::new().expect("a temporary directory");
    let paths = paths_in(&dir);
    let settings = settings_with_ipc_path("/tmp/other.sock");

    let ipc = IpcSettings::from_settings(&paths, &settings);
    assert_eq!(ipc.socket, PathBuf::from("/tmp/other.sock"));
}

#[test]
fn the_instance_lock_is_named_after_the_runtime_directory() {
    let dir = TempDir::new().expect("a temporary directory");
    let paths = paths_in(&dir);
    let settings = Settings::default();

    let ipc = IpcSettings::from_settings(&paths, &settings);
    assert!(
        ipc.instance_lock.ends_with("emuterra"),
        "the lock is taken for {:?}",
        ipc.instance_lock
    );
    let lock_file = paths.instance_lock_file();
    assert!(
        lock_file.ends_with("emuterra.lock"),
        "the lock file is {:?}",
        lock_file
    );
}

#[test]
fn the_runtime_directory_is_the_xdg_one_when_there_is_one() {
    let dir = TempDir::new().expect("a temporary directory");
    let paths = paths_in(&dir);
    let runtime = paths.runtime_dir();

    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(xdg) if !xdg.is_empty() => {
            assert_eq!(runtime, PathBuf::from(xdg).join("emuterra"));
        }
        _ => {
            // Without a runtime directory the **cache** directory is the
            // fallback: there is nowhere better to put a socket, and the
            // cache directory is the program's own.
            assert_eq!(runtime, paths.cache);
        }
    }
}
