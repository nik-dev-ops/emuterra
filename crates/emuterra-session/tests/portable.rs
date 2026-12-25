//! **Portable mode** — a copy of the program that keeps everything beside
//! itself.
//!
//! ## What the three tests claim
//!
//! * `a_flag_beside_the_exe_moves_every_path_under_data` — a file named
//!   `portable.flag` **beside the executable** moves **every** path the
//!   program builds (the settings file, the bookmarks, the vault, the layout,
//!   the journal, the logs, the syntax definitions, the IPC socket and the
//!   single-instance lock) under `<the executable's directory>/data`. A copy on
//!   a USB stick must not write into the machine it happens to be running on,
//!   and a path that stayed behind would be a file it wrote there.
//!
//! * `portable_mode_never_touches_the_keyring_or_the_registry`. The probe is
//!   the only door to that store, so the claim is that the probe **never runs**
//!   — and on Windows, where the credential store *is* the credential manager,
//!   that is the registry half of the claim too. The test has a **control**:
//!   the same probe on an installed program *does* choose the keyring, so a
//!   green test cannot be a probe that always fails.
//!
//! * `without_the_flag_nothing_changes` — an ordinary installation keeps the
//!   platform's directories, exactly as before the flag existed.
//!
//! ## Why the paths are decided in **one** function
//!
//! `Paths::select` is the only place that answers "is this a portable copy",
//! and every path comes from its answer. Two answers would be two programs:
//! the window would write its settings beside the executable while the
//! command line wrote them into the home directory, and neither would be able
//! to say which one it meant.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_session::paths::{portable_base, Paths, PORTABLE_DATA, PORTABLE_FLAG};
use emuterra_session::Settings;

use emuterra_secrets::backend::{open_store, select, Backend, BackendChoice, Portable};
use emuterra_secrets::VaultUnlocker;

/// A vault file's path — the file a portable copy writes its secrets to.
fn vault_file() -> PathBuf {
    PathBuf::from("/tmp/emuterra-portable-test-vault.dat")
}

/// An unlocker that **never** unlocks anything.
///
/// The vault is not opened by the test: the claim is about the **selection**,
/// and a store that asked for a master password would be a test that changes
/// the world.
struct Refuses;

impl VaultUnlocker for Refuses {
    fn ask(
        &self,
        _path: &Path,
        _what: emuterra_secrets::Ask,
        _last_error: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        Err("this test does not unlock anything".to_string())
    }
}

/// A flag beside the executable moves **every** path under `<exe>/data`.
#[test]
fn a_flag_beside_the_exe_moves_every_path_under_data() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join(PORTABLE_FLAG), b"").expect("the flag beside the program");

    let paths = Paths::select(dir.path());
    let base = dir.path().join(PORTABLE_DATA);

    assert_eq!(
        paths.portable_base.as_deref(),
        Some(base.as_path()),
        "the base directory is the executable's own directory plus `data`"
    );

    let settings = Settings::default();
    let every = [
        ("the configuration directory", paths.config.clone()),
        ("the data directory", paths.data.clone()),
        ("the cache directory", paths.cache.clone()),
        ("the settings file", paths.settings_file()),
        ("the bookmarks", paths.bookmarks_file()),
        ("the presets", paths.presets_file()),
        ("the vault", paths.vault_file()),
        ("the AI settings", paths.ai_file()),
        ("the layout", paths.layout_file()),
        ("the syntax definitions", paths.syntax_dir()),
        (
            "the shell-integration scripts",
            paths.shell_integration_dir(),
        ),
        ("the logs", paths.logs_dir()),
        ("the runtime directory", paths.runtime_dir()),
        ("the IPC socket", paths.ipc_socket(&settings)),
        ("the single-instance lock", paths.instance_lock_file()),
        ("the transfer journal", paths.transfers_journal(&settings)),
    ];
    for (what, path) in every {
        assert!(
            path.starts_with(&base),
            "{what} is at {} and not under {}",
            path.display(),
            base.display()
        );
    }
}

/// A portable copy never reaches the operating system's credential
/// store, and on Windows that store is the credential manager: nothing of the
/// host machine's is written.
#[test]
fn portable_mode_never_touches_the_keyring_or_the_registry() {
    let vault = vault_file();

    // The **control**: an installed program with a keyring that answers gets
    // the keyring. Without this the test below could pass because the probe
    // always fails.
    let probed = Cell::new(false);
    let installed = select(
        BackendChoice::Auto,
        &vault,
        &|| {
            probed.set(true);
            Ok(())
        },
        Portable::No,
    );
    assert_eq!(installed.backend, Backend::Keyring);
    assert!(
        probed.get(),
        "the control did not probe at all, so it proves nothing"
    );

    // The claim: the same probe, in portable mode, is **never called**.
    let probed = Cell::new(false);
    let portable = select(
        BackendChoice::Auto,
        &vault,
        &|| {
            probed.set(true);
            Ok(())
        },
        Portable::Yes,
    );
    assert_eq!(portable.backend, Backend::Vault);
    assert!(
        !probed.get(),
        "a portable copy probed the OS credential store"
    );
    let note = portable
        .note
        .as_deref()
        .expect("the reason has to be there");
    assert!(note.contains("portable mode"), "{note}");
    assert!(note.contains(&vault.display().to_string()), "{note}");

    // The store that is built is the **vault's** — not the keychain's. The
    // keychain is what writes into the host machine's credential manager, so
    // this is the registry half of the claim: it is the store that decides
    // where a secret goes, and this one is a file beside the program.
    let store = open_store(&portable, "emuterra.ssh", &vault, Arc::new(Refuses));
    assert_eq!(store.display_name(), "the encrypted vault file");
}

/// Without the flag, nothing changes: the platform's own directories, as
/// before the flag existed.
#[test]
fn without_the_flag_nothing_changes() {
    crate::test_profile::ensure_private_profile();
    let dir = tempfile::tempdir().expect("a temporary directory");

    let paths = Paths::select(dir.path());
    assert_eq!(paths, Paths::installed());
    assert_eq!(paths.portable_base, None);
    assert_eq!(paths.runtime_dir(), Paths::installed().runtime_dir());

    // And the flag is the **only** thing that changes it: the very same
    // directory with the flag in it is a portable copy.
    std::fs::write(dir.path().join(PORTABLE_FLAG), b"").expect("the flag beside the program");
    assert_ne!(Paths::select(dir.path()), Paths::installed());
}

/// The flag is looked for **beside the executable** and not beside the working
/// directory: a copy on a USB stick is started from wherever the person
/// happens to be, and the file that makes it portable is beside the program.
#[test]
fn the_flag_is_looked_for_beside_the_executable() {
    let source = include_str!("../src/paths.rs").to_string();
    assert!(
        source.contains("current_exe"),
        "the paths module does not ask where the executable is"
    );
    assert!(
        !source.contains("current_dir"),
        "the paths module asks where the working directory is"
    );

    // And the answer for **this** program is the flag beside **this** test
    // binary — there is none, so the test environment is an ordinary
    // installation.
    assert_eq!(portable_base(), None);
}
