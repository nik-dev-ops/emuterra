//! The secret store from the outside in: the `Keychain` trait (the contract with
//! a backend) and its implementations — the real OS keychain (`OSKeychain`) and
//! the in-memory simulation (`MemoryKeychain`).
//!
//! The **production** modules are acyclic: `SecretKey`, `SecretError` and
//! `Secret` are in `secret.rs` (the shared words), the index file in
//! `keyring_index.rs`, `KeyringStore` in `keyring_store.rs` (it calls
//! `Keychain`), and this file imports nothing except `secret.rs`. The only
//! cycle in the crate is **test-only**: the test module in `keyring_index.rs`
//! imports `KeyringStore` so that it gets the reports about the index file
//! through a real store, so the edge
//! `keyring_index → keyring_store → keyring_index` exists only under
//! `cfg(test)` — in the production code it is impossible.

use crate::secret::{Secret, SecretError, SecretKey};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// One item of the secret store, addressed by [`SecretKey`].
///
/// The backends exist behind this trait for two reasons that do not separate:
///
/// 1. **Testability.** The logic of `KeyringStore` (the index, the self-healing)
///    has to be provable on a machine without D-Bus. Behind the trait it is
///    provable with a `MemoryKeychain`, on every platform.
/// 2. **The enumeration hole.** `keyring` 4.x does not know how to list the
///    items of the OS keychain — there is no `enumerate()`, and nothing that
///    would give all the keys in one call. That is why `KeyringStore` keeps its
///    own index file (`keyring_index.rs`).
///
/// `read` therefore watches for three outcomes: `Ok(Some(_))` (stored),
/// `Ok(None)` (nothing under that key) and `Err` (the store is simply not
/// available). `list()` in `SecretStore` is built on that difference — an
/// unavailable store is never reported as "you have no stored passwords".
pub trait Keychain: Send + Sync {
    fn read(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError>;
    fn write(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError>;
    fn remove(&self, key: &SecretKey) -> Result<(), SecretError>;

    /// Whether the store works at all — **without reading or writing a secret**.
    ///
    /// `list()` calls it when the index gives no candidate at all, which is also
    /// the default state of a user who never saved a password. Without this
    /// check, `emt secret list` on a machine without a store would say
    /// "you have no stored passwords" — a fault the user cannot resolve.
    ///
    /// The default value is `Ok(())`: a backend that does not know it is being
    /// asked reports that it is available, and a backend that knows
    /// (`OSKeychain`) forwards the real fault.
    fn probe(&self) -> Result<(), SecretError> {
        Ok(())
    }

    /// Whether the key exists in the store.
    ///
    /// Deliberately **not** `read(key).is_some()`: the cost per key differs from
    /// backend to backend, so it has to be visible at the place of the call
    /// (`list()`) and not hidden in the default implementation.
    fn contains(&self, key: &SecretKey) -> Result<bool, SecretError>;
}

/// The variants come from `keyring_core::Error` — the list is checked in the
/// source of the crate, not assumed.
///
/// `NoEntry` is the only case that means "there is no stored secret". The
/// variants that say the OS store **does not exist or is not available**
/// (`NoStorageAccess`, `NoDefaultStore`, `NotSupportedByStore`, `Ambiguous`)
/// fall into `Unavailable` — the UI then says "your system has no store" instead
/// of "you have no stored password", so the user looks for the key instead of
/// typing the password again.
///
/// Everything else goes into `Backend`, **including `PlatformFailure`**. For
/// `PlatformFailure` that is exactly right because this file **does not see**
/// the fault at the initialization of the store: `keyring::Entry::new` turns it
/// into `NoDefaultStore` (`keyring-4.2.0/src/v1.rs:48-50`), which is
/// `Unavailable` above. So it means here that the store **was initialized** and
/// that a concrete operation over it failed (e.g. the Secret Service daemon dies
/// after the start) — a backend fault, not a lack of a store. `Unavailable` on
/// such a machine would say "your system has no store", and the store is there.
///
/// That is why `probe()` does not use this map: it asks `store_status()`, which
/// returns the raw initialization fault (on Linux without a Secret Service
/// daemon `PlatformFailure(Zbus(ServiceUnknown))`), so there every fault means
/// exactly "there is no store". Proof: `the_probe_answers_the_real_store_exactly`
/// (`#[ignore]`, run with `--nocapture`).
fn map_keyring_error(e: &keyring::Error) -> SecretError {
    use keyring::Error as E;
    match e {
        E::NoEntry => SecretError::NotFound,
        E::NoStorageAccess(_) | E::NoDefaultStore | E::NotSupportedByStore(_) | E::Ambiguous(_) => {
            SecretError::Unavailable(e.to_string())
        }
        E::Invalid(_, _) => SecretError::Denied,
        _ => SecretError::Backend(e.to_string()),
    }
}

/// The mapping of the fault of the **initialization** of the store
/// (`store_status()`), for `probe()`.
///
/// Deliberately separate from `map_keyring_error`, and that is the substance:
/// the two maps give **different** answers to the same fault, because they come
/// from different situations. `store_status()` asks "whether the store is up at
/// all", so every fault from there means that the store is not there (or does not
/// work on this platform) — `Unavailable`, never `NotFound`. In contrast,
/// `read`/`write`/`remove` work on an already raised store, so there `NoEntry`
/// means "there is no stored password" and has to stay `NotFound`. Compressing
/// these two maps into one would mean that `list()` on a headless machine says
/// "you have no stored passwords" instead of "your system has no store" — a
/// fault the user cannot resolve by typing the input again.
///
/// It is written as a **pure function over `keyring::Error`**, not as a
/// `map_err` in the body of the method, so that the decision "no store or no
/// password" can be examined over **recorded** values (`NoEntry`,
/// `NoStorageAccess`, `NoDefaultStore`, `NotSupportedByStore`, `Ambiguous`,
/// `PlatformFailure(Zbus(ServiceUnknown))`, `Invalid`, …) on a machine that has
/// **no** Secret Service daemon — that is, everywhere. While it was in the body
/// of the method, the proof could be obtained only where the store works (the
/// test `the_probe_answers_the_real_store_exactly` is `#[ignore]` for that
/// reason), so exactly that decision — the only one the UI reads — was without
/// proof on every other machine.
fn map_probe_error(e: &keyring::Error) -> SecretError {
    SecretError::Unavailable(e.to_string())
}

/// The OS store: Windows Credential Manager, macOS Keychain, Secret Service
/// (Linux). If it is not available, every operation returns `Unavailable` —
/// never an empty string that would be taken for "no password".
#[derive(Debug, Clone, Copy, Default)]
pub struct OSKeychain;

impl OSKeychain {
    pub fn new() -> Self {
        Self
    }

    fn entry(key: &SecretKey) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(&key.service, &key.user).map_err(|e| map_keyring_error(&e))
    }
}

impl Keychain for OSKeychain {
    fn read(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(p) => Ok(Some(Secret::new(p))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_keyring_error(&e)),
        }
    }

    fn write(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(secret.expose())
            .map_err(|e| map_keyring_error(&e))
    }

    fn remove(&self, key: &SecretKey) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_keyring_error(&e)),
        }
    }

    /// `keyring::Entry::store_status()` is a `LazyLock` — the initialization of
    /// the store happens **once** per process, so the check is as cheap as the
    /// call to `Entry::new` that has already run. Without this, `list()` on an
    /// empty index would silently return an empty list also on a machine that has
    /// no store at all.
    ///
    /// Every fault from here means that the store is **not there** — neither a
    /// write nor a read happened, so there is no `NoEntry` either, and there are
    /// none of our operations that would not do it. That is why it is always
    /// `Unavailable`, never `Backend`: the user has to hear "your system has no
    /// store", not "fault in the backend". Proven on a machine without Secret
    /// Service (`--ignored`): `PlatformFailure(Zbus(org.freedesktop.DBus.Error.ServiceUnknown))`.
    ///
    /// The mapping is in `map_probe_error`, not here, so that the property can
    /// be examined over recorded `keyring::Error` values without a Secret Service
    /// daemon (`the_probe_never_says_there_is_no_stored_password`).
    fn probe(&self) -> Result<(), SecretError> {
        match keyring::Entry::store_status() {
            Ok(()) => Ok(()),
            // `store_status()` returns a `&'static Result<()>`, so `e` is
            // already a reference — an extra `&` here would call the same thing.
            Err(e) => Err(map_probe_error(e)),
        }
    }

    /// It has to **decrypt**: a `keyring` 4.x `Entry` (v1.rs) has neither "does
    /// it exist" nor enumeration, so the only honest answer is `read().is_some()`.
    /// The cost is visible at the place of the call (`KeyringStore::list`), not in
    /// the default implementation — that is why this is a separate method and not
    /// `read().is_some()` in `list()`.
    fn contains(&self, key: &SecretKey) -> Result<bool, SecretError> {
        self.read(key).map(|o| o.is_some())
    }
}

/// A simulated keychain: one `Arc<Mutex<BTreeMap>>` shared only when that is
/// **explicitly** asked for (`chain.clone()`).
///
/// Empty after `new()`, so a test that says "start from an empty keychain" does
/// not inherit the state that another test left on the same thread. The sharing
/// is explicit because an OS keychain **is** one per user, not per object: two
/// stores in the same process see the same password, and a key deleted by another
/// tool disappears for both. That is also the way the self-healing is proven
/// ("another tool" = another handle to the same keychain), so the tests get such
/// a handle with `clone()`.
#[derive(Debug, Clone, Default)]
pub struct MemoryKeychain(Arc<Mutex<KeychainMap>>);

/// The content of the simulated keychain: (service, `user` identifier) → secret.
type KeychainMap = BTreeMap<(String, String), Secret>;

impl MemoryKeychain {
    /// A new, **empty** simulated keychain. The isolation is the default; the
    /// sharing is asked for explicitly: `chain.clone()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Repairs the store after a panic that left the lock poisoned — and returns
    /// the content untouched.
    ///
    /// Why the recovery is safe here and not elsewhere: a `Mutex` is poisoned
    /// when a panicking thread does it **while holding** the mutex, so every
    /// `MutexGuard` in this type releases the map the way it found it. Under the
    /// lock only **map** operations run (`get`, `insert`, `remove`,
    /// `contains_key`) and the making of a `Secret` — no user code, no user
    /// `panic!`, no `Drop` that can panic. That is why there is no state that has
    /// to be "repaired": `clear_poison` only restores the locking, and that is
    /// **all** it does.
    ///
    /// Why this is not part of `map()`: the recovery silently changes the
    /// behaviour of the fault that `map()` has just reported, and the caller who
    /// sees `Backend("…poisoned…")` has to decide for itself whether to continue
    /// with the same store (`clear_poison`) or to make a new one
    /// (`MemoryKeychain::new()`). The message that `map()` returns names both
    /// procedures, so the decision stays with the caller.
    ///
    /// No production code calls it — `MemoryKeychain` is a simulation; but a
    /// message that offers a remedy that does not exist is a message without
    /// content, so the remedy has to be really available to the caller (proof:
    /// the test
    /// `the_remedy_offered_in_the_message_really_puts_the_keychain_back_to_work_without_a_loss`).
    pub fn clear_poison(&self) {
        self.0.clear_poison();
    }

    /// Locks the map, or a fault **with a procedure**.
    ///
    /// The message carries three things: what happened (another thread panicked
    /// while it held the lock), why that does not pass by itself (the `Mutex`
    /// stays poisoned, so every later operation fails the same way) and what the
    /// caller can do (`clear_poison` for the same store, or a new `MemoryKeychain`
    /// if the content is no longer important to it).
    ///
    /// `Backend`, not `Unavailable`: the store **exists** and works — this is not
    /// a machine without a store, so the user has no need to install a daemon or
    /// to change a platform. It is not `NotFound` either: "no password" would
    /// claim that the secret is not there, and it is there and readable after the
    /// recovery.
    fn map(&self) -> Result<MutexGuard<'_, KeychainMap>, SecretError> {
        self.0.lock().map_err(|_| {
            SecretError::Backend(
                "a thread panicked while holding this in-memory keychain's lock, so the \
                 lock stays poisoned and every later operation fails the same way: call \
                 `MemoryKeychain::clear_poison` to keep using this store (its contents \
                 are intact), or drop it and create a new `MemoryKeychain` — nothing \
                 on disk is affected, this store keeps secrets in memory only"
                    .into(),
            )
        })
    }
}

impl Keychain for MemoryKeychain {
    fn read(&self, key: &SecretKey) -> Result<Option<Secret>, SecretError> {
        Ok(self
            .map()?
            .get(&(key.service.clone(), key.user.clone()))
            .map(|s| Secret::new(s.expose())))
    }

    fn write(&self, key: &SecretKey, secret: &Secret) -> Result<(), SecretError> {
        self.map()?.insert(
            (key.service.clone(), key.user.clone()),
            Secret::new(secret.expose()),
        );
        Ok(())
    }

    fn remove(&self, key: &SecretKey) -> Result<(), SecretError> {
        self.map()?.remove(&(key.service.clone(), key.user.clone()));
        Ok(())
    }

    /// A lookup in the map — it **decrypts** nothing, unlike the OS backend.
    fn contains(&self, key: &SecretKey) -> Result<bool, SecretError> {
        Ok(self
            .map()?
            .contains_key(&(key.service.clone(), key.user.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    fn key(user: &str) -> SecretKey {
        SecretKey::ssh("h", 22, user)
    }

    /// A backend without any items, to try out the default implementation.
    #[derive(Debug)]
    struct Nothing;

    impl Keychain for Nothing {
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

    #[test]
    fn the_default_probe_reports_no_fault() {
        // A backend that does not know it is being asked reports availability; a
        // backend that knows (`OSKeychain`) forwards the real fault from
        // `store_status()`.
        assert_eq!(Nothing.probe(), Ok(()));
        assert!(!Nothing.contains(&key("root")).unwrap());
    }

    #[test]
    fn memory_keychain_roundtrip() {
        let chain = MemoryKeychain::new();
        let k = key("root");
        assert_eq!(chain.read(&k).unwrap(), None);
        chain.write(&k, &Secret::new("secret")).unwrap();
        assert_eq!(
            chain.read(&k).unwrap().map(|s| s.expose().to_string()),
            Some("secret".into())
        );
        chain.remove(&k).unwrap();
        assert_eq!(chain.read(&k).unwrap(), None);
    }

    #[test]
    fn a_new_keychain_does_not_see_the_state_of_another() {
        // The isolation is the default: two `new()` are two separate keychains,
        // so a test that says "empty" really has empty.
        let store_side = MemoryKeychain::new();
        let other = MemoryKeychain::new();
        let k = key("root");
        store_side.write(&k, &Secret::new("secret")).unwrap();

        assert!(
            other.read(&k).unwrap().is_none(),
            "without a `clone()` there is no sharing — otherwise the tests on the \
             same thread leak state"
        );
    }

    #[test]
    fn clone_shares_one_keychain() {
        // `clone()` is explicit sharing: an OS keychain is one per user, so two
        // handles see the same secret, and a deletion from one is seen by the
        // other too.
        let store_side = MemoryKeychain::new();
        let other_tool = store_side.clone();
        let k = key("root");
        store_side.write(&k, &Secret::new("secret")).unwrap();

        assert!(
            other_tool.read(&k).unwrap().is_some(),
            "two handles see the same keychain, like two processes on the same machine"
        );
        other_tool.remove(&k).unwrap();
        assert!(
            store_side.read(&k).unwrap().is_none(),
            "a deletion outside the application has to be visible to it too"
        );
    }

    #[test]
    fn another_thread_sees_the_same_keychain() {
        // `Send + Sync` on `KeyringStore` makes no sense if `get()` depends on
        // which thread called. With `Arc` that is no longer true: one keychain is
        // one keychain, whoever touched it.
        let mine = MemoryKeychain::new();
        mine.write(&key("root"), &Secret::new("secret")).unwrap();

        let handle = mine.clone();
        let their_view = std::thread::spawn(move || handle.read(&key("root")).unwrap().is_some())
            .join()
            .unwrap();

        assert!(their_view, "another thread must see the same keychain");
        assert!(
            mine.contains(&key("root")).unwrap(),
            "and after a read from another thread, the key is still in place"
        );
    }

    /// Proof that `probe()` **does not invent** availability and that it builds it
    /// exactly: the result has to correspond to `keyring::Entry::store_status()`
    /// in **both** directions — the store exists → `Ok(())`, the store does not
    /// exist → `Unavailable`, nothing else.
    ///
    /// The old shape (`mine.is_ok() == keyring_status.is_ok()`) could not fail:
    /// `probe()` is a total function of `store_status()`, so the comparison was a
    /// tautology — the `Unavailable` branch was right precisely because the `Ok`
    /// branch cannot happen. Here both branches are strict: `Ok(())` exactly and
    /// `Unavailable` exactly, not "everything is just a fault".
    ///
    /// The result depends on the machine (whether it has a Secret Service
    /// daemon), so the test is `#[ignore]`; the line for the proof goes through
    /// `--nocapture`.
    #[test]
    #[ignore = "touches the real OS keychain (on some platforms it asks for approval)"]
    fn the_probe_answers_the_real_store_exactly() {
        let mine = OSKeychain::new().probe();
        let keyring_status = keyring::Entry::store_status();
        eprintln!("OS keychain probe: {mine:?} (keyring: {keyring_status:?})");

        match (keyring_status, &mine) {
            (Ok(()), Ok(())) => {}
            (Ok(()), other) => panic!(
                "the store exists, and `probe` returned a fault: {other:?} — `list()` \
                 would report a failure on a system where the store works"
            ),
            (Err(_), Err(SecretError::Unavailable(m))) => assert!(
                !m.is_empty(),
                "the message must say what is not available, not only that it is: {m}"
            ),
            (Err(e), other) => panic!(
                "the store is not available ({e}), and `probe` returned: {other:?} — \
                 the UI then says \"there are no stored passwords\" instead of \
                 \"your system has no store\""
            ),
        }
    }

    // --- the **real** OS store (Windows Credential Manager) --------------------
    //
    // That is why the write and the delete are **two** tests: the entry has to
    // exist between them, for the evidence to be taken of a state the machine is
    // really in.
    //
    // The target name carries `emuterra.acceptance` and never a person's own
    // service, so the entry cannot collide with a real stored password, and
    // the delete at the end of the second test leaves nothing behind.
    const ACCEPTANCE_SERVICE: &str = "emuterra.acceptance";
    const ACCEPTANCE_USER: &str = "desktop-acceptance-1";
    const ACCEPTANCE_VALUE: &str = "acceptance-value-2026-11-12";

    fn acceptance_key() -> SecretKey {
        SecretKey {
            service: ACCEPTANCE_SERVICE.to_string(),
            user: ACCEPTANCE_USER.to_string(),
        }
    }

    /// The **write** half: the entry is put into the machine's own store, and
    /// the store's own answer is that it is there.
    ///
    /// `#[ignore]` because it touches the real OS keychain — on some platforms
    /// it asks for approval, and it leaves an entry behind for the second test
    /// to delete.
    #[test]
    #[ignore = "touches the real OS keychain (Windows Credential Manager)"]
    fn the_real_store_holds_the_test_only_entry_it_wrote() {
        let mine = OSKeychain::new();
        mine.probe().expect("the OS store must be available");
        let key = acceptance_key();
        mine.write(&key, &Secret::new(ACCEPTANCE_VALUE))
            .expect("the write into the OS store must succeed");
        eprintln!(
            "ACCEPTANCE: wrote the credential target '{}' (user '{}')",
            key.service, key.user
        );
        assert!(
            mine.contains(&key).expect("contains"),
            "the entry the store was asked to write must be there"
        );
    }

    /// The **read and delete** half: the value comes back out of the machine's
    /// own store, and the entry is gone afterwards.
    #[test]
    #[ignore = "touches the real OS keychain (Windows Credential Manager)"]
    fn the_real_store_reads_and_deletes_the_test_only_entry() {
        let mine = OSKeychain::new();
        let key = acceptance_key();
        let read = mine
            .read(&key)
            .expect("the read out of the OS store must not fault")
            .expect("the entry the first test wrote must be there");
        assert_eq!(read.expose(), ACCEPTANCE_VALUE);
        eprintln!(
            "ACCEPTANCE: read the credential target '{}' back",
            key.service
        );
        mine.remove(&key)
            .expect("the delete from the OS store must succeed");
        assert!(
            !mine.contains(&key).expect("contains"),
            "the entry must be gone from the machine's own store"
        );
        eprintln!(
            "ACCEPTANCE: deleted the credential target '{}'",
            key.service
        );
    }

    // --- the poisoned lock of the simulated keychain (S2-2) ---------------------
    //
    // "simulated keychain mutex poisoned" was a message without a procedure: it
    // names the mechanism, not the consequence, and it tells the caller nothing
    // that it could act on.
    //
    // The state is created **deliberately**, it is not waited for: a `Mutex`
    // becomes poisoned only when a thread panics **while holding it**, so here
    // a second thread is made to do exactly that. A test without this could not
    // prove even that the message is wrong — everything else works, so the
    // `Mutex` is healthy and no branch runs.

    /// A simulated keychain with a stored secret whose lock will soon become
    /// poisoned.
    ///
    /// The state is created **deliberately**, it is not waited for: a `Mutex`
    /// becomes poisoned only when a thread panics **while holding it**, so here a
    /// second thread does exactly that. Without this the message cannot be proven
    /// either — everything else works, the `Mutex` is healthy and the branch for
    /// the poisoned lock does not run.
    ///
    /// The secret is written **before** the panic so that it can be checked that
    /// the recovery does not lose the content (which is the claim that
    /// `clear_poison` has to carry).
    fn chain_with_a_poisoned_lock() -> MemoryKeychain {
        let chain = MemoryKeychain::new();
        chain
            .write(&key("root"), &Secret::new("secret-before-the-panic"))
            .expect("the source of the problem: the write before the panic");

        let holder = Arc::clone(&chain.0);
        let thread = std::thread::spawn(move || {
            let _hold = holder
                .lock()
                .expect("the lock is held by a thread that does not panic");
            panic!("a deliberate panic while holding the lock of the simulated keychain");
        });
        assert!(
            thread.join().is_err(),
            "the source of the problem: the thread that holds the lock did not panic, \
             so the lock is not poisoned"
        );
        chain
    }

    #[test]
    fn a_poisoned_lock_says_what_happened_and_how_to_recover() {
        let chain = chain_with_a_poisoned_lock();
        let k = key("root");

        // Every operation has to report the same thing — not `read` while `write`
        // silently succeeded: the `Mutex` is poisoned for all of them.
        let errors = [
            ("read", chain.read(&k).map(|_| ())),
            ("write", chain.write(&k, &Secret::new("secret"))),
            ("remove", chain.remove(&k)),
            ("contains", chain.contains(&k).map(|_| ())),
        ];
        for (name, outcome) in errors {
            let e = outcome.expect_err(&format!(
                "the source of the problem: `{name}` reported no fault"
            ));
            let msg = e.to_string();
            let lowercase = msg.to_lowercase();

            assert!(
                matches!(e, SecretError::Backend(_)),
                "`{name}` over a poisoned lock is a backend fault, not \"no password\" \
                 and not \"no store\": {msg}"
            );
            // What happened: another thread panicked while it held the lock.
            assert!(
                lowercase.contains("panic") || lowercase.contains("poison"),
                "the message must say **what happened**, not only name the mechanism \
                 (`Mutex`): {msg}"
            );
            // What to do: a remedy the caller really has at hand.
            assert!(
                msg.contains("clear_poison"),
                "the message must name the procedure that recovers the lock — without \
                 it the user has nothing to do: {msg}"
            );
        }

        // And the second handle to the same keychain: it is the **Mutex** that is
        // poisoned, not one object (the sharing is by `clone()`, as always for
        // this type).
        let e = chain
            .clone()
            .read(&k)
            .expect_err("the source of the problem: the second handle reported no fault");
        assert!(
            e.to_string().contains("clear_poison"),
            "the same message for the second handle to the same keychain: {e}"
        );
    }

    #[test]
    fn the_remedy_offered_in_the_message_really_puts_the_keychain_back_to_work_without_a_loss() {
        // A message that says "call `clear_poison`" has to be checkable: a
        // remedy that does not work is worse than a message that offers no
        // remedy. **Both** halves of that claim are checked: that the remedy
        // exists and that the keychain works after it — and that the content is
        // **untouched**, because that is exactly what is claimed in the
        // documentation of the method, and a claim without a checkable example is
        // a proof of nothing.
        let chain = chain_with_a_poisoned_lock();
        let k = key("root");

        chain.clear_poison();

        assert_eq!(
            chain.read(&k).unwrap().map(|s| s.expose().to_string()),
            Some("secret-before-the-panic".into()),
            "after `clear_poison` the keychain has to work as before the panic, and \
             the content has to stay the same — that is why the recovery is safe \
             here, and not \"lose everything and start over\""
        );
        chain
            .write(&key("another"), &Secret::new("after-the-remedy"))
            .unwrap();
        assert_eq!(
            chain
                .read(&key("another"))
                .unwrap()
                .map(|s| s.expose().to_string()),
            Some("after-the-remedy".into()),
            "after the recovery the keychain has to accept new writes too, not only \
             read the old ones"
        );
    }

    #[test]
    fn contains_answers_without_reading_the_value() {
        let chain = MemoryKeychain::new();
        let k = key("root");
        assert!(!chain.contains(&k).unwrap(), "no key before the write");

        chain.write(&k, &Secret::new("secret")).unwrap();
        assert!(chain.contains(&k).unwrap());
        assert!(
            !chain.contains(&key("another")).unwrap(),
            "the key of another user does not exist in this keychain"
        );
    }

    // --- M21: the decision "no store" or "no stored password" ------------------
    //
    // These faults could previously not be examined anywhere except on a machine
    // that has a Secret Service daemon: `probe()` turned a `keyring::Error` into
    // a `SecretError` **on the way**, in the body of the method, so the only
    // proof was a test `#[ignore]`d depending on the machine. Now the mapping is
    // a pure function, so it is exercised over a real `keyring::Error` value —
    // including the ones this crate has already seen on this Linux.
    //
    // Zbus is **not** a dependency of this crate, so a real `zbus::Error` cannot
    // be made in a test. That is why the **recorded** `Display` is repeated here —
    // the very one that `store_status()` returns on Linux without a Secret Service
    // daemon (`the_probe_answers_the_real_store_exactly`, `--ignored
    // --nocapture`):
    //
    /// ```text
    /// Platform failure: zbus error: org.freedesktop.DBus.Error.ServiceUnknown:
    /// The name org.freedesktop.secrets was not provided by any .service files
    /// ```
    //
    // The variant that is tested is the real `keyring::Error::PlatformFailure`,
    // and not a replacement of the message: the mapping looks at **the variant
    /// only**, never at the inner fault, so the text here is the proof that the
    // message survives to the user.
    #[derive(Debug)]
    struct RecordedPlatformError(&'static str);

    impl fmt::Display for RecordedPlatformError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for RecordedPlatformError {}

    /// A real `zbus` fault, the way `store_status()` returned it on this machine.
    const ZBUS_SERVICE_UNKNOWN: &str = "zbus error: org.freedesktop.DBus.Error.ServiceUnknown: \
         The name org.freedesktop.secrets was not provided by any .service files";

    /// The inner fault for `NoStorageAccess`. It is not recorded on this machine
    /// — here the variant does not arise because there is no Secret Service
    /// daemon — so the text is described by the **purpose** of the variant ("the
    /// store is locked"), and not transcribed from a real output. The mapping
    /// does not look at the inner fault, so this proves nothing except that the
    /// message survives to the user; that is why the difference from the recorded
    /// value `ZBUS_SERVICE_UNKNOWN` is explicit.
    const LOCKED_STORE: &str = "org.freedesktop.secrets was locked";

    /// All the `keyring::Error` variants that exist in `keyring-core` 1.0.1
    /// (`~/.cargo/registry/src/*/keyring-core-1.0.1/src/error.rs`), in the form in
    /// which `keyring` 4.2.0 presents them (`keyring::Error` is a re-export of
    /// `keyring_core::Error`, `keyring-4.2.0/src/v1.rs:27`).
    ///
    /// The list is **complete** for today's enum, so no branch of the mapping is
    /// untested. The enum is `#[non_exhaustive]`, so a new variant in a future
    /// version of `keyring` falls into the `_` branch of `map_keyring_error` —
    /// that is deliberate: an unknown fault goes into `Backend`, never into
    /// `NotFound`.
    ///
    /// `Ambiguous` carries a `Vec<Entry>`, and an `Entry` (`keyring-core`
    /// `api.rs`, `pub struct Entry { inner: Arc<Credential> }`) has a private
    /// field and cannot be composed outside the crate; `Entry::new` on a machine
    /// without a store returns `NoDefaultStore`. That is why the vector is empty —
    /// the mapping does not look at its content, so the `Ambiguous` branch is not
    /// covered any more weakly because of it.
    fn recorded_errors() -> Vec<(&'static str, keyring::Error)> {
        vec![
            ("NoEntry", keyring::Error::NoEntry),
            (
                "NoStorageAccess",
                keyring::Error::NoStorageAccess(Box::new(RecordedPlatformError(LOCKED_STORE))),
            ),
            ("NoDefaultStore", keyring::Error::NoDefaultStore),
            (
                "NotSupportedByStore",
                keyring::Error::NotSupportedByStore("store has no delete".into()),
            ),
            ("Ambiguous", keyring::Error::Ambiguous(Vec::new())),
            (
                "PlatformFailure(Zbus(ServiceUnknown))",
                keyring::Error::PlatformFailure(Box::new(RecordedPlatformError(
                    ZBUS_SERVICE_UNKNOWN,
                ))),
            ),
            (
                "Invalid",
                keyring::Error::Invalid("username".into(), "is empty".into()),
            ),
            (
                "BadEncoding",
                keyring::Error::BadEncoding(vec![0xff, 0xfe, 0xfd]),
            ),
            (
                "BadDataFormat",
                keyring::Error::BadDataFormat(
                    vec![0xde, 0xad],
                    Box::new(RecordedPlatformError("bad tag")),
                ),
            ),
            (
                "BadStoreFormat",
                keyring::Error::BadStoreFormat("no header".into()),
            ),
            ("TooLong", keyring::Error::TooLong("username".into(), 64)),
        ]
    }

    #[test]
    fn the_probe_turns_every_error_into_unavailable_with_a_reason() {
        // `probe()` asks `store_status()`, and that is the **initialization**:
        // every fault from there means the store is not usable. The message has
        // to keep carrying the reason (the text of `keyring`), because without a
        // reason the user does not know whether to install a daemon, unlock the
        // store or change a platform.
        for (name, e) in recorded_errors() {
            match map_probe_error(&e) {
                SecretError::Unavailable(m) => assert!(
                    !m.is_empty() && m == e.to_string(),
                    "`{name}` has to give `Unavailable` with a reason, not an empty \
                     message: {m:?}"
                ),
                other => panic!("`{name}` has to give `Unavailable`, and gave: {other:?}"),
            }
        }
    }

    #[test]
    fn the_probe_never_says_there_is_no_stored_password() {
        // The most expensive fault of this code: `list()` on an empty index calls
        // `probe()`, and the UI shows a `NotFound` from `probe()` as "you have no
        // stored passwords" — the user types the password again on a machine where
        // the store does not exist at all. This is an invariant, not a description
        // of the current state: it also holds for `NoEntry`, which cannot come out
        // of `store_status()`.
        for (name, e) in recorded_errors() {
            assert!(
                !matches!(map_probe_error(&e), SecretError::NotFound),
                "`{name}` is from `store_status()` — it must never become \"there is \
                 no stored password\""
            );
        }
    }

    #[test]
    fn the_probe_does_not_hide_the_difference_between_a_backend_fault_and_a_refused_access() {
        // Two boundaries that `probe()` must not cross: `Denied` would claim that
        // the user (or the OS) refused, and `Backend` that something broke in the
        // backend — for the initialization of the store neither of them holds,
        // because the user was not asked anything to refuse.
        for (name, e) in recorded_errors() {
            let error = map_probe_error(&e);
            assert!(
                !matches!(error, SecretError::Denied | SecretError::Backend(_)),
                "`{name}` from `store_status()` is \"there is no store\", not a refusal \
                 and not a fault: {error:?}"
            );
        }
    }

    /// The predicate "the mapping gives this `SecretError`" for the table below.
    /// The name exists so that the type is readable: the table carries the
    /// decision ("which fault → which message to the user") and the type by itself
    /// (`Vec<(&str, fn(&SecretError) -> bool)>`) does not show that decision.
    type Predicate = fn(&SecretError) -> bool;

    #[test]
    fn the_operational_map_separates_an_empty_store_from_an_unavailable_one() {
        // Unlike `probe()`, here `NotFound` is the correct answer to `NoEntry` —
        // the store works, there is just no item under that key. Everything else
        // is either "there is no store" (`Unavailable`), a refusal (`Denied`) or a
        // backend fault (`Backend`), and that division is the decision the UI
        // reads.
        let expected: Vec<(&str, Predicate)> = vec![
            ("NoEntry", |m| matches!(m, SecretError::NotFound)),
            ("NoStorageAccess", |m| {
                matches!(m, SecretError::Unavailable(_))
            }),
            ("NoDefaultStore", |m| {
                matches!(m, SecretError::Unavailable(_))
            }),
            ("NotSupportedByStore", |m| {
                matches!(m, SecretError::Unavailable(_))
            }),
            ("Ambiguous", |m| matches!(m, SecretError::Unavailable(_))),
            // `PlatformFailure` deliberately does **not** go into `Unavailable`:
            // `Entry::new` turns it into `NoDefaultStore`
            // (`keyring-4.2.0/src/v1.rs:48-50`), which is `Unavailable` above, so
            // here the store surely exists — a concrete operation over it failed
            // (the daemon dies after the start).
            ("PlatformFailure(Zbus(ServiceUnknown))", |m| {
                matches!(m, SecretError::Backend(_))
            }),
            ("Invalid", |m| matches!(m, SecretError::Denied)),
            ("BadEncoding", |m| matches!(m, SecretError::Backend(_))),
            ("BadDataFormat", |m| matches!(m, SecretError::Backend(_))),
            ("BadStoreFormat", |m| matches!(m, SecretError::Backend(_))),
            ("TooLong", |m| matches!(m, SecretError::Backend(_))),
        ];
        let actual = recorded_errors();
        assert_eq!(
            actual.len(),
            expected.len(),
            "the list of expected branches has to cover every variant that is tested \
             — otherwise one is silently left out"
        );
        for ((name, e), (expected_name, predicate)) in actual.iter().zip(&expected) {
            assert_eq!(
                *name, *expected_name,
                "the order of the table has to follow `recorded_errors()`, otherwise \
                 the wrong branch is tested"
            );
            let m = map_keyring_error(e);
            assert!(
                predicate(&m),
                "`{name}` should be mapped into its own branch, and we got: {m:?}"
            );
            if let SecretError::Unavailable(message) | SecretError::Backend(message) = &m {
                assert!(
                    !message.is_empty(),
                    "`{name}` without a message leaves the UI without a reason: {message:?}"
                );
            }
        }
    }

    #[test]
    fn the_two_maps_must_not_overlap() {
        // `NoEntry` is the only fault that the two maps treat differently, and
        // precisely on it rests "there is no stored password" as opposed to "there
        // is no store". If `probe()` started to call `map_keyring_error`, this
        // difference would disappear silently — and `list()` would report an empty
        // list on a headless machine.
        let e = keyring::Error::NoEntry;
        assert!(
            !matches!(map_probe_error(&e), SecretError::NotFound),
            "`probe()` must not report `NoEntry` as \"there is no stored password\""
        );
        assert_eq!(
            map_keyring_error(&e),
            SecretError::NotFound,
            "the source of the problem: the operational map has to keep turning \
             `NoEntry` into `NotFound`"
        );
        assert_ne!(
            map_probe_error(&e),
            map_keyring_error(&e),
            "`probe()` and the operational map must not overlap on `NoEntry`"
        );
    }
}
