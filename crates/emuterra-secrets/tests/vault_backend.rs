//! The **vault as the store** — through the **real file**.
//!
//! ## Why the file and not a mock
//!
//! Because the claim is about a **file**: that a password written through the
//! store can be read back after the store is opened again, that a wrong master
//! password is refused, and that the bytes on disk do not contain the
//! password. A mock would answer all three by construction.
//!
//! ## What is never in the file
//!
//! `MARKER-SECRET-123` — the same marker the rest of the repository uses
//! (`crates/emuterra-secrets/tests/no_leak.rs`). The check is on the **raw
//! bytes** of the file, not on what the program prints.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_secrets::backend::{Ask, Backend, BackendChoice, Portable, Selection, UnlockAnswer};
use emuterra_secrets::{Secret, SecretKey, SecretStore, VaultStore, VaultUnlocker};

/// The secret that must never appear in a file, a log or an output.
const MARKER: &str = "MARKER-SECRET-123";

/// The master password the tests use.
const MASTER: &str = "master-of-the-tests";

/// An unlocker that answers with a fixed master password and **records** what
/// it was asked.
///
/// The recording is the point: "the master password was asked once" and "it was
/// asked with the reason of the last refusal" are claims about the questions,
/// and a question that is not recorded cannot be checked.
struct ScriptedUnlocker {
    /// The answers, in order. An empty queue means "refuse".
    answers: Mutex<VecDeque<String>>,
    /// What was asked: the kind of question and the reason of the last refusal.
    asked: Mutex<Vec<(Ask, Option<String>)>>,
}

impl ScriptedUnlocker {
    fn new(answers: &[&str]) -> Self {
        Self {
            answers: Mutex::new(answers.iter().map(|s| s.to_string()).collect()),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// How many questions were asked.
    fn count(&self) -> usize {
        self.asked.lock().expect("the lock is not poisoned").len()
    }

    /// What was asked, in order.
    fn asked(&self) -> Vec<(Ask, Option<String>)> {
        self.asked.lock().expect("the lock is not poisoned").clone()
    }
}

impl VaultUnlocker for ScriptedUnlocker {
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
            // The repetition of a vault that is being created is the **same**
            // password — the store is the one that compares them.
            repeat: Some(Secret::new(answer)),
        })
    }
}

/// The store over the vault at `path`, with the given unlocker.
fn store_at(path: &Path, unlocker: Arc<dyn VaultUnlocker>) -> VaultStore {
    VaultStore::new(path.to_path_buf(), emuterra_secrets::SERVICE_SSH, unlocker)
}

/// The key a test stores its password under.
fn key() -> SecretKey {
    SecretKey::ssh("192.0.2.82", 22, "root")
}

/// `auto` with a keyring that **cannot** be used chooses the vault and says
/// why.
///
/// The reason is in the note, and the note names **both** the reason and the
/// file: a person who is told "the vault" and not where it is has to go and
/// look for it.
#[test]
fn auto_with_a_failing_probe_selects_the_vault_and_says_why() {
    let path = PathBuf::from("/tmp/emuterra-vault-test.dat");
    let selection = emuterra_secrets::backend::select(
        BackendChoice::Auto,
        &path,
        &|| Err("no dbus".to_string()),
        Portable::No,
    );
    assert_eq!(selection.backend, Backend::Vault);
    let note = selection.note.expect("the reason has to be there");
    assert!(
        note.contains("the OS keyring is not available (no dbus)"),
        "the note names the reason: {note}"
    );
    assert!(
        note.contains("using the vault at /tmp/emuterra-vault-test.dat"),
        "the note names the file: {note}"
    );
}

/// `auto` with a keyring that answers uses the keyring — and says nothing.
#[test]
fn auto_with_a_working_probe_selects_the_keyring_and_says_nothing() {
    let selection = emuterra_secrets::backend::select(
        BackendChoice::Auto,
        Path::new("/tmp/emuterra-vault-test.dat"),
        &|| Ok(()),
        Portable::No,
    );
    assert_eq!(selection.backend, Backend::Keyring);
    assert_eq!(selection.note, None);
}

/// An explicit `vault` does not probe at all — and does not say anything.
///
/// The person asked for the vault; the note is for the case where the program
/// **chose** the vault on its own.
#[test]
fn an_explicit_vault_is_chosen_without_a_probe_and_without_a_note() {
    let selection = emuterra_secrets::backend::select(
        BackendChoice::Vault,
        Path::new("/tmp/emuterra-vault-test.dat"),
        &|| panic!("the probe must not run for an explicit choice"),
        Portable::No,
    );
    assert_eq!(selection.backend, Backend::Vault);
    assert_eq!(selection.note, None);
}

/// A password written through the store is read back after the store is
/// **opened again** — a new handle, a new unlocker, the same file.
///
/// This is the whole point of the vault as a store: the password survives the
/// process that wrote it.
#[test]
fn a_password_written_through_the_store_is_read_back_after_the_vault_is_reopened() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    // The first handle: the vault does not exist, so it is created.
    let first = ScriptedUnlocker::new(&[MASTER]);
    let store = store_at(&path, Arc::new(first));
    store.prepare().expect("the vault is created");
    store
        .set(&key(), &Secret::new(MARKER))
        .expect("the password is stored");
    assert!(
        path.exists(),
        "the vault file has to be on the disk: {}",
        path.display()
    );

    // The second handle: a new "process", the same file.
    let second = ScriptedUnlocker::new(&[MASTER]);
    let reopened = store_at(&path, Arc::new(second));
    reopened.prepare().expect("the vault is opened");
    let read = reopened
        .get(&key())
        .expect("the store answers")
        .expect("the password is there");
    assert_eq!(read.expose(), MARKER);
}

/// The **wrong** master password is refused, and it is refused **by name**.
///
/// "Wrong master password" and "no password stored" send a person to two
/// completely different places, so they must not be the same message.
#[test]
fn a_wrong_master_password_is_its_own_error_and_not_no_password_stored() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    let first = ScriptedUnlocker::new(&[MASTER]);
    let store = store_at(&path, Arc::new(first));
    store.prepare().expect("the vault is created");

    // The second handle opens it with the **wrong** master password.
    let wrong = ScriptedUnlocker::new(&["not-the-master"]);
    let reopened = store_at(&path, Arc::new(wrong));
    let fault = reopened
        .prepare()
        .expect_err("the wrong password is refused");
    let text = fault.to_string();
    assert!(
        text.contains("wrong master password"),
        "the fault names the wrong master password: {text}"
    );
    assert!(
        !text.contains("no saved password"),
        "the fault must not say that there is no saved password: {text}"
    );
}

/// The file's **bytes** never contain the password.
///
/// The check is on the raw file, not on what the program says: the claim is
/// that the bytes on disk do not hold the secret.
#[test]
fn the_vault_file_never_contains_the_password() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = store_at(&path, Arc::new(unlocker));
    store.prepare().expect("the vault is created");
    store
        .set(&key(), &Secret::new(MARKER))
        .expect("the password is stored");

    let bytes = std::fs::read(&path).expect("the file is readable");
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains(MARKER),
        "the password must not be in the file at {}",
        path.display()
    );
    // The **master** password is not in the file either.
    assert!(
        !text.contains(MASTER),
        "the master password must not be in the file at {}",
        path.display()
    );
}

/// The master password is asked **once** per process, and the reason of a
/// refusal is carried into the next question.
#[test]
fn the_master_password_is_asked_once_per_process_and_the_reason_is_carried() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    let unlocker = Arc::new(ScriptedUnlocker::new(&[MASTER]));
    let store = store_at(&path, unlocker.clone());
    store.prepare().expect("the vault is created");

    // A second `prepare` on the same handle asks nothing: the vault is open.
    store.prepare().expect("the second prepare is a no-op");
    assert_eq!(
        unlocker.count(),
        1,
        "the master password is asked once per process"
    );
}

/// The reason of a refused master password is carried into the **next**
/// question, so the panel can say why the person is being asked again.
#[test]
fn a_refused_master_password_is_carried_into_the_next_question() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");

    let first = ScriptedUnlocker::new(&[MASTER]);
    let store = store_at(&path, Arc::new(first));
    store.prepare().expect("the vault is created");

    let wrong = Arc::new(ScriptedUnlocker::new(&["not-the-master", MASTER]));
    let reopened = store_at(&path, wrong.clone());
    reopened.prepare().expect("the second answer opens it");
    let asked = wrong.asked();
    assert_eq!(asked.len(), 2, "the vault was asked twice: {asked:?}");
    assert_eq!(asked[0].1, None, "the first question has no reason");
    assert_eq!(
        asked[1].1.as_deref(),
        Some("wrong master password"),
        "the second question says why: {asked:?}"
    );
}

/// A store that was not prepared says **"the vault is locked"** — and not
/// "there is no saved password".
///
/// The distinction matters: a locked vault has the password in it, and a person
/// who is told "there is no saved password" will not go and unlock anything.
#[test]
fn a_store_that_was_not_prepared_says_the_vault_is_locked() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");
    let unlocker = ScriptedUnlocker::new(&[MASTER]);
    let store = store_at(&path, Arc::new(unlocker));
    let fault = store.get(&key()).expect_err("the store cannot answer");
    let text = fault.to_string();
    assert!(
        text.contains("locked"),
        "the fault says it is locked: {text}"
    );
    assert!(
        !text.contains("no stored secret"),
        "the fault must not claim that there is no password: {text}"
    );
}

/// The names of the setting and the names of the code are **one list**.
///
/// The schema crate must not depend on the secrets crate (it would pull the
/// crypto into every consumer of the settings), so the list is written twice —
/// and checked here, the way `crates/emuterra-termcore/tests/preset_names.rs`
/// checks the syntax names.
#[test]
fn the_schema_and_the_code_name_the_same_three_backends() {
    let defaults = read_session_defaults(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../emuterra-session/src/defaults"),
    )
    .expect("the schema is readable");
    assert!(
        defaults.contains("\"secrets.backend\""),
        "the setting is named `secrets.backend`"
    );
    for name in BackendChoice::ALL {
        assert!(
            defaults.contains(&format!("\"{name}\"")),
            "the schema accepts `{name}`"
        );
    }
    assert_eq!(
        BackendChoice::ALL,
        ["auto", "keyring", "vault"],
        "the three names the code knows"
    );
}

/// The `Selection` a probe makes is **the** selection: nothing else decides.
#[test]
fn the_selection_carries_the_backend_and_the_note() {
    let selection: Selection = emuterra_secrets::backend::select(
        BackendChoice::Keyring,
        Path::new("/tmp/x.dat"),
        &|| panic!("the probe must not run for an explicit choice"),
        Portable::No,
    );
    assert_eq!(selection.backend, Backend::Keyring);
    assert_eq!(selection.note, None);
}

#[test]
fn vault_control_locks_rekeys_and_keeps_the_saved_secret() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");
    let store = store_at(&path, Arc::new(ScriptedUnlocker::new(&[MASTER])));
    store.prepare().expect("the vault is created");
    store
        .set(&key(), &Secret::new(MARKER))
        .expect("the password is saved");
    assert_eq!(store.vault_status(), Some((true, true)));

    store.lock();
    assert_eq!(store.vault_status(), Some((true, false)));
    assert!(
        store.get(&key()).is_err(),
        "a locked vault cannot read secrets"
    );

    store
        .change_master_password(MASTER, "changed-master")
        .expect("the master password changes");
    assert_eq!(
        store
            .get(&key())
            .expect("the changed vault is open")
            .unwrap()
            .expose(),
        MARKER
    );
    store.lock();

    let reopened = store_at(&path, Arc::new(ScriptedUnlocker::new(&["changed-master"])));
    reopened
        .prepare_existing()
        .expect("the new master opens the vault");
    assert_eq!(
        reopened
            .get(&key())
            .expect("the entry exists")
            .unwrap()
            .expose(),
        MARKER
    );
}

/// An unlocker that is slow, so that a second caller arrives while the first
/// one is still being asked.
struct SlowUnlocker(ScriptedUnlocker);

impl VaultUnlocker for SlowUnlocker {
    fn ask(
        &self,
        path: &Path,
        what: Ask,
        last_error: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        std::thread::sleep(std::time::Duration::from_millis(200));
        self.0.ask(path, what, last_error)
    }
}

/// Two threads that both need the vault must produce one question and
/// one created file, and both must succeed.
#[test]
fn concurrent_prepare_asks_once_and_both_succeed() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");
    let unlocker = Arc::new(SlowUnlocker(ScriptedUnlocker::new(&[
        MASTER, MASTER, MASTER,
    ])));
    let store = Arc::new(store_at(&path, unlocker.clone()));
    let handles: Vec<_> = (0..3)
        .map(|_| {
            let store = store.clone();
            std::thread::spawn(move || store.prepare())
        })
        .collect();
    for handle in handles {
        handle.join().expect("no panic").expect("prepare succeeds");
    }
    assert_eq!(unlocker.0.count(), 1, "the master password is asked once");
    assert!(store.is_open());
}

/// A re-key must take the file lock of the vault; with the lock held by
/// somebody else it must fail instead of overwriting.
#[test]
fn rekey_respects_the_file_lock() {
    let dir = tempfile::tempdir().expect("the temporary directory");
    let path = dir.path().join("vault.dat");
    let store = store_at(&path, Arc::new(ScriptedUnlocker::new(&[MASTER])));
    store.prepare().expect("the vault is created");
    store.set(&key(), &Secret::new(MARKER)).expect("saved");
    let opts = emuterra_fsutil::LockOptions {
        wait_ms: 50,
        stale_ms: 600_000,
    };
    let held = emuterra_fsutil::FileLock::acquire_with(&path, opts).expect("lock taken");
    let result = emuterra_secrets::backend::rekey_with(&path, MASTER, "other-master", opts);
    assert!(result.is_err(), "rekey must not run under a foreign lock");
    drop(held);
    emuterra_secrets::backend::rekey_with(&path, MASTER, "other-master", opts)
        .expect("rekey runs once the lock is free");
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}

/// The **remembered master password**: sealed by the platform, bound to the
/// vault's salt, tried once per store, and removed — the sidecar only — on any
/// failure.
mod remember {
    use super::*;
    use emuterra_secrets::remember::{self, Recall, Sealer};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The platform's sealer: real DPAPI on Windows, an in-memory keychain
    /// elsewhere (the Linux sealer's logic without a Secret Service).
    fn sealer() -> Arc<dyn Sealer> {
        #[cfg(windows)]
        {
            Arc::new(remember::DpapiSealer)
        }
        #[cfg(not(windows))]
        {
            Arc::new(remember::KeyringSealer::new(
                emuterra_secrets::MemoryKeychain::new(),
            ))
        }
    }

    /// A vault at `dir/name` with [`MASTER`], created through the store.
    fn vault(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let store = store_at(&path, Arc::new(ScriptedUnlocker::new(&[MASTER])));
        store.prepare().expect("the vault is created");
        path
    }

    /// An unlocker that ticks (or not) the panel's *Remember* box.
    struct Ticking {
        inner: ScriptedUnlocker,
        tick: AtomicBool,
    }

    impl VaultUnlocker for Ticking {
        fn ask(&self, p: &Path, w: Ask, e: Option<&str>) -> Result<UnlockAnswer, String> {
            self.inner.ask(p, w, e)
        }
        fn remember_requested(&self) -> bool {
            self.tick.load(Ordering::Acquire)
        }
    }

    fn remembering(
        path: &Path,
        unlocker: Arc<dyn VaultUnlocker>,
        sealer: &Arc<dyn Sealer>,
        on: bool,
    ) -> VaultStore {
        store_at(path, unlocker).with_remember(Some(sealer.clone()), on)
    }

    #[test]
    fn a_remembered_master_opens_the_vault_without_a_question() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).expect("sealed");
        assert!(remember::is_remembered(&path));
        let bytes = std::fs::read(remember::sidecar_path(&path)).unwrap();
        assert!(
            !bytes.windows(MASTER.len()).any(|w| w == MASTER.as_bytes()),
            "the sidecar must not hold the master password in the clear"
        );
        let asked = Arc::new(ScriptedUnlocker::new(&[]));
        let store = remembering(&path, asked.clone(), &sealer, true);
        store
            .prepare_existing()
            .expect("opened by the remembered master");
        assert!(store.is_open());
        assert_eq!(asked.count(), 0, "nobody may be asked");
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_refuses_another_entropy_and_a_changed_blob() {
        let sealed = emuterra_fsutil::win_dpapi::protect(b"fictional", b"vault-a").unwrap();
        assert_eq!(
            emuterra_fsutil::win_dpapi::unprotect(&sealed, b"vault-a").unwrap(),
            b"fictional"
        );
        assert!(emuterra_fsutil::win_dpapi::unprotect(&sealed, b"vault-b").is_err());
        let mut changed = sealed;
        let middle = changed.len() / 2;
        changed[middle] ^= 0x01;
        assert!(emuterra_fsutil::win_dpapi::unprotect(&changed, b"vault-a").is_err());
    }

    #[test]
    fn a_sidecar_beside_another_vault_is_refused_forgotten_and_the_panel_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let a = vault(dir.path(), "a.dat");
        let b = vault(dir.path(), "b.dat");
        let sealer = sealer();
        remember::seal(&a, &Secret::new(MASTER), &*sealer).unwrap();
        std::fs::copy(remember::sidecar_path(&a), remember::sidecar_path(&b)).unwrap();
        let asked = Arc::new(ScriptedUnlocker::new(&[MASTER]));
        let store = remembering(&b, asked.clone(), &sealer, true);
        store
            .prepare_existing()
            .expect("the panel's answer opens it");
        assert_eq!(
            asked.asked(),
            vec![(Ask::Unlock, Some(remember::REMEMBERED_REFUSED.to_string()))]
        );
        assert!(b.exists(), "the vault itself is never removed");
    }

    #[test]
    fn a_tampered_sidecar_is_refused_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let side = remember::sidecar_path(&path);
        let mut bytes = std::fs::read(&side).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        if bytes.len() == 6 {
            bytes[5] = 0x7f; // the keyring kind has no payload: change the kind
        }
        std::fs::write(&side, &bytes).unwrap();
        assert!(matches!(
            remember::recall(&path, &*sealer),
            Recall::Stale(remember::REMEMBERED_REFUSED)
        ));
        assert!(!side.exists(), "a stale sidecar is removed");
        assert!(path.exists());
    }

    #[test]
    fn a_master_change_outside_the_store_invalidates_the_remembered_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        emuterra_secrets::rekey(&path, MASTER, "a-new-fictional-master").unwrap();
        let asked = Arc::new(ScriptedUnlocker::new(&["a-new-fictional-master"]));
        let store = remembering(&path, asked.clone(), &sealer, true);
        store.prepare_existing().unwrap();
        assert_eq!(asked.count(), 1, "the stale copy must not open the vault");
        assert_eq!(
            asked.asked()[0].1.as_deref(),
            Some(remember::REMEMBERED_REFUSED)
        );
    }

    #[test]
    fn a_master_change_through_the_store_reseals() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let store = remembering(&path, Arc::new(ScriptedUnlocker::new(&[])), &sealer, true);
        store.prepare_existing().unwrap();
        store
            .change_master_password(MASTER, "a-new-fictional-master")
            .unwrap();
        let asked = Arc::new(ScriptedUnlocker::new(&[]));
        let again = remembering(&path, asked.clone(), &sealer, true);
        again
            .prepare_existing()
            .expect("the re-sealed copy opens it");
        assert_eq!(asked.count(), 0);
    }

    #[test]
    fn after_a_lock_on_request_the_person_is_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let asked = Arc::new(ScriptedUnlocker::new(&[MASTER]));
        let store = remembering(&path, asked.clone(), &sealer, true);
        store.prepare_existing().unwrap();
        assert_eq!(asked.count(), 0);
        store.lock();
        store.prepare_existing().unwrap();
        assert_eq!(asked.count(), 1, "a lock on request asks a person (R4)");
    }

    /// Lets the idle lock of one second pass, and proves that it locked.
    fn wait_for_the_idle_lock(store: &VaultStore) {
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(!store.is_open(), "the idle lock must have locked the vault");
    }

    #[test]
    fn after_an_idle_lock_the_remembered_master_opens_it_every_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let asked = Arc::new(ScriptedUnlocker::new(&[]));
        let store = remembering(&path, asked.clone(), &sealer, true);
        store.set_idle_lock_seconds(Some(1));
        store.prepare_existing().unwrap();
        for _ in 0..2 {
            wait_for_the_idle_lock(&store);
            store
                .prepare_existing()
                .expect("the remembered master opens it again");
        }
        assert_eq!(asked.count(), 0, "remembered means nobody is asked (R4)");
    }

    #[test]
    fn a_box_ticked_in_this_run_counts_after_the_next_idle_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        let asked = Arc::new(Ticking {
            inner: ScriptedUnlocker::new(&[MASTER]),
            tick: AtomicBool::new(true),
        });
        let store = remembering(&path, asked.clone(), &sealer, false);
        store.set_idle_lock_seconds(Some(1));
        store.prepare_existing().unwrap();
        wait_for_the_idle_lock(&store);
        store.prepare_existing().expect("no second question");
        assert_eq!(asked.inner.count(), 1);
    }

    #[test]
    fn after_an_idle_lock_a_vault_that_is_not_remembered_asks_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let asked = Arc::new(ScriptedUnlocker::new(&[MASTER, MASTER]));
        let store = remembering(&path, asked.clone(), &sealer(), false);
        store.set_idle_lock_seconds(Some(1));
        store.prepare_existing().unwrap();
        wait_for_the_idle_lock(&store);
        store.prepare_existing().unwrap();
        assert_eq!(asked.count(), 2, "without the opt-in the idle lock asks");
    }

    #[test]
    fn forget_and_the_switch_off_remove_the_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        assert_eq!(remember::forget(&path, Some(&*sealer)), Ok(true));
        assert!(!remember::is_remembered(&path));
        assert_eq!(remember::forget(&path, Some(&*sealer)), Ok(false));

        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let store = remembering(&path, Arc::new(ScriptedUnlocker::new(&[])), &sealer, true);
        assert_eq!(store.remembered(), Some(true));
        store.set_remember(false);
        assert_eq!(store.remembered(), Some(false));

        remember::seal(&path, &Secret::new(MASTER), &*sealer).unwrap();
        let _off = remembering(&path, Arc::new(ScriptedUnlocker::new(&[])), &sealer, false);
        assert!(
            !remember::is_remembered(&path),
            "a store built with the switch off forgets a left-over sidecar"
        );
    }

    #[test]
    fn the_panels_box_seals_and_an_unticked_box_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault(dir.path(), "vault.dat");
        let sealer = sealer();
        let unticked = Arc::new(Ticking {
            inner: ScriptedUnlocker::new(&[MASTER]),
            tick: AtomicBool::new(false),
        });
        remembering(&path, unticked, &sealer, false)
            .prepare_existing()
            .unwrap();
        assert!(!remember::is_remembered(&path));

        let ticked = Arc::new(Ticking {
            inner: ScriptedUnlocker::new(&[MASTER]),
            tick: AtomicBool::new(true),
        });
        remembering(&path, ticked, &sealer, false)
            .prepare_existing()
            .unwrap();
        assert!(remember::is_remembered(&path), "the ticked box seals");
        let asked = Arc::new(ScriptedUnlocker::new(&[]));
        remembering(&path, asked.clone(), &sealer, true)
            .prepare_existing()
            .unwrap();
        assert_eq!(asked.count(), 0);
    }

    #[test]
    fn the_keyring_sealer_binds_the_value_to_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let a = vault(dir.path(), "a.dat");
        let chain = emuterra_secrets::MemoryKeychain::new();
        let sealer: Arc<dyn Sealer> = Arc::new(remember::KeyringSealer::new(chain.clone()));
        remember::seal(&a, &Secret::new(MASTER), &*sealer).unwrap();
        let bytes = std::fs::read(remember::sidecar_path(&a)).unwrap();
        assert_eq!(
            bytes.len(),
            6,
            "the sidecar holds no secret on the keyring path"
        );
        match remember::recall(&a, &*sealer) {
            Recall::Master(m) => assert_eq!(m.expose(), MASTER),
            other => panic!("expected the master, got {other:?}"),
        }
        emuterra_secrets::rekey(&a, MASTER, "another-fictional-master").unwrap();
        assert!(matches!(remember::recall(&a, &*sealer), Recall::Stale(_)));
        assert!(!remember::is_remembered(&a));
    }
}

/// A vault made by the first handle, and a second handle opened on the same
/// file — the window and a command of another process.
fn two_handles(path: &Path) -> (VaultStore, VaultStore) {
    let first = store_at(path, Arc::new(ScriptedUnlocker::new(&[MASTER, MASTER])));
    first.prepare().expect("the vault is created");
    let second = store_at(path, Arc::new(ScriptedUnlocker::new(&[MASTER])));
    second.prepare().expect("the second handle opens");
    (first, second)
}

#[test]
fn a_handle_reads_and_writes_on_top_of_what_another_one_wrote() {
    let dir = tempfile::tempdir().expect("a directory");
    let (first, second) = two_handles(&dir.path().join("vault.dat"));
    let other = SecretKey::ssh("192.0.2.83", 22, "root");

    first.set(&key(), &Secret::new("old")).expect("set");
    second
        .set(&other, &Secret::new("theirs"))
        .expect("the second handle saves on top");
    let read = |store: &VaultStore, key: &SecretKey| {
        store
            .get(key)
            .expect("read")
            .map(|s| s.expose().to_string())
    };
    assert_eq!(read(&first, &other).as_deref(), Some("theirs"));

    second.set(&key(), &Secret::new("new")).expect("set");
    assert_eq!(
        read(&first, &key()).as_deref(),
        Some("new"),
        "not the old one"
    );

    first.delete(&other).expect("delete");
    assert_eq!(read(&second, &other), None);
    assert_eq!(read(&second, &key()).as_deref(), Some("new"));
}

#[test]
fn a_handle_whose_key_no_longer_opens_the_file_locks() {
    let dir = tempfile::tempdir().expect("a directory");
    let (first, second) = two_handles(&dir.path().join("vault.dat"));
    second
        .change_master_password(MASTER, "another-master")
        .expect("the master password is changed");

    assert!(first.set(&key(), &Secret::new(MARKER)).is_err());
    assert!(
        !first.is_open(),
        "the next use asks for the master password"
    );
}

#[test]
fn a_set_that_could_not_be_saved_leaves_nothing_in_memory() {
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join("vault.dat");
    let (first, _second) = two_handles(&path);
    let held = emuterra_fsutil::FileLock::acquire_with(
        &path,
        emuterra_secrets::keyring_store::DEFAULT_LOCK_OPTIONS,
    )
    .expect("the lock");

    assert!(first.set(&key(), &Secret::new(MARKER)).is_err());
    drop(held);
    assert_eq!(first.get(&key()).expect("read"), None);
}
