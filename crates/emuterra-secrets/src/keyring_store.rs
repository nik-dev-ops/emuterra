//! The secret stores: `KeyringStore` (the OS store + the index file) and
//! `MemoryStore` (a store in the memory of the process), with **one** trait,
//! `SecretStore`, which is also defined here. `Keychain` — the contract with a
//! keychain backend — is in `keychain.rs`, not here.

use crate::keychain::{Keychain, OSKeychain};
use crate::keyring_index::{self, Index};
use crate::secret::{Secret, SecretError, SecretKey};
use emuterra_fsutil::{FileLock, LockOptions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The lock policy that `KeyringStore` uses **if nobody configures one**.
///
/// `FileLock` does not know the schema (`emuterra-fsutil` has to stay without
/// dependencies), so the caller hands over the numbers. There is no one here:
/// this crate **must not** depend on `emuterra-session` (it would pull
/// `emuterra-sshconf` into the closure of `emuterra-cli`,
/// `crates/emuterra-cli/tests/budget.rs`), and the schema
/// (`general.lock_wait_ms`, `general.lock_stale_ms`) lives precisely there. That
/// is why the number would otherwise be **transcribed** here.
///
/// The solution was not "a better test of the mirror", but a moved **source**:
/// `LockOptions::from_schema_defaults()` in `emuterra-fsutil` holds the numbers,
/// `crates/emuterra-session/src/defaults/` **takes** them from those constants
/// (`Spec::default` is a `&'static str`), and this constant asks the same source.
/// There is no place left that could diverge, so there is also no need to keep
/// the mirror with a test that read the file of another crate as text.
///
/// A caller that **has** the schema (the `GUI`, the `CLI`) does not use this:
/// `with_lock_options` exists to pass the numbers from `Settings` through, and
/// that before the first write of the index.
pub const DEFAULT_LOCK_OPTIONS: LockOptions = LockOptions::from_schema_defaults();

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError>;
    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError>;
    fn delete(&self, key: &SecretKey) -> Result<(), SecretError>;
    /// The keys for `self.service`, sorted.
    fn list(&self) -> Result<Vec<SecretKey>, SecretError>;
    /// The service this store covers (empty = all, for `MemoryStore`).
    fn service(&self) -> &str;
    /// How this store is called in a **sentence a person reads**.
    ///
    /// ## Why the store names itself
    ///
    /// Because "remember the password — it is stored in ___" is a fact about **the
    /// store**, and the caller that built it is not the only thing that knows what it
    /// is: a window, a CLI and a test each hold a different one. A name the caller
    /// makes up is a name that can be wrong, and a name that is wrong here says
    /// "stored in the system keychain" about a memory that dies with the process.
    ///
    /// It is a **name**, never a path: a path is a place a secret could be, and this
    /// string is printed in a dialog and written into a log.
    fn display_name(&self) -> &str;

    /// Prepares the store for use — and **asks the person** if that is what it
    /// takes.
    ///
    /// ## Why this exists
    ///
    /// The vault file is encrypted with a **master password**, so a store over it
    /// cannot answer anything until it has been unlocked. Unlocking means asking a
    /// question, and the question has to be asked **from a worker**: the window's
    /// panel is drawn by the event loop, and a store that asked from the thread
    /// that draws the panels would wait for an answer only that thread can
    /// produce.
    ///
    /// So the store **never asks by itself** — it asks here, and the caller
    /// decides where to call it from. A store that needs no preparation (the
    /// keyring) answers `Ok(())` without knowing that this method exists, which is
    /// why it has a default.
    ///
    /// Calling it twice is harmless: a store that is already open answers at once.
    fn prepare(&self) -> Result<(), SecretError> {
        Ok(())
    }

    /// Prepares the store **without creating it**.
    ///
    /// The difference matters to a command that only **reads** the store: a
    /// listing that created a vault as a side effect would ask a person for a
    /// master password to show them an empty list — and would leave a file
    /// behind on their machine. So the reading commands ask for this one, and
    /// only the writing ones ask for [`SecretStore::prepare`].
    ///
    /// A store that does not exist at all says so, with the way out.
    fn prepare_existing(&self) -> Result<(), SecretError> {
        Ok(())
    }

    /// [`SecretStore::prepare`] for a use that is about to happen, with the
    /// **reason** in words (the master password panel says why it is
    /// asked). The default ignores the reason.
    fn prepare_for(&self, reason: &str) -> Result<(), SecretError> {
        let _ = reason;
        self.prepare()
    }

    /// [`SecretStore::prepare_existing`] with the reason, for a read.
    fn prepare_existing_for(&self, reason: &str) -> Result<(), SecretError> {
        let _ = reason;
        self.prepare_existing()
    }

    /// Locks an in-memory vault handle. Keyring stores have nothing to lock.
    fn lock(&self) -> Result<(), SecretError> {
        Ok(())
    }

    /// Whether this store is an encrypted vault and whether it is open.
    fn vault_status(&self) -> Option<(bool, bool)> {
        None
    }

    /// Changes the encrypted vault's master password while retaining an open
    /// handle under the new password. Stores without a vault reject the call.
    fn change_master_password(&self, _old: &str, _new: &str) -> Result<(), SecretError> {
        Err(SecretError::Backend(
            "the selected credential store is not a vault".into(),
        ))
    }

    /// Turns the remembered master password on or off for this store
    /// (`secrets.vault.remember`). Off forgets the remembered copy at once. A
    /// store that is not a vault has nothing to remember.
    fn set_remember(&self, on: bool) {
        let _ = on;
    }

    /// Whether a remembered master password is on disk for this store; `None`
    /// for a store that is not a vault.
    fn remembered(&self) -> Option<bool> {
        None
    }
}

/// The OS store (`OSKeychain`) + the index file, because the OS store **cannot
/// list itself**: `keyring` 4.x has only operations over a single item.
///
/// That is why the store remembers which keys it wrote itself and **verifies**
/// them in the keychain at `list()`: the user can delete a password with another
/// tool, and the index cleans up after itself so that the list does not lie.
/// `set()` writes to the keychain **first**, and the index only afterwards — the
/// other way round would leave a key the store thinks is saved, and is not.
///
/// The index is one shared file for all services and for both processes (GUI +
/// CLI), and a write into it is a read-modify-write: read, change, write. Without
/// an exclusive lock (`emuterra_fsutil::FileLock`) two writers read the **same**
/// initial image and both overwrite it with their own — the second write
/// silently disappears, with no fault and no trace, and the user sees that one
/// password was saved while the other went back to its default value. The lock is
/// therefore held around the **whole** read-modify-write (take → read → change →
/// write → release), in `locked_index_edit`.
///
/// The boundary that stays written down instead of being hidden: if the write to
/// the keychain passes and the write of the index fails, `set()` returns a fault —
/// the secret is saved and `get()` sees it, but `list()` will not see it until
/// `set()` is repeated. The lost record recovers itself: `set()` is idempotent,
/// and `list()` re-reads the records that are no longer in the keychain. The
/// other boundaries of the index file (the sharing between processes, the name of
/// the temporary file) are in `keyring_index.rs`.
#[derive(Debug, Clone)]
pub struct KeyringStore<K: Keychain = OSKeychain> {
    service: String,
    index_path: PathBuf,
    chain: K,
    /// The policy of waiting and taking over the lock over the index file.
    ///
    /// A field and not only a constant: the numbers from `settings.toml` are
    /// passed by `with_lock_options`, and a `FileLock` reads them **before**
    /// taking the lock.
    lock: LockOptions,
}

impl KeyringStore<OSKeychain> {
    /// A store over the real OS keychain, the index in `default_index_path()`.
    pub fn new(service: impl Into<String>) -> Self {
        Self::with_index(
            service,
            keyring_index::default_index_path(),
            OSKeychain::new(),
        )
    }
}

impl<K: Keychain> KeyringStore<K> {
    /// A store with an explicit index path and a backend — for the tests and for
    /// the calls that want another location (e.g. an isolated profile).
    pub fn with_index(
        service: impl Into<String>,
        index_path: impl Into<PathBuf>,
        chain: K,
    ) -> Self {
        Self {
            service: service.into(),
            index_path: index_path.into(),
            chain,
            lock: DEFAULT_LOCK_OPTIONS,
        }
    }

    /// A store with a **stated** lock policy — the numbers from `settings.toml`.
    ///
    /// Why it exists even though `DEFAULT_LOCK_OPTIONS` is there: this crate does
    /// not read the schema (`emuterra-session` is forbidden as a dependency for
    /// it), so a user who configured the lock waiting has to get **their** value,
    /// not a mirror. A caller that has `Settings` calls this **before** the first
    /// write of the index: the numbers determine how long one waits for the lock.
    ///
    /// It returns `Self` (not `()`) so that it can be chained with `with_index`
    /// in one expression: `KeyringStore::with_index(..).with_lock_options(opts)`.
    pub fn with_lock_options(mut self, opts: LockOptions) -> Self {
        self.lock = opts;
        self
    }

    /// The policy that this store takes over the index file with.
    pub fn lock_options(&self) -> LockOptions {
        self.lock
    }

    /// Leaves only the keys of this store.
    ///
    /// The index file is **shared** by all services (one file, several processes:
    /// GUI + CLI), and the store is bound to one service. The narrowing is done
    /// here, in one place, so that no store can list a foreign service.
    pub fn service_filter(&self, all: Vec<SecretKey>) -> Vec<SecretKey> {
        all.into_iter()
            .filter(|k| k.service == self.service)
            .collect()
    }

    pub fn index_path(&self) -> &Path {
        &self.index_path
    }

    /// All the keys from the index, regardless of the service (`service_filter`
    /// cuts them).
    fn index_candidates(&self) -> Result<Vec<SecretKey>, SecretError> {
        let mut out = Vec::new();
        for (service, users) in keyring_index::read(&self.index_path)? {
            for user in users {
                out.push(SecretKey {
                    service: service.clone(),
                    user,
                });
            }
        }
        Ok(out)
    }

    /// Read–change–write under an exclusive lock: one place through which
    /// **every** change of the index file passes, so that none can be bypassed.
    ///
    /// The order is the same as `BookmarkStore::locked_edit` in
    /// `emuterra-session`: **take → read → change → write → release**. The lock is
    /// held around the reading and the writing together, because each of them is
    /// separately meaningless — under the lock without reading a foreign image is
    /// written, and reading without the lock reads an image that the other one
    /// will overwrite.
    ///
    /// The directory is created **before** taking the lock: `create_new` creates
    /// a file, not a directory, so without that the first `set()` on a fresh
    /// installation (`~/.config/emuterra` does not exist yet) fails with "I
    /// cannot create the lock file" instead of writing the secret.
    ///
    /// `edit` returns `true` if the index was changed; `false` skips the write, so
    /// the `set()` of a key that is already recorded does not touch the file (the
    /// content would be the same, and the `rename` would still replace the inode).
    /// For a deletion that finds nothing that is also the behaviour that was
    /// already there: "the deletion of a nonexistent key does not leave an empty
    /// file behind".
    ///
    /// The fault of taking the lock carries the **target** file, not `….lock`
    /// (`FsError::lock_held` is composed exactly that way), so the user sees which
    /// file was taken and not the name of a marker they did not know exists.
    ///
    /// `with_home` gives `FsError` the home directory, so the path in the message
    /// is written by the `~` rule (`display_path` in `emuterra-fsutil`). This
    /// crate already has `dirs`, so there is no exception: the caller attaches,
    /// `fsutil` asks by itself.
    fn locked_index_edit(
        &self,
        mut edit: impl FnMut(&mut Index) -> bool,
    ) -> Result<(), SecretError> {
        keyring_index::ensure_parent(&self.index_path)?;
        let _lock = FileLock::acquire_with(&self.index_path, self.lock).map_err(|e| {
            SecretError::Backend(e.with_home(dirs::home_dir().as_deref()).to_string())
        })?;
        let mut index = keyring_index::read(&self.index_path)?;
        if edit(&mut index) {
            keyring_index::write(&self.index_path, &index)?;
        }
        Ok(())
    }

    /// Adds the key to the index. It is called **after** a successful write into
    /// the keychain.
    fn index_add(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.locked_index_edit(|index| {
            let users = index.entry(key.service.clone()).or_default();
            if users.contains(&key.user) {
                return false;
            }
            users.push(key.user.clone());
            users.sort();
            true
        })
    }

    /// Removes the keys from the index. If there were none, the file is not
    /// touched — the deletion of a nonexistent key does not leave an empty file
    /// behind.
    ///
    /// The narrowing is **per service**: the loop goes only through the key rows
    /// that `list()` has already narrowed to its own service. The file is shared
    /// for `emuterra.ssh` and `emuterra.keypassphrase`, so deleting foreign rows
    /// means that one store deletes keys the other still sees as its own — and
    /// that is **not** done just because the file is now under the lock: the
    /// lock solves the loss of a record between two processes, and it is not a
    /// permission for foreign rows.
    fn index_remove(&self, keys: &[SecretKey]) -> Result<(), SecretError> {
        self.locked_index_edit(|index| {
            let mut changed = false;
            for key in keys {
                let Some(users) = index.get_mut(&key.service) else {
                    continue;
                };
                let before = users.len();
                users.retain(|u| u != &key.user);
                if users.len() == before {
                    continue;
                }
                changed = true;
                if users.is_empty() {
                    index.remove(&key.service);
                }
            }
            changed
        })
    }
}

impl<K: Keychain> SecretStore for KeyringStore<K> {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        self.chain.read(key)
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.chain.write(key, secret)?;
        self.index_add(key)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.chain.remove(key)?;
        self.index_remove(std::slice::from_ref(key))
    }

    /// The index is a **cache**, the keychain is the truth: every indexed key is
    /// checked in the keychain, and those that no longer exist fall out of the
    /// index.
    ///
    /// A fault of the keychain is **not turned into an empty list**: "your system
    /// has no store" and "you have no stored passwords" are different problems
    /// with different remedies. The cleanup of the index is best-effort — a fault
    /// at writing must not hide the keys that exist, the next call will try again.
    ///
    /// **The boundary the lock introduces.** The cleanup is now under the lock, so
    /// a call can **wait**: while another writer holds `keyring_index.toml.lock`,
    /// `list()` stays without a cleanup, and it will be without one also after
    /// `lock_wait_ms` expires. The cost the user sees is therefore at most
    /// `lock_wait_ms` of waiting for a cleanup that is not even needed for the
    /// answer, and not a fault: the list is always correct, only something is left
    /// on disk for the next call. That is why `list()`, unlike `set()` and
    /// `delete()`, **does not** report "the lock is held" — it would report a
    /// fault in the cleanup of the cache as if the list were broken.
    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        let indexed = self.service_filter(self.index_candidates()?);
        if indexed.is_empty() {
            // The default state: nobody ever saved a password through this store.
            // And here a fault of the store has to come out — otherwise `emt
            // secret list` on a machine without a store claims that there are no
            // passwords.
            self.chain.probe()?;
            return Ok(Vec::new());
        }
        let mut live = Vec::with_capacity(indexed.len());
        let mut stale = Vec::new();
        for key in indexed {
            if self.chain.contains(&key)? {
                live.push(key);
            } else {
                stale.push(key);
            }
        }
        if !stale.is_empty() {
            let _ = self.index_remove(&stale);
        }
        live.sort_unstable();
        live.dedup();
        Ok(live)
    }

    fn service(&self) -> &str {
        &self.service
    }

    /// The OS keychain, by the name a person knows it under.
    ///
    /// **A name and not a path**: the store's files (the index) are an
    /// implementation detail, and a dialog that names a file is a dialog that has
    /// promised something about a place a secret could be.
    fn display_name(&self) -> &str {
        "the system keychain"
    }
}

/// A store in the memory of the process. It is not a password store — it serves
/// the tests and the explicit `--no-store` mode where the user *wants* to be
/// asked every time.
#[derive(Debug, Default)]
pub struct MemoryStore {
    data: std::sync::Mutex<MemoryStoreMap>,
}

/// The content of the simulated store: `(service, `user` identifier)` → secret.
/// The same shape as `KeychainMap` in `keychain.rs` — the name exists so that
/// `map()` returns a readable signature instead of a row of angle brackets that
/// clippy rejects (`type_complexity`).
type MemoryStoreMap = BTreeMap<(String, String), Secret>;

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Repairs the store after a panic that left the lock poisoned — and returns
    /// the content untouched.
    ///
    /// The same claim, the same proof and the same reason as
    /// `MemoryKeychain::clear_poison` (`keychain.rs`): under the lock only
    /// **map** operations run (`get`, `insert`, `remove`, `keys`) and the making
    /// of a `Secret` — no user code, no `panic!`, no `Drop` that can panic. That
    /// is why there is no state that has to be "repaired"; `clear_poison` only
    /// restores the locking, and that is **all** it does.
    ///
    /// Why it is not part of `map()`: the recovery silently changes the behaviour
    /// of the fault that `map()` has just reported, and the caller who sees
    /// `Backend(…poisoned…)` has to decide for itself whether to continue with the
    /// same store or to make a new one. The message that `map()` returns names
    /// both procedures, so the decision stays with the caller.
    ///
    /// No production code calls it — `MemoryStore` is a simulation; but a
    /// message that offers a remedy that does not exist is a message without
    /// content, so the remedy has to be really available to the caller (proof: the
    /// test `the_remedy_offered_in_the_message_really_puts_the_store_back_to_work_without_a_loss`).
    pub fn clear_poison(&self) {
        self.data.clear_poison();
    }

    /// Locks the map, or a fault **with a procedure**.
    ///
    /// The message carries three things: what happened (another thread panicked
    /// while it held the lock), why that does not pass by itself (the `Mutex`
    /// stays poisoned, so every later operation fails the same way) and what the
    /// caller can do (`clear_poison` for the same store, or `new()` if the content
    /// is no longer important to it).
    ///
    /// `Backend`, not `Unavailable`: the store **exists** and works — this is not
    /// a machine without a store. It is not `NotFound` either: "no password"
    /// would claim that the secret is not there, and it is there and readable
    /// after the recovery.
    fn map(&self) -> Result<std::sync::MutexGuard<'_, MemoryStoreMap>, SecretError> {
        self.data.lock().map_err(|_| {
            SecretError::Backend(
                "a thread panicked while holding this in-memory store's lock, so the lock \
                 stays poisoned and every later operation fails the same way: call \
                 `MemoryStore::clear_poison` to keep using this store (its contents are \
                 intact), or drop it and create a new `MemoryStore` — nothing on disk is \
                 affected, this store keeps secrets in memory only"
                    .into(),
            )
        })
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        let g = self.map()?;
        Ok(g.get(&(key.service.clone(), key.user.clone()))
            .map(|s| Secret::new(s.expose())))
    }

    fn set(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        let mut g = self.map()?;
        g.insert(
            (key.service.clone(), key.user.clone()),
            Secret::new(secret.expose()),
        );
        Ok(())
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        let mut g = self.map()?;
        g.remove(&(key.service.clone(), key.user.clone()));
        Ok(())
    }

    fn list(&self) -> Result<Vec<SecretKey>, SecretError> {
        let g = self.map()?;
        let services: std::collections::BTreeSet<&String> = g.keys().map(|(s, _)| s).collect();
        Ok(services
            .into_iter()
            .flat_map(|svc| {
                g.keys()
                    .filter(|(s, _)| s == svc)
                    .map(|(_, u)| SecretKey {
                        service: svc.clone(),
                        user: u.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect())
    }

    fn service(&self) -> &str {
        ""
    }

    /// A store in the memory of the process says so: a password kept here dies with
    /// the program, and a dialog that said "the system keychain" about it would be
    /// lying.
    fn display_name(&self) -> &str {
        "this program's memory (nothing is written to disk)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring_index::INDEX_FILE_NAME;
    use crate::{Keychain, MemoryKeychain};
    use emuterra_fsutil::temp_path;

    fn key(service: &str, user: &str) -> SecretKey {
        SecretKey {
            service: service.into(),
            user: user.into(),
        }
    }

    /// A backend that works but has not a single item — it differs from an
    /// unavailable backend in that `contains` returns `false` instead of a fault.
    #[derive(Debug)]
    struct Empty;

    impl Keychain for Empty {
        fn read(&self, _k: &SecretKey) -> Result<Option<Secret>, SecretError> {
            Ok(None)
        }
        fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), SecretError> {
            Ok(())
        }
        fn remove(&self, _k: &SecretKey) -> Result<(), SecretError> {
            Ok(())
        }
        fn contains(&self, _k: &SecretKey) -> Result<bool, SecretError> {
            Ok(false)
        }
    }

    /// A store with a lock that was **poisoned by a panic of another thread**:
    /// the same check as `chain_with_a_poisoned_lock` in `keychain.rs`, only for
    /// `MemoryStore`.
    fn store_with_a_poisoned_lock() -> MemoryStore {
        let store = MemoryStore::new();
        store
            .set(
                &key("emuterra.ssh.test", "root@host:22"),
                &Secret::new("secret-before-the-panic"),
            )
            .expect("the source of the problem: the write before the panic");
        // `MemoryStore` is not shareable (`Mutex`, not `Arc<Mutex>`), so the
        // thread is opened inside a `scope`; the `join` is **called** although it
        // panics, because the `scope` itself repeats the panic — and here the
        // panic is exactly what is asked for.
        std::thread::scope(|s| {
            let holder = &store.data;
            let thread = s.spawn(move || {
                let _hold = holder
                    .lock()
                    .expect("the lock is held by a thread that does not panic");
                panic!("a deliberate panic while holding the lock of the in-memory store");
            });
            assert!(
                thread.join().is_err(),
                "the source of the problem: the thread that holds the lock did not panic, \
                 so the lock is not poisoned"
            );
        });
        store
    }

    #[test]
    fn a_poisoned_lock_in_the_in_memory_store_says_what_happened_and_how_to_recover() {
        let store = store_with_a_poisoned_lock();
        let k = key("emuterra.ssh.test", "root@host:22");

        // Every operation has to report the same thing — not `get` while `set`
        // silently succeeded: the `Mutex` is poisoned for all of them.
        let errors = [
            store
                .get(&k)
                .map(|s| s.is_some())
                .map_err(|e| e.to_string()),
            store
                .set(&k, &Secret::new("x"))
                .map(|_| true)
                .map_err(|e| e.to_string()),
            store.delete(&k).map(|_| true).map_err(|e| e.to_string()),
            store
                .list()
                .map(|v| !v.is_empty())
                .map_err(|e| e.to_string()),
        ];
        for (name, g) in ["get", "set", "delete", "list"].into_iter().zip(errors) {
            let g = g.expect_err(&format!(
                "the source of the problem: `{name}` reported no fault"
            ));
            let lowercase = g.to_lowercase();
            assert!(
                matches_in_the_message(&g),
                "`{name}` over a poisoned lock must name the procedure that recovers \
                 the lock: {g}"
            );
            assert!(
                lowercase.contains("panic") || lowercase.contains("poison"),
                "`{name}` must say **what happened**, not only name the mechanism: {g}"
            );
        }
    }

    /// The message says "call `clear_poison`" — so the remedy has to exist, to
    /// work, and to **not lose the content**. A remedy that does not exist is
    /// worse than a message that does not offer it.
    fn matches_in_the_message(g: &str) -> bool {
        g.contains("clear_poison")
    }

    #[test]
    fn the_remedy_offered_in_the_message_really_puts_the_store_back_to_work_without_a_loss() {
        let store = store_with_a_poisoned_lock();
        let k = key("emuterra.ssh.test", "root@host:22");

        store.clear_poison();

        assert_eq!(
            store.get(&k).unwrap().map(|s| s.expose().to_string()),
            Some("secret-before-the-panic".into()),
            "after `clear_poison` the store has to work as before the panic, and the \
             content has to stay the same — that is why the recovery is safe here, \
             and not \"lose everything and start over\""
        );
        store
            .set(
                &key("emuterra.ssh.test", "another@host:22"),
                &Secret::new("after-the-remedy"),
            )
            .unwrap();
        assert_eq!(
            store.list().unwrap().len(),
            2,
            "after the recovery the store has to accept new writes too, not only read \
             the old ones"
        );
    }

    #[test]
    fn memory_store_roundtrip() {
        let store = MemoryStore::new();
        let k = key("emuterra.ssh.test", "root@host:22");
        assert_eq!(store.get(&k).unwrap(), None);

        store.set(&k, &Secret::new("secret")).unwrap();
        assert_eq!(
            store.get(&k).unwrap().map(|s| s.expose().to_string()),
            Some("secret".into())
        );

        store.delete(&k).unwrap();
        assert_eq!(store.get(&k).unwrap(), None);
    }

    #[test]
    fn memory_store_lists_all_services_sorted() {
        // `MemoryStore::service()` is empty = it covers all services, unlike
        // `KeyringStore` which is bound to one.
        let store = MemoryStore::new();
        store.set(&key("b", "x"), &Secret::new("3")).unwrap();
        store.set(&key("a", "z"), &Secret::new("1")).unwrap();
        store.set(&key("a", "m"), &Secret::new("2")).unwrap();

        assert_eq!(
            store.list().unwrap(),
            vec![key("a", "m"), key("a", "z"), key("b", "x")]
        );
    }

    #[test]
    fn keyring_store_service_is_the_one_it_was_built_with() {
        let store = KeyringStore::new("emuterra.ssh");
        assert_eq!(store.service(), "emuterra.ssh");
        assert_eq!(
            MemoryStore::new().service(),
            "",
            "a MemoryStore covers all services"
        );
    }

    #[test]
    fn keyring_store_reports_failure_as_error_not_panic() {
        // The claim is that a **failing backend becomes an error and not a panic**.
        //
        // It used to be provoked by giving the OS keychain an empty service name,
        // on the claim that "an empty service string is invalid for every keyring
        // backend". That is true of the Unix backends and **false of Windows'**,
        // which accepts the name and answers `Ok(None)` — so on a Windows machine
        // the test failed with
        //
        //     a fault of the keyring expected, got: Ok(None)
        //
        // while the code under test was correct and the platform was merely
        // disagreeing with the premise.
        //
        // The same claim, asked of the same code, with a backend that fails
        // **because it is told to**. `an_empty_index_probes_the_store` below
        // already carries such a `Keychain`; this one fails on `read`, so the call
        // under test is `get`.
        #[derive(Debug)]
        struct FailingKeychain;
        impl Keychain for FailingKeychain {
            fn read(&self, _k: &SecretKey) -> Result<Option<Secret>, SecretError> {
                Err(SecretError::Unavailable(
                    "the keyring is not reachable".into(),
                ))
            }
            fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), SecretError> {
                Err(SecretError::Unavailable(
                    "the keyring is not reachable".into(),
                ))
            }
            fn remove(&self, _k: &SecretKey) -> Result<(), SecretError> {
                Err(SecretError::Unavailable(
                    "the keyring is not reachable".into(),
                ))
            }
            fn probe(&self) -> Result<(), SecretError> {
                Err(SecretError::Unavailable(
                    "the keyring is not reachable".into(),
                ))
            }
            fn contains(&self, _k: &SecretKey) -> Result<bool, SecretError> {
                Err(SecretError::Unavailable(
                    "the keyring is not reachable".into(),
                ))
            }
        }

        let store = KeyringStore::with_index(
            "emuterra.ssh",
            std::env::temp_dir().join(format!("emuterra-keyring-never-{}.idx", std::process::id())),
            FailingKeychain,
        );
        match store.get(&key("emuterra.ssh", "x")) {
            Err(SecretError::Backend(_))
            | Err(SecretError::Unavailable(_))
            | Err(SecretError::Denied) => {}
            other => panic!("a fault of the keyring expected, got: {other:?}"),
        }
    }

    #[test]
    fn unavailable_backend_is_distinguishable_from_not_found() {
        let e = SecretError::Unavailable("no dbus".into());
        assert_ne!(e, SecretError::NotFound);
    }

    // --- `KeyringStore` over a simulated keychain -------------------------------

    /// A store over a simulated keychain, with the index in a temporary
    /// directory, and a **second handle to the same keychain**
    /// (`chain.clone()`). The sharing is explicit — `MemoryKeychain::new()` gives
    /// a new, empty keychain.
    fn indexed_store(
        dir: &tempfile::TempDir,
        service: &str,
    ) -> (KeyringStore<MemoryKeychain>, MemoryKeychain) {
        let chain = MemoryKeychain::new();
        let store =
            KeyringStore::with_index(service, dir.path().join(INDEX_FILE_NAME), chain.clone());
        (store, chain)
    }

    #[test]
    fn service_filter_keeps_only_this_store() {
        let store = KeyringStore::new("emuterra.ssh");
        let kept = store.service_filter(vec![
            key("emuterra.ssh", "a@host:22"),
            key("emuterra.keypassphrase", "a@host:22"),
            key("other", "b@host:22"),
        ]);
        assert_eq!(kept, vec![key("emuterra.ssh", "a@host:22")]);
    }

    #[test]
    fn an_empty_index_probes_the_store() {
        // Without this, `emt secret list` on a machine without a store (and
        // that is also the default state: the index is not created before the
        // first write) would say "you have no stored passwords" — a fault the user
        // cannot resolve.
        #[derive(Debug)]
        struct NoStore;
        impl Keychain for NoStore {
            fn read(&self, _k: &SecretKey) -> Result<Option<Secret>, SecretError> {
                Ok(None)
            }
            fn write(&self, _k: &SecretKey, _s: &Secret) -> Result<(), SecretError> {
                Err(SecretError::Unavailable("no dbus".into()))
            }
            fn remove(&self, _k: &SecretKey) -> Result<(), SecretError> {
                Err(SecretError::Unavailable("no dbus".into()))
            }
            fn probe(&self) -> Result<(), SecretError> {
                Err(SecretError::Unavailable("no dbus".into()))
            }
            fn contains(&self, _k: &SecretKey) -> Result<bool, SecretError> {
                Ok(false)
            }
        }

        let d = tempfile::tempdir().unwrap();
        let s = KeyringStore::with_index("emuterra.ssh", d.path().join(INDEX_FILE_NAME), NoStore);
        assert!(
            !s.index_path().exists(),
            "the source of the problem: an empty store did not write the index at all"
        );
        match s.list() {
            Err(SecretError::Unavailable(m)) => assert!(!m.is_empty()),
            other => panic!("an empty index must report an unavailable store: {other:?}"),
        }
    }

    #[test]
    fn an_empty_index_on_an_available_store_returns_an_empty_list() {
        let d = tempfile::tempdir().unwrap();
        let s = KeyringStore::with_index("emuterra.ssh", d.path().join(INDEX_FILE_NAME), Empty);
        assert_eq!(s.list().unwrap(), Vec::new());
    }

    #[test]
    fn list_survives_an_index_it_cannot_rewrite() {
        // The cleanup of the index is best-effort: the keys that exist are still
        // seen, and the next call will try to clean up again.
        let d = tempfile::tempdir().unwrap();
        let (store, chain) = indexed_store(&d, "emuterra.ssh");
        store
            .set(&key("emuterra.ssh", "a@host:22"), &Secret::new("1"))
            .unwrap();
        store
            .set(&key("emuterra.ssh", "b@host:22"), &Secret::new("2"))
            .unwrap();

        // a directory on the path of the temporary file → every write fails
        std::fs::create_dir(temp_path(store.index_path())).unwrap();
        assert!(store
            .set(&key("emuterra.ssh", "c@host:22"), &Secret::new("3"))
            .is_err());

        chain.remove(&key("emuterra.ssh", "b@host:22")).unwrap();
        assert_eq!(
            store.list().unwrap(),
            vec![key("emuterra.ssh", "a@host:22")],
            "a fault at writing must not hide a key that exists"
        );
    }
}
