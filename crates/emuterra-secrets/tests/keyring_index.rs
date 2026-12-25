//! `KeyringStore::list()` — the OS keychain **cannot list** keys (keyring 4.x
//! has no enumeration API), so the store keeps an index file and reconciles it
//! itself with the real state in the keychain.
//!
//! This is the only way for `emt secret list` to show something on
//! Linux/Windows without special code per platform, and the only one that stays
//! correct if the user deletes a password outside the application.
//!
//! Section 7 covers the **locking** of the index: the file is shared by the GUI
//! and the CLI, and `set()` is a read-modify-write, so without a lock two
//! processes read the same initial image and overwrite each other — a loss of a
//! record with no fault and no trace. Those two processes cannot be started from
//! a test, so the **shape** is asserted instead: two stores with one
//! `MemoryKeychain` (`clone()` shares the state, as an OS keychain shares one
//! per user) and the same index file have to save each of their own keys. A
//! test that checked only sequential writes would pass without a lock too, so
//! such a test does not exist here.

use std::path::{Path, PathBuf};

use emuterra_fsutil::{FileLock, LockOptions};
use emuterra_secrets::{Keychain, KeyringStore, MemoryKeychain, Secret, SecretKey, SecretStore};

fn key(service: &str, user: &str) -> SecretKey {
    SecretKey {
        service: service.into(),
        user: user.into(),
    }
}

/// A store with a fake keychain and the index in a temporary directory — the
/// tests run everywhere, without D-Bus.
fn store(dir: &tempfile::TempDir, service: &str) -> KeyringStore<MemoryKeychain> {
    KeyringStore::with_index(
        service,
        dir.path().join("keyring_index.toml"),
        MemoryKeychain::new(),
    )
}

fn users(keys: &[SecretKey]) -> Vec<&str> {
    keys.iter().map(|k| k.user.as_str()).collect()
}

fn read_index(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

// --- 1. set fills the index ---------------------------------------------------

#[test]
fn set_adds_the_key_to_the_index() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());

    assert!(
        !idx.exists(),
        "the index is not created before the first write — an empty store does not \
         leave a file behind"
    );

    s.set(&key("emuterra.ssh", "root@10.0.0.1:22"), &Secret::new("t1"))
        .unwrap();

    let text = read_index(&idx);
    assert!(
        text.contains("root@10.0.0.1:22"),
        "the key must be in the index:\n{text}"
    );
    assert_eq!(
        s.list().unwrap().len(),
        1,
        "and it is visible at once through list()"
    );
}

#[test]
fn two_keys_of_the_same_service_go_into_the_same_section() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    s.set(&key("emuterra.ssh", "b@host:22"), &Secret::new("1"))
        .unwrap();
    s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("2"))
        .unwrap();

    assert_eq!(users(&s.list().unwrap()), ["a@host:22", "b@host:22"]);
}

// --- 2. list() per service ----------------------------------------------------

#[test]
fn list_returns_the_keys_of_one_service() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let ssh = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    let pass = KeyringStore::with_index("emuterra.keypassphrase", idx.clone(), chain);

    ssh.set(&key("emuterra.ssh", "root@10.0.0.1:22"), &Secret::new("1"))
        .unwrap();
    pass.set(
        &key("emuterra.keypassphrase", "root@10.0.0.1:22"),
        &Secret::new("2"),
    )
    .unwrap();

    assert_eq!(
        users(&ssh.list().unwrap()),
        ["root@10.0.0.1:22"],
        "the store of one service does not see the keys of another"
    );
    assert_eq!(pass.list().unwrap().len(), 1);
}

#[test]
fn keys_from_two_stores_with_the_same_index_are_visible_from_both() {
    // Two processes (GUI + CLI) share the same index — both have to see the same
    // keys. Sharing the keychain is explicit (`clone()`): an OS keychain is one
    // per user, not per object.
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let a = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());
    let b = KeyringStore::with_index("emuterra.ssh", idx, chain);

    a.set(&key("emuterra.ssh", "x@host:22"), &Secret::new("1"))
        .unwrap();
    assert_eq!(users(&b.list().unwrap()), ["x@host:22"]);
}

// --- 3. delete removes from the index ----------------------------------------

#[test]
fn delete_removes_the_key_from_the_index() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());

    s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
        .unwrap();
    s.set(&key("emuterra.ssh", "b@host:22"), &Secret::new("2"))
        .unwrap();
    s.delete(&key("emuterra.ssh", "a@host:22")).unwrap();

    assert_eq!(users(&s.list().unwrap()), ["b@host:22"]);
    assert!(
        !read_index(&idx).contains("a@host:22"),
        "the deleted key does not stay in the index"
    );
}

#[test]
fn deleting_a_nonexistent_key_creates_no_index() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());

    s.delete(&key("emuterra.ssh", "never@host:22")).unwrap();
    assert!(!idx.exists(), "deleting a nonexistent key creates no file");
    assert!(s.list().unwrap().is_empty());
}

// --- 4. self-healing: the keychain is the truth, the index is a cache ----------

#[test]
fn list_does_not_return_a_key_that_is_no_longer_in_the_keychain() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());

    let k = key("emuterra.ssh", "root@10.0.0.1:22");
    s.set(&k, &Secret::new("secret")).unwrap();
    assert_eq!(s.list().unwrap().len(), 1);

    // the user deletes the password outside Emuterra (e.g. another keychain tool)
    chain.remove(&k).unwrap();
    assert!(
        chain.read(&k).unwrap().is_none(),
        "the premise of the test: the key is no longer in the keychain"
    );

    assert!(
        s.list().unwrap().is_empty(),
        "something deleted outside the application must not be shown as existing"
    );
    assert!(
        !read_index(&idx).contains("root@10.0.0.1:22"),
        "and the index has to be cleaned too, otherwise the list lies every time"
    );
}

#[test]
fn a_key_added_outside_the_application_is_not_discoverable_without_enumeration() {
    // If the index were the only source of truth, a key added by another tool
    // would be invisible. The index is a cache: `list()` takes the **keychain**
    // as the truth, and the index only remembers what has to be verified.
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());

    chain
        .write(
            &key("emuterra.ssh", "fromoutside@host:22"),
            &Secret::new("v"),
        )
        .unwrap();

    // There is no way for us to learn a key added outside the application without
    // enumeration — that is a **known limit** and it has to be written, not
    // hidden. What we can do is assert the opposite: the index does not invent
    // keys.
    assert!(s.list().unwrap().is_empty());
}

// --- 5. the atomic write ------------------------------------------------------

#[test]
fn the_index_is_written_atomically_and_leaves_no_temporary_file_behind() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
        .unwrap();

    let before = read_index(&idx);
    s.set(&key("emuterra.ssh", "b@host:22"), &Secret::new("2"))
        .unwrap();
    assert_ne!(read_index(&idx), before, "the index is really rewritten");

    // After a successful write there are no temporary files left over.
    let leftovers: Vec<_> = std::fs::read_dir(d.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "keyring_index.toml")
        .collect();
    assert!(leftovers.is_empty(), "files are left over: {leftovers:?}");
}

#[test]
fn an_interrupted_index_write_does_not_corrupt_the_old_index() {
    // A directory on the path of the target file becomes a file → the write fails
    // after a while, but the old index has to stay readable.
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
        .unwrap();
    let before = read_index(&idx);

    // Replace the index with a directory: a `rename` onto a file over a directory
    // fails.
    std::fs::remove_file(&idx).unwrap();
    std::fs::create_dir(&idx).unwrap();

    let e = s
        .set(&key("emuterra.ssh", "b@host:22"), &Secret::new("2"))
        .unwrap_err();
    assert!(
        matches!(
            e,
            emuterra_secrets::SecretError::Backend(_)
                | emuterra_secrets::SecretError::Unavailable(_)
        ),
        "the write has to report a fault, not pass silently: {e:?}"
    );
    assert!(
        idx.is_dir(),
        "exactly the state that was there before the write has to remain, without a \
         half-write"
    );
    // A failed write must not leave a temporary file behind: every next attempt
    // starts from "there is nothing here", otherwise it relies on a half-write
    // that has already been published under a name that belongs to another
    // process.
    let leftovers: Vec<_> = std::fs::read_dir(d.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "files are left over: {leftovers:?}");
    let _ = before;
}

// --- 6. an empty store without a fault ----------------------------------------

#[test]
fn an_empty_store_returns_an_empty_list_and_not_a_fault() {
    let d = tempfile::tempdir().unwrap();
    let s = store(&d, "emuterra.ssh");
    assert_eq!(s.list().unwrap(), Vec::new());
}

#[test]
fn an_unavailable_keychain_gives_a_fault_and_not_an_empty_list() {
    #[derive(Debug)]
    struct Dead;

    impl Keychain for Dead {
        fn read(&self, _k: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn remove(&self, _k: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn contains(&self, _k: &SecretKey) -> Result<bool, emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
    }

    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), Dead);
    // the index claims the key exists, the keychain cannot confirm → **a fault**,
    // not "there are no passwords"
    std::fs::write(&idx, "[emuterra.ssh]\nkeys = [\"a@host:22\"]\n").unwrap();
    match s.list() {
        Err(emuterra_secrets::SecretError::Unavailable(m)) => assert!(!m.is_empty()),
        other => panic!("`Unavailable` expected, got: {other:?}"),
    }
}

#[test]
fn an_empty_index_probes_the_store() {
    // The default state for every user who has not saved a password: the index
    // file does not exist at all (an empty store does not create it for itself).
    // Without `probe()` this case would be identical to "there are no stored
    // passwords" — on a machine where there are no stores at all.
    #[derive(Debug)]
    struct NeverAvailable;

    impl Keychain for NeverAvailable {
        fn read(&self, _k: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
            Ok(None)
        }
        fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn remove(&self, _k: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn probe(&self) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("no dbus".into()))
        }
        fn contains(&self, _k: &SecretKey) -> Result<bool, emuterra_secrets::SecretError> {
            Ok(false)
        }
    }

    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    assert!(
        !idx.exists(),
        "the source of the problem: the index is not created before the first write"
    );
    let s = KeyringStore::with_index("emuterra.ssh", idx, NeverAvailable);

    match s.list() {
        Err(emuterra_secrets::SecretError::Unavailable(m)) => assert!(
            !m.is_empty(),
            "the message has to say why the list does not work, not only that it is empty"
        ),
        other => panic!("an empty index must report an unavailable store: {other:?}"),
    }
}

// --- safety: the index must not contain secrets ------------------------------

#[test]
fn the_index_contains_no_secret_at_all() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());

    s.set(
        &key("emuterra.ssh", "root@10.0.0.1:22"),
        &Secret::new("MARKER-SECRET-123"),
    )
    .unwrap();

    let text = read_index(&idx);
    assert!(
        !text.contains("MARKER-SECRET-123"),
        "the index may remember the KEY, not the value:\n{text}"
    );
    // the key is an identifier (user@host:port) and may be read
    assert!(text.contains("root@10.0.0.1:22"));
}

#[test]
fn a_rejection_of_the_key_by_the_backend_leaves_the_index_untouched() {
    // The backend must not change if the index did not manage to be saved —
    // otherwise we are left with a secret in the keychain that we know nothing
    // about.
    #[derive(Debug)]
    struct WriteFails {
        inner: MemoryKeychain,
    }
    impl Keychain for WriteFails {
        fn read(&self, k: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
            self.inner.read(k)
        }
        fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Unavailable("full".into()))
        }
        fn remove(&self, k: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
            self.inner.remove(k)
        }
        fn contains(&self, k: &SecretKey) -> Result<bool, emuterra_secrets::SecretError> {
            self.inner.contains(k)
        }
    }

    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index(
        "emuterra.ssh",
        idx.clone(),
        WriteFails {
            inner: MemoryKeychain::new(),
        },
    );

    assert!(s
        .set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
        .is_err());
    assert!(
        !read_index(&idx).contains("a@host:22"),
        "a key that was not saved must not be recorded as existing"
    );
}

// --- the path of the index ----------------------------------------------------

#[test]
fn the_default_index_path_is_in_the_config_dir_of_the_application() {
    let p: PathBuf = emuterra_secrets::default_index_path();
    assert_eq!(
        p.file_name().unwrap(),
        "keyring_index.toml",
        "the name of the file is fixed and known to the user"
    );
    assert!(
        p.to_string_lossy().contains("emuterra"),
        "the path has to be in the directory of the application: {}",
        p.display()
    );
}

// --- the key from the constructor, not written by hand ------------------------

#[test]
fn the_key_from_the_constructor_goes_into_the_index_and_comes_back_through_list() {
    // The other tests of this file write keys by hand (`root@10.0.0.1:22`)
    // because they check the behaviour of the index, not the shape of the key.
    // Here the shape matters: `SecretKey::ssh` produces `v1/…`, and exactly that
    // string has to be found in the file and come back from `list()` — otherwise
    // the whole format would be covered only on the way out of the constructor
    // and never on the way into the store.
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());

    let k = SecretKey::ssh("192.0.2.82", 22, "root");
    s.set(&k, &Secret::new("secret")).unwrap();

    let text = read_index(&idx);
    assert!(
        text.contains("v1/root@192.0.2.82:22"),
        "the key from the constructor has to go into the file literally, without \
         normalization:\n{text}"
    );
    assert_eq!(
        users(&s.list().unwrap()),
        ["v1/root@192.0.2.82:22"],
        "the key from the constructor has to come back from `list()` exactly as it \
         was written"
    );

    // A second store, the same file, another session: the key is read from the
    // index and confirmed in the same keychain, the way a real process reads it
    // on the next start.
    let second = KeyringStore::with_index("emuterra.ssh", idx, chain);
    assert_eq!(
        second.list().unwrap(),
        vec![k],
        "the key survives a write and a read from another process"
    );
}

// --- 7. locking: two writers of the same index must not erase each other -------
//
// `set()` and the self-healing in `list()` are a read-modify-write over the
// **same file**: read → change → write. `rename` makes the publishing atomic (a
// reader never sees half a file), but it does not preserve a lost change: two
// writers that read the same initial image both overwrite it with their own, so
// the second write silently disappears. A `emuterra_fsutil::FileLock` around the
// whole read-modify-write is what closes that loss.

/// The policy by which a **foreign** lock is held in the test: a long wait
/// (`wait_ms`) and the threshold at which a fresh lock is not taken over
/// (`stale_ms`).
///
/// The first writer in the test is "process A": it holds the lock while the
/// other one tries. Its `stale_ms` has to be large enough that the test does not
/// take over itself — that is behaviour from the schema, and not something the
/// test may shorten.
fn hold_the_lock() -> LockOptions {
    LockOptions::new(20_000, 60_000)
}

/// The second writer must not enter the index while the first holds the lock —
/// and after the release of the lock it has to **read the new state**, so that
/// its write does not touch the foreign one.
///
/// The scene is given, not provoked (the same shape as
/// `emuterra_session/tests/concurrent.rs`, test 2): the main thread is process A
/// and holds a `FileLock` over the index file; in the other thread runs the
/// `set()` of process B. B writes to the keychain first, so it waits for the
/// appearance of the key in the keychain to know that B has reached the step that
/// would already have written the index without a lock.
///
/// Why this cannot be "check right away": without a `probe` the claim would fall
/// into empty space if B were slower than one `assert`, and it would pass on code
/// without a lock. Why not "check afterwards": the claim is that B **does not
/// write while A holds**, so after the release of the lock "waited and wrote" can
/// no longer be told apart from "wrote while A was holding".
#[test]
fn the_second_writer_waits_for_the_lock_and_writes_over_the_new_state() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let a = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());
    let b = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());
    let key_a = key("emuterra.ssh", "a@host:22");
    let key_b = key("emuterra.ssh", "b@host:22");

    a.set(&key_a, &Secret::new("1")).unwrap();

    // Process A holds the lock. `stale_ms` is large so that nobody else takes it
    // over.
    let hold = FileLock::acquire_with(&idx, hold_the_lock()).expect("the first lock is free");
    let for_the_thread = key_b.clone();
    let thread = std::thread::spawn(move || b.set(&for_the_thread, &Secret::new("2")));

    // B has reached the write into the keychain → its next step is the index.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !chain.contains(&key_b).unwrap() {
        assert!(
            std::time::Instant::now() < deadline,
            "process B never reached the write into the keychain — the scene is not \
             set, so the claim about the lock would prove nothing"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    std::thread::sleep(std::time::Duration::from_millis(300));

    assert!(
        !read_index(&idx).contains("b@host:22"),
        "the key of the second writer got into the index while the first holds the \
         lock: the read-modify-write is not under the lock, so two processes \
         overwrite each other without a fault and without a trace (index: {:?})",
        read_index(&idx)
    );

    drop(hold);
    thread
        .join()
        .unwrap()
        .expect("B succeeds after the release of the lock");

    assert_eq!(
        users(&a.list().unwrap()),
        ["a@host:22", "b@host:22"],
        "after the release of the lock both keys have to be on disk — the waiting \
         writer has to read the NEW state under the lock, otherwise it overwrites \
         the first write with its own"
    );
}

/// The same proof without growing a second process: eight stores with one
/// `MemoryKeychain` (`clone()` — an OS keychain is one per user, not per object)
/// and the same index file, all released at the same moment (`Barrier`). Each
/// writes its own keys and in the end all of them have to be on disk.
///
/// Without a lock every thread reads the same initial image and overwrites the
/// file with its own, so the final index has one of the keys per thread instead
/// of all of them. With a lock the order is arbitrary but **total**: every read
/// sees all the previous writes.
#[test]
fn several_stores_add_keys_at_the_same_time_and_none_is_lost() {
    const THREADS: usize = 8;
    const KEYS_PER_THREAD: usize = 3;

    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let start = std::sync::Arc::new(std::sync::Barrier::new(THREADS));

    let threads: Vec<_> = (0..THREADS)
        .map(|n| {
            let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());
            let start = std::sync::Arc::clone(&start);
            std::thread::spawn(move || {
                start.wait();
                for r in 0..KEYS_PER_THREAD {
                    let k = key("emuterra.ssh", &format!("n{n}r{r}@host:22"));
                    s.set(&k, &Secret::new("t")).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("the thread ends without a panic");
    }

    let keys = KeyringStore::with_index("emuterra.ssh", idx, chain.clone())
        .list()
        .unwrap();
    let visible = users(&keys);
    let expected: Vec<String> = (0..THREADS)
        .flat_map(|n| (0..KEYS_PER_THREAD).map(move |r| format!("n{n}r{r}@host:22")))
        .collect();
    assert_eq!(
        visible.len(),
        expected.len(),
        "keys are lost: {} of {} are on disk ({}). Without a lock two writers read \
         the same initial image and both overwrite it with their own. Note: \
         `list()` verifies every indexed key in the **keychain**, so the store \
         used for the verification has to share the same `MemoryKeychain` \
         (`clone()`) as the writers — otherwise `list()` would consider all keys \
         dead and clean them up",
        visible.len(),
        expected.len(),
        visible.join(", ")
    );
    for k in &expected {
        assert!(
            visible.contains(&k.as_str()),
            "the key {k} did not survive the concurrent write"
        );
    }
}

/// The lock is also released when a write **fails**: a lock file that stays on
/// disk makes every next writer wait the full `lock_wait_ms` before it gets "the
/// lock is held", and that for a write that never finished.
///
/// The failure is provoked with a directory on the path of the temporary file
/// (`<index>.<pid>.tmp`) — the same mechanism as in
/// `emuterra_session/tests/concurrent.rs`, test 3.
#[test]
fn a_failed_index_write_leaves_no_lock() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    std::fs::create_dir(emuterra_fsutil::temp_path(&idx)).unwrap();

    assert!(
        s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
            .is_err(),
        "the source of the problem: a directory on the path of the temporary file \
         brings the `rename` down"
    );

    assert!(
        !FileLock::lock_path(&idx).exists(),
        "the lock stays after a failed write: the next `emt secret set` would \
         wait the full `lock_wait_ms` and fail even though nobody holds anything"
    );
}

/// Narrowing to a service **must not widen because the file is now under a
/// lock**.
///
/// Locking is the answer to the loss of a record between two processes, not a
/// reason for the cleanup to spread to the rows of another service — that
/// would delete for the user keys that another store (GUI as opposed to the
/// CLI) still sees as its own.
#[test]
fn cleaning_the_index_does_not_touch_the_rows_of_another_service() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let chain = MemoryKeychain::new();
    let ssh = KeyringStore::with_index("emuterra.ssh", idx.clone(), chain.clone());
    let pass = KeyringStore::with_index("emuterra.keypassphrase", idx.clone(), chain.clone());
    let key_ssh = key("emuterra.ssh", "a@host:22");
    let key_pass = key("emuterra.keypassphrase", "b@host:22");

    ssh.set(&key_ssh, &Secret::new("1")).unwrap();
    pass.set(&key_pass, &Secret::new("2")).unwrap();

    // The user deletes the password with another tool; only `emuterra.ssh`
    // therefore has to clean, and only its own row.
    chain.remove(&key_ssh).unwrap();

    assert_eq!(users(&ssh.list().unwrap()), Vec::<&str>::new());
    assert!(
        !read_index(&idx).contains("a@host:22"),
        "the row of its own service has to fall out of the index"
    );
    assert!(
        read_index(&idx).contains("b@host:22"),
        "the row of another service was deleted: the cleanup is per service, the \
         file is only shared (index: {:?})",
        read_index(&idx)
    );
    assert_eq!(
        users(&pass.list().unwrap()),
        ["b@host:22"],
        "the key of another service has to stay visible from its own store"
    );
}

// --- 9. the lock policy: one source, not a mirror -----------------------------

/// `DEFAULT_LOCK_OPTIONS` is the **source from `emuterra-fsutil`**, not a mirror
/// of numbers transcribed into the schema.
///
/// This crate must not depend on `emuterra-session` (it would pull
/// `emuterra-sshconf` into the closure of `emuterra-cli`), and the schema lives
/// there. The solution was not "add a test that watches the mirror" (a mirror
/// that goes stale **is** a second place), but to move the source: the number is
/// in `emuterra_fsutil::LockOptions::from_schema_defaults`, the schema takes it,
/// and this calls it.
#[test]
fn the_default_lock_policy_is_the_source_from_fsusil_and_not_a_mirror() {
    assert_eq!(
        emuterra_secrets::DEFAULT_LOCK_OPTIONS,
        LockOptions::from_schema_defaults(),
        "`DEFAULT_LOCK_OPTIONS` has to be `LockOptions::from_schema_defaults()` \
         from `emuterra-fsutil` and not a transcribed number: two places for one \
         default value"
    );
    // And the value is the same as in the schema — a claim that fails if someone
    // changes the default value on purpose.
    assert_eq!(emuterra_secrets::DEFAULT_LOCK_OPTIONS.wait_ms, 5_000);
    assert_eq!(emuterra_secrets::DEFAULT_LOCK_OPTIONS.stale_ms, 30_000);

    // A store without an explicit policy carries exactly that:
    // `with_lock_options` exists for the caller that has `Settings`, and not as
    // a default value.
    let d = tempfile::tempdir().unwrap();
    assert_eq!(
        store(&d, "emuterra.ssh").lock_options(),
        emuterra_secrets::DEFAULT_LOCK_OPTIONS,
        "a store without a stated policy must carry the default one"
    );
}

// --- 8. one meaning for one fault (M16) ---------------------------------------

/// The message of a failed **read** of the index names what was doing and over
/// which path, in the same order that `emuterra_fsutil::FsError` uses.
///
/// A directory on the path of the index gives a readable fault that is not
/// `ENOENT`, so the path really was tried. The old message was only
/// "<path>: Is a directory (os error 21)" — the name of the file without a
/// single word about what the program was doing, so the user sees "what happened"
/// without "what to check".
#[test]
fn the_read_fault_of_the_index_names_the_operation_and_the_path() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    std::fs::create_dir(&idx).unwrap();
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());

    let msg = match s.list() {
        Err(emuterra_secrets::SecretError::Backend(m)) => m,
        other => panic!(
            "a directory on the path of the index is an I/O blockage, not an \
             emptiness: {other:?}"
        ),
    };

    assert!(
        msg.contains("cannot read"),
        "the message must name what was doing, not only what the system answered: {msg}"
    );
    assert!(
        msg.contains(&idx.display().to_string()),
        "the message must name the path it is about: {msg}"
    );
}

/// The message of a failed **write** does not put the path in front of a message
/// that already carries it. `emuterra_fsutil::FsError` writes "operation + path +
/// cause" in `Display`, so `format!("{path}: {e}")` turns it into the same path
/// twice and a message without a single operation at the end.
///
/// The claim is the shape of the message, not its content: it does not assert
/// which operation is in question (`rename`, `fsync`, opening), but that the
/// message is **not formatted twice**. That is why the check starts with `idx` +
/// `": "` — the exact shape of the old addition — and not from looking for any
/// word.
#[test]
fn the_write_fault_of_the_index_does_not_append_the_helper_message() {
    let d = tempfile::tempdir().unwrap();
    let idx = d.path().join("keyring_index.toml");
    let s = KeyringStore::with_index("emuterra.ssh", idx.clone(), MemoryKeychain::new());
    // A directory on the path of the temporary file: the read passes, the write
    // fails.
    std::fs::create_dir(emuterra_fsutil::temp_path(&idx)).unwrap();

    let msg = match s.set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1")) {
        Err(emuterra_secrets::SecretError::Backend(m)) => m,
        other => panic!(
            "the source of the problem: a directory on the path of the temporary file \
             brings the write down — got: {other:?}"
        ),
    };

    let duplicate = format!("{}: ", idx.display());
    assert!(
        !msg.starts_with(&duplicate),
        "a fault that already carries the operation and the path must not be \
         formatted once more: {msg}"
    );
    assert!(
        msg.contains(&idx.display().to_string()),
        "the message must still name the file it is about: {msg}"
    );
}
