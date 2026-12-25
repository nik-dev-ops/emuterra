//! The host panel and a **locked vault**.
//!
//! ## What this file is for
//!
//! Three claims about a person whose store is the encrypted vault:
//!
//! * the panel **says** the vault is locked — it does not say "no saved
//!   password" and leave the person to guess;
//! * the panel offers the **way out** — the master password — and the
//!   question is asked on a **worker**, so the window's event loop is free to
//!   draw the question and take the answer;
//! * a refused question leaves the store locked and the panel saying so.
//!
//! The store is a real [`emuterra_secrets::VaultStore`] over a file in a
//! temporary directory, and the unlocker is a script — no real password is
//! typed anywhere, and the file is gone with the directory.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use emuterra_secrets::{
    Ask, Secret, SecretError, SecretKey, SecretStore, UnlockAnswer, VaultStore, VaultUnlocker,
};
use emuterra_ui::host_details_dialog::{HostPanel, HostSource, TestClock};
use emuterra_ui::vault_unlock::VaultUnlockWorker;

/// The host the fixture is about.
const ALIAS: &str = "web-1";
const HOST: &str = "192.0.2.10";
const USER: &str = "deploy";
const PORT: u16 = 2222;

/// The master password of the fixture's vault.
const MASTER: &str = "the-master-password";

/// A directory the test owns, with an ssh config in it.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The vault's file.
    fn vault(&self) -> PathBuf {
        self.path("vault.dat")
    }

    /// Writes the ssh config and returns its path.
    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            format!("Host {ALIAS}\n  HostName {HOST}\n  User {USER}\n  Port {PORT}\n"),
        )
        .expect("the config is written");
        path
    }
}

/// An unlocker that answers the script's master password — or refuses.
struct ScriptedUnlocker {
    /// The password the vault was opened with.
    master: &'static str,
    /// Whether the question is answered at all.
    answers: bool,
}

impl ScriptedUnlocker {
    fn answering(master: &'static str) -> Arc<Self> {
        Arc::new(Self {
            master,
            answers: true,
        })
    }

    fn refusing() -> Arc<Self> {
        Arc::new(Self {
            master: MASTER,
            answers: false,
        })
    }
}

impl VaultUnlocker for ScriptedUnlocker {
    fn ask(
        &self,
        _path: &Path,
        what: Ask,
        _last_error: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        if !self.answers {
            return Err("the question was not answered".to_string());
        }
        Ok(UnlockAnswer {
            master: Secret::new(self.master.to_string()),
            repeat: match what {
                Ask::Create => Some(Secret::new(self.master.to_string())),
                Ask::Unlock => None,
            },
        })
    }
}

/// The source the panel reads from, with the store the test hands in.
fn source(fixture: &Fixture, store: Arc<dyn SecretStore>) -> HostSource {
    HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store,
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(TestClock::new()),
    }
}

/// The panel's rows as text.
fn lines(panel: &HostPanel) -> Vec<String> {
    panel.modal().rows.iter().map(|row| row.text()).collect()
}

/// The panel's **button** keys.
fn button_keys(panel: &HostPanel) -> Vec<String> {
    panel
        .action_buttons()
        .into_iter()
        .map(|button| button.key)
        .collect()
}

/// A vault with a password in it, and the file it lives in.
fn a_vault_with_a_password(fixture: &Fixture) -> PathBuf {
    let store = VaultStore::new(
        fixture.vault(),
        "emuterra",
        ScriptedUnlocker::answering(MASTER),
    );
    store.prepare().expect("the vault is created and opened");
    store
        .set(
            &SecretKey::ssh(HOST, PORT, USER),
            &Secret::new("the-password".to_string()),
        )
        .expect("the password is stored");
    fixture.vault()
}

#[test]
fn a_locked_vault_is_said_so_and_the_unlock_is_offered() {
    let fixture = Fixture::new();
    let store: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
        fixture.vault(),
        "emuterra",
        ScriptedUnlocker::answering(MASTER),
    ));
    let panel =
        HostPanel::open(ALIAS, &source(&fixture, store)).expect("the host is in the config");

    // The panel **says** the vault is locked — it does not say "no saved
    // password" and leave the person to guess.
    let text = lines(&panel).join("\n");
    assert!(text.contains("The vault is locked"), "{text}");
    assert!(!text.contains("no saved password"), "{text}");

    // And the way out is offered.
    assert!(
        panel.is_store_locked(),
        "the panel knows the store is locked"
    );
    let keys = button_keys(&panel);
    assert!(keys.contains(&"unlock".to_string()), "{keys:?}");
    assert!(!keys.contains(&"change".to_string()), "{keys:?}");
}

#[test]
fn the_unlock_asks_on_a_worker_and_the_store_answers_afterwards() {
    let fixture = Fixture::new();
    let vault = a_vault_with_a_password(&fixture);
    // A **fresh** store over the same file: the vault is on disk, and this
    // store has not opened it — so it is locked.
    let store: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
        vault,
        "emuterra",
        ScriptedUnlocker::answering(MASTER),
    ));
    assert!(
        store.get(&SecretKey::ssh(HOST, PORT, USER)).is_err(),
        "the fresh store cannot answer before it is unlocked"
    );

    let mut worker = VaultUnlockWorker::start(ALIAS, Arc::clone(&store));
    // The **answer** arrives on the channel — the worker never blocks the
    // caller, and the window drains it every frame.
    let mut outcome = None;
    for _ in 0..200 {
        if let Some(answer) = worker.drain() {
            outcome = Some(answer);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(outcome.is_some(), "the worker answered");
    outcome
        .expect("the outcome is there")
        .expect("the vault was unlocked");

    // And the store answers now: the password is where it was.
    let saved = store
        .get(&SecretKey::ssh(HOST, PORT, USER))
        .expect("the store answers")
        .expect("the password is there");
    assert_eq!(saved.expose(), "the-password");
}

#[test]
fn a_refused_question_leaves_the_store_locked() {
    let fixture = Fixture::new();
    let vault = a_vault_with_a_password(&fixture);
    // The unlocker **refuses** — the person dismissed the question.
    let store: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
        vault,
        "emuterra",
        ScriptedUnlocker::refusing(),
    ));

    let mut worker = VaultUnlockWorker::start(ALIAS, Arc::clone(&store));
    let mut outcome = None;
    for _ in 0..200 {
        if let Some(answer) = worker.drain() {
            outcome = Some(answer);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let outcome = outcome.expect("the worker answered");
    assert!(outcome.is_err(), "the refusal is an answer, not an unlock");

    // The store is still locked, and the panel says so — the panel is opened
    // again over the same store.
    let panel =
        HostPanel::open(ALIAS, &source(&fixture, store)).expect("the host is in the config");
    let text = lines(&panel).join("\n");
    assert!(text.contains("The vault is locked"), "{text}");
}

#[test]
fn a_locked_store_is_not_a_broken_one() {
    // The two are different facts and they send a person to different places:
    // a locked store has a way out, a broken one has none.
    let locked = SecretError::Locked("the vault is locked".to_string());
    let broken = SecretError::Backend("the keyring is gone".to_string());
    assert!(matches!(locked, SecretError::Locked(_)));
    assert!(!matches!(broken, SecretError::Locked(_)));
}
