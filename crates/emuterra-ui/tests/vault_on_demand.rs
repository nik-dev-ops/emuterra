//! The vault is asked for **only when a secret is needed**, and
//! the question says why.
//!
//! On a machine with no OS keychain (WSL, a minimal Linux desktop) the store
//! is the encrypted vault, and every connect used to open with "Master
//! password / A new vault" - key auth, agent auth and a refused port
//! included - with no reason. The connect no longer prepares the store; the
//! window's [`emuterra_ui::connect::LazyVaultStore`] opens it when a saved
//! secret is read or written, and passes the reason to the panel.
//!
//! No host is dialled: the "connect" is to a refused loopback port, and the
//! vault is a file in a temporary directory.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_secrets::{
    Ask, Secret, SecretKey, SecretStore, UnlockAnswer, VaultStore, VaultUnlocker,
};
use emuterra_ui::connect::{LazyVaultStore, PasswordSetup};

/// An unlocker that counts the questions and remembers their reasons.
struct Recording {
    asked: AtomicUsize,
    reasons: Mutex<Vec<Option<String>>>,
    answers: bool,
}

impl Recording {
    fn new(answers: bool) -> Arc<Self> {
        Arc::new(Self {
            asked: AtomicUsize::new(0),
            reasons: Mutex::new(Vec::new()),
            answers,
        })
    }
}

impl VaultUnlocker for Recording {
    fn ask(
        &self,
        path: &Path,
        what: Ask,
        last_error: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        self.ask_for(path, what, last_error, None)
    }

    fn ask_for(
        &self,
        _path: &Path,
        what: Ask,
        _last_error: Option<&str>,
        reason: Option<&str>,
    ) -> Result<UnlockAnswer, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.reasons
            .lock()
            .expect("the lock")
            .push(reason.map(str::to_string));
        if !self.answers {
            return Err("the question was not answered".to_string());
        }
        Ok(UnlockAnswer {
            master: Secret::new("a-master".to_string()),
            repeat: match what {
                Ask::Create => Some(Secret::new("a-master".to_string())),
                Ask::Unlock => None,
            },
        })
    }
}

fn setup(store: Arc<dyn SecretStore>) -> PasswordSetup {
    PasswordSetup {
        store,
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        )),
    }
}

#[test]
fn a_connect_to_a_refused_port_never_asks_for_the_vault() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host dead\n  HostName 127.0.0.1\n  Port 1\n  User root\n",
    )
    .expect("the config");
    let unlocker = Recording::new(true);
    let store: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
        dir.path().join("vault.dat"),
        "emuterra",
        unlocker.clone(),
    ));
    let target = emuterra_ui::connect::ConnectTarget {
        name: "dead".to_string(),
        port: None,
        user: None,
        policy: None,
        command_line: Vec::new(),
    };
    let result = emuterra_ui::connect::open_with_known_hosts(
        &target,
        &config,
        &setup(store),
        &emuterra_ui::prompt::prompt_channel().0,
        emuterra_ui::connect::ConnectSettings::default(),
    );
    assert!(result.is_err(), "nothing listens on port 1");
    assert_eq!(
        unlocker.asked.load(Ordering::SeqCst),
        0,
        "the vault was asked for although no secret was needed"
    );
    assert!(
        !dir.path().join("vault.dat").exists(),
        "and no vault file was created"
    );
}

#[test]
fn reading_a_secret_that_cannot_be_there_asks_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let unlocker = Recording::new(true);
    let lazy = LazyVaultStore::new(Arc::new(VaultStore::new(
        dir.path().join("vault.dat"),
        "emuterra",
        unlocker.clone(),
    )));
    let _ = lazy.get(&SecretKey::ssh("192.0.2.10", 22, "root"));
    assert_eq!(
        unlocker.asked.load(Ordering::SeqCst),
        0,
        "there is no vault, so there is no saved password to read and nothing to unlock"
    );
}

#[test]
fn saving_a_password_asks_for_the_vault_and_says_why() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let unlocker = Recording::new(true);
    let lazy = LazyVaultStore::new(Arc::new(VaultStore::new(
        dir.path().join("vault.dat"),
        "emuterra",
        unlocker.clone(),
    )));
    lazy.set(
        &SecretKey::ssh("192.0.2.10", 22, "root"),
        &Secret::new("pw".to_string()),
    )
    .expect("the vault was created and the password saved");
    assert_eq!(unlocker.asked.load(Ordering::SeqCst), 1);
    let reasons = unlocker.reasons.lock().expect("the lock");
    let reason = reasons[0]
        .as_deref()
        .expect("a reason travels with the question");
    assert!(
        reason.contains("save the password for root@192.0.2.10:22"),
        "the reason names what is saved and for whom: {reason}"
    );
    assert!(
        reason.contains("no system keychain is running"),
        "and why a vault is needed: {reason}"
    );
}

#[test]
fn reading_a_saved_password_from_an_existing_vault_asks_with_a_reading_reason() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("vault.dat");
    {
        let first = VaultStore::new(path.clone(), "emuterra", Recording::new(true));
        first.prepare().expect("created");
        first
            .set(
                &SecretKey::ssh("192.0.2.10", 22, "root"),
                &Secret::new("pw".to_string()),
            )
            .expect("saved");
    }
    let unlocker = Recording::new(true);
    let lazy = LazyVaultStore::new(Arc::new(VaultStore::new(
        path,
        "emuterra",
        unlocker.clone(),
    )));
    let got = lazy
        .get(&SecretKey::ssh("192.0.2.10", 22, "root"))
        .expect("read")
        .expect("there");
    assert_eq!(got.expose(), "pw");
    let reasons = unlocker.reasons.lock().expect("the lock");
    assert!(
        reasons[0]
            .as_deref()
            .is_some_and(|r| r.contains("read the saved password for root@192.0.2.10:22")),
        "{reasons:?}"
    );
}

#[test]
fn cancelling_continues_without_saving_and_is_not_asked_twice() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let unlocker = Recording::new(false);
    let lazy = LazyVaultStore::new(Arc::new(VaultStore::new(
        dir.path().join("vault.dat"),
        "emuterra",
        unlocker.clone(),
    )));
    let key = SecretKey::ssh("192.0.2.10", 22, "root");
    assert!(lazy.set(&key, &Secret::new("pw".to_string())).is_err());
    assert!(lazy.set(&key, &Secret::new("pw".to_string())).is_err());
    assert_eq!(
        unlocker.asked.load(Ordering::SeqCst),
        1,
        "a refusal holds for the rest of the connect"
    );
    assert!(!dir.path().join("vault.dat").exists(), "nothing was saved");
}

#[test]
fn the_vault_panel_leads_with_the_reason() {
    let request = emuterra_ui::prompt::PromptRequest::VaultUnlock {
        path: "/home/tester/.config/emuterra/vault.dat".to_string(),
        create: true,
        last_error: None,
        reason: Some("To save the password for root@web-1, Emuterra needs a vault.".to_string()),
    };
    let modal = emuterra_ui::prompt::prompt_modal(1, &request).expect("a panel");
    let text: Vec<String> = modal.rows.iter().map(|r| r.text()).collect();
    assert_eq!(
        text[0], "To save the password for root@web-1, Emuterra needs a vault.",
        "the reason is the first row: {text:?}"
    );
}

/// The vault panel offers **Remember on this computer**, unticked, and its
/// answer carries the box — off when the box is absent or unticked.
#[cfg(windows)]
#[test]
fn the_vault_panel_offers_remember_unticked_and_the_answer_carries_it() {
    use emuterra_ui::modal::{ModalResult, ModalRow};
    use emuterra_ui::prompt::{prompt_reply, PromptReply, MASTER_VALUE, REMEMBER_VALUE, UNLOCK};
    let request = emuterra_ui::prompt::PromptRequest::VaultUnlock {
        path: "C:/Users/tester/emuterra/vault.dat".to_string(),
        create: false,
        last_error: None,
        reason: None,
    };
    let modal = emuterra_ui::prompt::prompt_modal(1, &request).expect("a panel");
    let choice = modal.rows.iter().find_map(|row| match row {
        ModalRow::Choice { key, selected, .. } if key == REMEMBER_VALUE => Some(*selected),
        _ => None,
    });
    assert_eq!(choice, Some(false), "the box is there and unticked");

    let values = |remember: &str| {
        vec![
            (MASTER_VALUE.to_string(), "a-fictional-master".to_string()),
            (REMEMBER_VALUE.to_string(), remember.to_string()),
        ]
    };
    let ticked = prompt_reply(&request, ModalResult::Submitted(values("true")));
    assert!(matches!(
        ticked,
        PromptReply::VaultUnlock { remember: true, .. }
    ));
    let unticked = prompt_reply(
        &request,
        ModalResult::Chosen {
            button: UNLOCK.to_string(),
            values: values("false"),
        },
    );
    assert!(matches!(
        unticked,
        PromptReply::VaultUnlock {
            remember: false,
            ..
        }
    ));
}

/// A stale remembered master password leads the panel with a translated
/// reason, not the store's English constant.
#[test]
fn a_forgotten_remembered_master_is_the_panels_first_line() {
    let request = emuterra_ui::prompt::PromptRequest::VaultUnlock {
        path: "/home/tester/.config/emuterra/vault.dat".to_string(),
        create: false,
        last_error: Some(emuterra_secrets::remember::REMEMBERED_REFUSED.to_string()),
        reason: None,
    };
    let modal = emuterra_ui::prompt::prompt_modal(1, &request).expect("a panel");
    let first = modal.rows[0].text();
    assert_eq!(
        first,
        emuterra_session::tr!("vault-dialog.remembered-refused")
    );
    assert!(first.contains("forgotten"), "{first}");
}

/// The window's unlocker hands the panel's box to the store, so a ticked box
/// seals the master password once it opened the vault.
#[cfg(windows)]
#[test]
fn a_ticked_box_through_the_bridge_seals_the_master() {
    use emuterra_ui::prompt::{PromptReply, PromptRequest};
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("vault.dat");
    let created = emuterra_secrets::VaultStore::new(
        path.clone(),
        emuterra_secrets::SERVICE_SSH,
        Arc::new(Fixed("a-fictional-master")),
    );
    created.prepare().expect("created");

    let (bridge, mut inbox) = emuterra_ui::prompt::prompt_channel();
    let unlocker = Arc::new(emuterra_ui::connect::BridgeUnlocker::new(bridge));
    let store =
        emuterra_secrets::VaultStore::new(path.clone(), emuterra_secrets::SERVICE_SSH, unlocker)
            .with_remember(
                Some(Arc::new(emuterra_secrets::remember::DpapiSealer)),
                false,
            );
    let worker = std::thread::spawn(move || store.prepare_existing());
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        if let Some((id, request)) = inbox.poll() {
            assert!(matches!(request, PromptRequest::VaultUnlock { .. }));
            inbox.answer(
                id,
                PromptReply::VaultUnlock {
                    master: emuterra_secrets::Secret::new("a-fictional-master"),
                    repeat: None,
                    remember: true,
                },
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the panel was never asked"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap().expect("unlocked");
    assert!(emuterra_secrets::remember::is_remembered(&path));
}

/// A fixed master password, for creating a vault.
#[cfg(windows)]
struct Fixed(&'static str);

#[cfg(windows)]
impl emuterra_secrets::VaultUnlocker for Fixed {
    fn ask(
        &self,
        _: &Path,
        _: emuterra_secrets::Ask,
        _: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        Ok(emuterra_secrets::UnlockAnswer {
            master: emuterra_secrets::Secret::new(self.0),
            repeat: Some(emuterra_secrets::Secret::new(self.0)),
        })
    }
}
