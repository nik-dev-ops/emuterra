//! The vault locks itself after an idle period and on request.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use emuterra_secrets::backend::{Ask, UnlockAnswer};
use emuterra_secrets::{Secret, SecretKey, SecretStore, VaultStore, VaultUnlocker};

struct Fixed;

impl VaultUnlocker for Fixed {
    fn ask(&self, _p: &Path, _w: Ask, _e: Option<&str>) -> Result<UnlockAnswer, String> {
        Ok(UnlockAnswer {
            master: Secret::new("correct horse".to_string()),
            repeat: Some(Secret::new("correct horse".to_string())),
        })
    }
}

fn open_store(dir: &Path) -> VaultStore {
    let store = VaultStore::new(
        dir.join("v.dat"),
        emuterra_secrets::SERVICE_SSH,
        Arc::new(Fixed),
    );
    store.prepare().expect("created");
    store
}

#[test]
fn an_unused_vault_locks_itself() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_store(dir.path());
    store.set_idle_lock_seconds(Some(1));
    assert!(store.is_open());
    std::thread::sleep(Duration::from_millis(2200));
    assert!(!store.is_open(), "the idle vault must be locked");
    let key = SecretKey::ssh("192.0.2.9", 22, "u");
    assert!(store.get(&key).is_err(), "a locked vault answers 'locked'");
}

#[test]
fn zero_means_never_and_lock_works_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_store(dir.path());
    store.set_idle_lock_seconds(Some(0));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(store.is_open());
    store.lock();
    assert!(!store.is_open());
}
