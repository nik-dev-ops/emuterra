//! `emt vault` and `emt password` against the **vault file**.
//!
//! ## Why the tests use the **real file**
//!
//! Because the claim is about a file: that a password written through the
//! store can be read back after the store is opened again, that the master
//! password can be changed, and that the bytes on disk do not hold the
//! password. Every test here works in a **temporary directory** — the
//! person's own `~/.config/emuterra/vault.dat` is never touched.

#![cfg(feature = "trust")]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_cli::{cmd_password, cmd_vault, Ctx, PasswordAction, VaultAction};
use emuterra_secrets::{Ask, Secret, SecretKey, SecretStore, UnlockAnswer, VaultStore};

/// The secret that must never appear in an output or in the file.
const MARKER: &str = "MARKER-SECRET-123";

/// The master password the tests use.
const MASTER: &str = "master-of-the-tests";

/// An unlocker that answers with a fixed master password and records what it
/// was asked.
struct ScriptedUnlocker {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<(Ask, Option<String>)>>,
}

impl ScriptedUnlocker {
    fn new(answers: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.iter().map(|s| s.to_string()).collect()),
            asked: Mutex::new(Vec::new()),
        })
    }

    /// What was asked, in order.
    fn asked(&self) -> Vec<(Ask, Option<String>)> {
        self.asked.lock().expect("the lock is not poisoned").clone()
    }
}

impl emuterra_secrets::VaultUnlocker for ScriptedUnlocker {
    fn ask(
        &self,
        _path: &Path,
        what: Ask,
        last_error: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        self.asked
            .lock()
            .expect("the lock is not poisoned")
            .push((what, last_error.map(str::to_string)));
        let mut answers = self.answers.lock().expect("the lock is not poisoned");
        let Some(answer) = answers.pop_front() else {
            return Err("the vault was not unlocked: the question was not answered".into());
        };
        Ok(UnlockAnswer {
            master: Secret::new(answer.clone()),
            repeat: Some(Secret::new(answer)),
        })
    }
}

/// The context of a test: a temporary directory, and the settings that name the
/// vault as the store.
fn a_ctx(dir: &Path) -> Ctx {
    let settings = dir.join("settings.toml");
    std::fs::write(&settings, "[secrets]\nbackend = \"vault\"\n")
        .expect("the settings are written");
    Ctx {
        json: false,
        ssh_config: None,
        settings_path: Some(settings),
        bookmarks_path: None,
        vault_path: Some(dir.join("vault.dat")),
        ..Default::default()
    }
}

/// The store over the vault of a test, with a scripted unlocker.
fn a_store(path: &Path, unlocker: Arc<dyn emuterra_secrets::VaultUnlocker>) -> VaultStore {
    VaultStore::new(path.to_path_buf(), emuterra_secrets::SERVICE_SSH, unlocker)
}

/// The key a test stores its password under.
fn key() -> SecretKey {
    SecretKey::ssh("192.0.2.82", 22, "root")
}

// -- `vault init` ---------------------------------------------------------------

/// `vault init` creates the file, and the master password is asked for **as a
/// creation** — which is the question that carries the repetition.
#[test]
fn init_creates_the_vault_and_asks_for_the_password_as_a_creation() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Init { stdin: false }, unlocker.clone());

    assert_eq!(out.code, 0, "the command succeeds: {out:?}");
    assert!(
        path.exists(),
        "the vault file is on the disk: {}",
        path.display()
    );
    let asked = unlocker.asked();
    assert_eq!(asked.len(), 1, "the question was asked once: {asked:?}");
    assert_eq!(
        asked[0].0,
        Ask::Create,
        "and it was a creation — the password is asked for twice: {asked:?}"
    );
}

/// A vault that **already exists** is not replaced.
///
/// `vault.dat` does not rotate and this program keeps no backup copy, so
/// overwriting it would lose every password in it.
#[test]
fn init_refuses_a_vault_that_already_exists() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    let first = ScriptedUnlocker::new(&[MASTER]);
    cmd_vault::output_with(&ctx, VaultAction::Init { stdin: false }, first);

    let second = ScriptedUnlocker::new(&[MASTER]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Init { stdin: false }, second.clone());
    assert_ne!(out.code, 0, "the second init is a fault: {out:?}");
    assert!(
        out.stderr.contains("already exists"),
        "and it says so: {out:?}"
    );
    assert!(
        second.asked().is_empty(),
        "and it asked nothing: a refusal is not a question"
    );
    assert!(
        path.exists(),
        "and the vault is still there: {}",
        path.display()
    );
}

// -- `vault status` -------------------------------------------------------------

/// `vault status` says where the vault is, whether it is there, and how many
/// entries it holds — **keys, never values**.
#[test]
fn status_says_the_path_the_existence_and_the_count_of_the_entries() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    // A vault with one entry.
    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is created");
    store.set(&key(), &Secret::new(MARKER)).expect("stored");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Status { stdin: false }, unlocker.clone());
    assert_eq!(out.code, 0, "the command succeeds: {out:?}");
    assert!(
        out.stdout.contains(&path.display().to_string()),
        "the path is named: {out:?}"
    );
    assert!(
        out.stdout.contains("exists  yes"),
        "the existence is named: {out:?}"
    );
    assert!(
        out.stdout.contains("entries 1"),
        "the count is named: {out:?}"
    );
    assert!(!out.stdout.contains(MARKER), "and never a value: {out:?}");
}

/// A vault that is **not there** is reported without a question: there is
/// nothing to unlock.
#[test]
fn status_of_a_vault_that_is_not_there_asks_nothing() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Status { stdin: false }, unlocker.clone());
    assert_eq!(out.code, 0, "the command succeeds: {out:?}");
    assert!(
        out.stdout.contains("exists  no"),
        "the absence is named: {out:?}"
    );
    assert!(unlocker.asked().is_empty(), "and it asked nothing: {out:?}");
}

// -- `vault passwd` -------------------------------------------------------------

/// The master password can be changed, and the **entries survive** it.
///
/// The old password stops working and the new one works — and the entries are
/// still there, which is the only claim that makes the change worth anything.
#[test]
fn passwd_changes_the_master_password_and_the_entries_survive() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is created");
    store.set(&key(), &Secret::new(MARKER)).expect("stored");

    // The old master, then the new one (twice).
    let unlocker = ScriptedUnlocker::new(&[MASTER, "the-new-master"]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Passwd { stdin: false }, unlocker);
    assert_eq!(out.code, 0, "the command succeeds: {out:?}");

    // The **old** master does not open it any more.
    let old = ScriptedUnlocker::new(&[MASTER]);
    let reopened = a_store(&path, old);
    assert!(
        reopened.prepare().is_err(),
        "the old master password must not open the vault any more"
    );

    // The **new** one does, and the entry is there.
    let new = ScriptedUnlocker::new(&["the-new-master"]);
    let reopened = a_store(&path, new);
    reopened.prepare().expect("the new master opens the vault");
    let read = reopened
        .get(&key())
        .expect("the store answers")
        .expect("the password is there");
    assert_eq!(read.expose(), MARKER, "the entry survived the change");
}

/// A wrong **old** master password is refused, and it is refused **by name**.
#[test]
fn passwd_refuses_a_wrong_master_password_by_name() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is created");

    let unlocker = ScriptedUnlocker::new(&["not-the-master", "the-new-master"]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Passwd { stdin: false }, unlocker);
    assert_ne!(out.code, 0, "the command is a fault: {out:?}");
    assert!(
        out.stderr.contains("wrong master password"),
        "and it says which password was wrong: {out:?}"
    );
}

// -- `password` against the vault ------------------------------------------------

/// `password set` writes into the vault, and `password ls` reads the keys back
/// — and never a value.
#[test]
fn the_password_commands_work_against_the_vault() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    // The vault is created and unlocked.
    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is created");

    // `password set` — the password is read from the pipe the test gives it.
    let selected = emuterra_cli::store::Selected {
        store: Arc::new(store),
        backend: emuterra_secrets::backend::Backend::Vault,
        note: None,
    };
    let mut input: &[u8] = b"the-password\n";
    let out = cmd_password::output_with_store_reading(
        &ctx,
        PasswordAction::Set {
            target: "v1/root@192.0.2.82:22".to_string(),
            stdin: true,
        },
        &*selected.store,
        &mut input,
        false,
    );
    assert_eq!(out.code, 0, "the password is saved: {out:?}");
    assert!(
        !out.stdout.contains("the-password"),
        "and it is never printed: {out:?}"
    );

    // `password ls` — the keys, and no value.
    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is opened");
    let out = cmd_password::output_with_store(&ctx, PasswordAction::Ls { stdin: false }, &store);
    assert_eq!(out.code, 0, "the listing succeeds: {out:?}");
    assert!(
        out.stdout.contains("v1/root@192.0.2.82:22"),
        "the key is listed: {out:?}"
    );
    assert!(
        !out.stdout.contains("the-password"),
        "and never the value: {out:?}"
    );
}

/// The file's **bytes** never hold the password.
#[test]
fn the_vault_file_never_holds_the_password() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store.prepare().expect("the vault is created");

    let mut input: &[u8] = b"the-password\n";
    let out = cmd_password::output_with_store_reading(
        &ctx,
        PasswordAction::Set {
            target: "v1/root@192.0.2.82:22".to_string(),
            stdin: true,
        },
        &store,
        &mut input,
        false,
    );
    assert_eq!(out.code, 0, "the password is saved: {out:?}");

    let bytes = std::fs::read(&path).expect("the file is readable");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains("the-password"),
        "the password must not be in the file at {}",
        path.display()
    );
    assert!(
        !text.contains(MASTER),
        "and the master password must not be in it either"
    );
}

/// The **note** about the choice reaches the command's standard error.
///
/// "The OS keyring is not available (…): using the vault at …" is what the
/// window puts on its status strip, and the CLI says the same thing on
/// standard error — the window and the command line must not disagree about where a
/// password goes.
#[test]
fn the_note_about_the_choice_reaches_the_standard_error() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());

    let selected = emuterra_cli::store::Selected {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        backend: emuterra_secrets::backend::Backend::Vault,
        note: Some(
            "the OS keyring is not available (no dbus): using the vault at /tmp/v.dat".to_string(),
        ),
    };
    let out =
        cmd_password::output_with_selected(&ctx, PasswordAction::Ls { stdin: false }, &selected);
    assert!(
        out.stderr
            .contains("the OS keyring is not available (no dbus)"),
        "the note is on the standard error: {out:?}"
    );
}

/// A **reading** command does not create a vault: a listing must not leave a
/// file on the person's machine.
#[test]
fn a_reading_command_does_not_create_the_vault() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = a_store(&path, unlocker);
    store
        .prepare_existing()
        .expect_err("there is no vault to open");
    assert!(
        !path.exists(),
        "and no file was left behind: {}",
        path.display()
    );
}

/// The path of the vault is the one the flag names.
#[test]
fn the_vault_path_is_the_one_the_flag_names() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let ctx = a_ctx(dir.path());
    let named: PathBuf = dir.path().join("elsewhere.dat");
    let ctx = Ctx {
        vault_path: Some(named.clone()),
        ..ctx
    };
    assert_eq!(
        emuterra_cli::store::vault_path(&ctx),
        named,
        "the flag names the file"
    );
}

// -- `vault remember` / `vault forget` -----------------------------
//
// Windows only: the sealing is the real DPAPI of the user running the tests.
// On Linux the same commands use the Secret Service, which a test must not
// write to; the keyring sealer's logic is tested in `emuterra-secrets` with an
// in-memory keychain.

/// A vault with one entry, and `ctx` naming it.
#[cfg(windows)]
fn a_vault_with_an_entry(dir: &Path) -> (Ctx, PathBuf) {
    let ctx = a_ctx(dir);
    let path = dir.join("vault.dat");
    let store = a_store(&path, ScriptedUnlocker::new(&[MASTER]));
    store.prepare().expect("the vault is created");
    store.set(&key(), &Secret::new(MARKER)).expect("stored");
    (ctx, path)
}

#[cfg(windows)]
#[test]
fn remember_seals_and_later_commands_need_no_question() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let (ctx, path) = a_vault_with_an_entry(dir.path());

    let out = cmd_vault::output_with(
        &ctx,
        VaultAction::Remember { stdin: false },
        ScriptedUnlocker::new(&[MASTER]),
    );
    assert_eq!(out.code, 0, "remember succeeds: {out:?}");
    assert!(emuterra_secrets::remember::is_remembered(&path));
    let settings = std::fs::read_to_string(dir.path().join("settings.toml")).unwrap();
    assert!(settings.contains("remember = true"), "{settings}");
    let side = std::fs::read(emuterra_secrets::remember::sidecar_path(&path)).unwrap();
    assert!(!side.windows(MASTER.len()).any(|w| w == MASTER.as_bytes()));

    let nobody = ScriptedUnlocker::new(&[]);
    let out = cmd_vault::output_with(&ctx, VaultAction::Status { stdin: false }, nobody.clone());
    assert_eq!(
        out.code, 0,
        "status opens with the remembered master: {out:?}"
    );
    assert!(out.stdout.contains("entries 1"), "{out:?}");
    assert!(out.stdout.contains("remembered yes"), "{out:?}");
    assert!(nobody.asked().is_empty(), "nobody was asked");

    // The shared store selection (window and `password` commands) too.
    let selected = emuterra_core::password::selected_store(
        &ctx.settings_lenient().unwrap(),
        &path,
        ScriptedUnlocker::new(&[]),
    );
    selected
        .store
        .prepare_existing()
        .expect("opened without a question");
    assert_eq!(
        selected.store.get(&key()).unwrap().unwrap().expose(),
        MARKER
    );
}

#[cfg(windows)]
#[test]
fn remember_refuses_a_wrong_master_and_stores_nothing() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let (ctx, path) = a_vault_with_an_entry(dir.path());
    let out = cmd_vault::output_with(
        &ctx,
        VaultAction::Remember { stdin: false },
        ScriptedUnlocker::new(&["not-the-master"]),
    );
    assert_ne!(out.code, 0, "{out:?}");
    assert!(out.stderr.contains("wrong master password"), "{out:?}");
    assert!(!emuterra_secrets::remember::is_remembered(&path));
}

#[cfg(windows)]
#[test]
fn forget_removes_the_sidecar_and_turns_the_switch_off() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let (ctx, path) = a_vault_with_an_entry(dir.path());
    let remember = cmd_vault::output_with(
        &ctx,
        VaultAction::Remember { stdin: false },
        ScriptedUnlocker::new(&[MASTER]),
    );
    assert_eq!(remember.code, 0, "{remember:?}");
    let out = cmd_vault::output_with(&ctx, VaultAction::Forget, ScriptedUnlocker::new(&[]));
    assert_eq!(out.code, 0, "{out:?}");
    assert!(!emuterra_secrets::remember::is_remembered(&path));
    assert!(path.exists(), "the vault is untouched");
    let settings = std::fs::read_to_string(dir.path().join("settings.toml")).unwrap();
    // `false` is the default, so the file drops the line rather than storing it.
    assert!(!settings.contains("remember = true"), "{settings}");
    let status = cmd_vault::output_with(
        &ctx,
        VaultAction::Status { stdin: false },
        ScriptedUnlocker::new(&[MASTER]),
    );
    assert!(status.stdout.contains("remembered no"), "{status:?}");
}

#[cfg(windows)]
#[test]
fn passwd_reseals_a_remembered_master() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let (ctx, path) = a_vault_with_an_entry(dir.path());
    let remember = cmd_vault::output_with(
        &ctx,
        VaultAction::Remember { stdin: false },
        ScriptedUnlocker::new(&[MASTER]),
    );
    assert_eq!(remember.code, 0, "{remember:?}");
    let out = cmd_vault::output_with(
        &ctx,
        VaultAction::Passwd { stdin: false },
        ScriptedUnlocker::new(&[MASTER, "the-new-master"]),
    );
    assert_eq!(out.code, 0, "{out:?}");
    assert!(emuterra_secrets::remember::is_remembered(&path));
    let nobody = ScriptedUnlocker::new(&[]);
    let status = cmd_vault::output_with(&ctx, VaultAction::Status { stdin: false }, nobody.clone());
    assert!(status.stdout.contains("entries 1"), "{status:?}");
    assert!(nobody.asked().is_empty(), "the re-sealed master opened it");
}
