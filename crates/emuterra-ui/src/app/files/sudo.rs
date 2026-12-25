//! **Use sudo** in the Files browser.
//!
//! The toggle reconnects the browser's SFTP channel: an `exec` channel on the
//! session's own connection runs `sudo -n -- <sftp-server>` and SFTP speaks on
//! its stdio (`emuterra_core::sftp_sudo`). The terminal is not touched.
//!
//! The work runs on a **worker thread**: the probe, the check and the channel
//! wait for a server. When `sudo` wants a password the worker asks through the
//! window's prompt bridge (*Password for sudo on web-1*) and the answer is sent
//! once; it is stored only when *Remember* was ticked. The password is in no
//! status line: a failure says the server's reason, never what was typed.
//!
//! A host's switch (`sftp.use_sudo` is the default, the state file the host's
//! own) turns itself **off** when the channel fails, with the reason and its
//! *Details*.

use super::*;
use emuterra_core::sftp_sudo::{SudoAnswer, SudoAsker};
use emuterra_secrets::SecretStore;
use std::sync::mpsc::Receiver;
use std::sync::Arc;

/// What the sudo worker found.
pub(crate) enum SudoOutcome {
    /// The new lister, and whether it is the sudo one.
    Opened {
        lister: emuterra_core::sftp::BoxedLister,
        sudo: bool,
    },
    /// The reason it could not be had.
    Failed { reason: String, wanted_on: bool },
}

/// A sudo open that is running.
pub(crate) struct SudoOpening {
    rx: Receiver<SudoOutcome>,
    /// The pane the browser belonged to when it started.
    owner: Option<crate::pane_tree::PaneId>,
    alias: String,
}

/// Asks the sudo password through the window's prompt bridge.
pub(crate) struct BridgeSudoAsker {
    pub(crate) bridge: crate::prompt::PromptBridge,
    pub(crate) remember_offered: bool,
    pub(crate) stored_where: String,
}

impl SudoAsker for BridgeSudoAsker {
    fn ask(&self, host: &str, user: &str) -> Option<SudoAnswer> {
        match self.bridge.ask(crate::prompt::PromptRequest::SudoPassword {
            host: host.to_string(),
            user: user.to_string(),
            remember_offered: self.remember_offered,
            stored_where: self.stored_where.clone(),
            last_error: None,
        }) {
            crate::prompt::PromptReply::Password { password, remember } => Some(SudoAnswer {
                password,
                remember: remember && self.remember_offered,
            }),
            _ => None,
        }
    }
}

impl TerminalApp {
    /// Connects the window's queue workers to a **fake SFTP transport**: they
    /// ask `opener` for their streams instead of the session's channels, so a
    /// Files page can be driven without SSH (see
    /// [`crate::queue_worker::QueueStreamOpener`]). For tests; the product
    /// never calls it.
    #[doc(hidden)]
    #[must_use]
    pub fn with_queue_stream_opener(
        mut self,
        opener: crate::queue_worker::QueueStreamOpener,
    ) -> Self {
        self.queue_stream_opener = Some(opener);
        self
    }

    /// Sets *Use sudo* of the active pane's host, as the Files toolbar's switch
    /// does for the queue (the host's state file entry). For tests.
    #[doc(hidden)]
    pub fn set_host_sudo_for_test(&mut self, on: bool) {
        if let Some(pane) = self.active_pane_index() {
            let alias = self.queue_identity(pane).0;
            self.sftp_state.set_use_sudo(&alias, on);
        }
    }

    /// Queues one upload of `local` to `remote` for the active pane, the way a
    /// *Copy* on the Files page does. For tests.
    #[doc(hidden)]
    pub fn enqueue_upload_for_test(&mut self, local: &str, remote: &str) -> bool {
        self.enqueue_plan(
            vec![crate::transfer_queue::PlannedTransfer {
                source: local.to_string(),
                destination: remote.to_string(),
                is_folder: false,
                files: None,
            }],
            emuterra_core::transfer::Direction::Upload,
        )
    }

    /// Whether the browser's channel runs through sudo now.
    pub(crate) fn sftp_sudo_on(&self) -> bool {
        self.sftp.as_ref().is_some_and(|pane| pane.is_sudo())
    }

    /// Whether a sudo open is running (the toggle waits for it).
    pub(crate) fn sudo_is_opening(&self) -> bool {
        self.sudo_opening.is_some()
    }

    /// The toolbar button and the menu row: turns sudo on or off.
    pub(crate) fn sftp_toggle_sudo(&mut self) {
        let on = !self.sftp_sudo_on();
        self.sftp_set_sudo(on);
    }

    /// The default of a host that has no switch of its own.
    fn sudo_default(&self) -> bool {
        self.settings.bool_or_default("sftp.use_sudo")
    }

    /// Opens the browser again on the host's saved choice, when it is on. Called
    /// once the browser has its first (plain) channel.
    pub(crate) fn sftp_sudo_resume(&mut self) {
        let Some(alias) = self
            .sftp
            .as_ref()
            .and_then(|p| p.alias().map(str::to_string))
        else {
            return;
        };
        if self
            .sftp
            .as_ref()
            .is_some_and(|p| p.is_scp() || p.is_sudo())
        {
            return;
        }
        if self.sftp_state.use_sudo(&alias, self.sudo_default()) {
            self.sftp_set_sudo(true);
        }
    }

    /// Reopens the browser's channel with sudo `on` or off.
    pub(crate) fn sftp_set_sudo(&mut self, on: bool) {
        if self.sudo_opening.is_some() {
            return;
        }
        if self.sftp.as_ref().is_some_and(|pane| pane.is_scp()) {
            self.note = tr!("sftp-tool.reason-sudo-scp");
            return;
        }
        let Some(channels) = self
            .active_session()
            .and_then(|session| session.sync_channels())
        else {
            self.note = tr!("sftp-tool.reason-no-remote");
            return;
        };
        let Some(alias) = self
            .sftp
            .as_ref()
            .and_then(|p| p.alias().map(str::to_string))
        else {
            self.note = tr!("sftp-tool.reason-no-remote");
            return;
        };
        let (host, port, user) = self.sudo_identity(&alias);
        let settings = self.settings.clone();
        let client = self.sftp_settings.client;
        let subsystem = self.sftp_settings.subsystem;
        let store = self.credential_store();
        let bridge = self.prompt_bridge();
        let (tx, rx) = std::sync::mpsc::channel();
        let shown_host = alias.clone();
        std::thread::spawn(move || {
            let outcome = if on {
                let Some(bridge) = bridge else {
                    let _ = tx.send(SudoOutcome::Failed {
                        reason: "the window has no prompt to ask the password in".to_string(),
                        wanted_on: true,
                    });
                    return;
                };
                let asker = BridgeSudoAsker {
                    bridge,
                    remember_offered: store.is_some(),
                    stored_where: store
                        .as_ref()
                        .map(|s| s.display_name().to_string())
                        .unwrap_or_default(),
                };
                let _ = &shown_host;
                match emuterra_core::sftp_sudo::open_lister(
                    &channels,
                    &settings,
                    (&host, port, &user),
                    store.as_deref(),
                    &asker,
                ) {
                    Ok(lister) => SudoOutcome::Opened { lister, sudo: true },
                    Err(error) => SudoOutcome::Failed {
                        reason: error.reason(),
                        wanted_on: true,
                    },
                }
            } else {
                let plain = emuterra_core::sftp::open_sftp_stream_over(&channels, subsystem)
                    .and_then(|stream| emuterra_core::sftp::lister_from_stream(stream, client));
                match plain {
                    Ok(lister) => SudoOutcome::Opened {
                        lister,
                        sudo: false,
                    },
                    Err(error) => SudoOutcome::Failed {
                        reason: error.to_string(),
                        wanted_on: false,
                    },
                }
            };
            let _ = tx.send(outcome);
        });
        self.sudo_opening = Some(SudoOpening {
            rx,
            owner: self.sftp_owner,
            alias,
        });
        self.note = tr!("status.sudo-opening");
        self.request_redraw();
    }

    /// What the queue worker needs to run a host's transfers through `sudo`,
    /// when that host's *Use sudo* is on (the browser's switch of the alias, or
    /// the `sftp.use_sudo` default). `None` for a plain transfer channel.
    pub(crate) fn queue_sudo_open(&self, alias: &str) -> Option<crate::queue_worker::SudoOpen> {
        if !self.sftp_state.use_sudo(alias, self.sudo_default()) {
            return None;
        }
        let bridge = self.prompt_bridge()?;
        let store = self.credential_store();
        let asker = BridgeSudoAsker {
            bridge,
            remember_offered: store.is_some(),
            stored_where: store
                .as_ref()
                .map(|s| s.display_name().to_string())
                .unwrap_or_default(),
        };
        Some(crate::queue_worker::SudoOpen {
            identity: self.sudo_identity(alias),
            store,
            asker: Arc::new(asker),
        })
    }

    /// The host, port and account the sudo password is asked and stored for.
    fn sudo_identity(&self, alias: &str) -> (String, u16, String) {
        if let Some(path) = self.ssh_config_path.as_deref() {
            let bookmarks = self.host_source.as_ref().map(|s| s.bookmarks.as_path());
            let resolved =
                emuterra_core::resolve_host(alias, std::path::Path::new(path), bookmarks);
            return (resolved.hostname, resolved.port, resolved.user);
        }
        (alias.to_string(), 22, String::new())
    }

    /// What the sudo worker has said: the pane is replaced, or the switch turns
    /// itself off and the reason is told.
    pub(crate) fn tick_sudo(&mut self) -> bool {
        let Some(opening) = self.sudo_opening.as_ref() else {
            return false;
        };
        let Ok(outcome) = opening.rx.try_recv() else {
            return false;
        };
        let Some(opening) = self.sudo_opening.take() else {
            return false;
        };
        let still_here = self.sftp_owner == opening.owner && self.sftp.is_some();
        match outcome {
            SudoOutcome::Opened { lister, sudo } => {
                if still_here {
                    // The folder the person was in is kept for the new pane.
                    self.remember_sftp_state();
                    self.open_sftp_pane_with(lister, Some(opening.alias.clone()));
                    if let Some(pane) = self.sftp.as_mut() {
                        pane.set_sudo(sudo);
                    }
                    self.note = if sudo {
                        tr!("status.sudo-on")
                    } else {
                        tr!("status.sudo-off")
                    };
                }
                self.sftp_state.set_use_sudo(&opening.alias, sudo);
                self.save_sftp_state();
            }
            SudoOutcome::Failed { reason, wanted_on } => {
                if wanted_on {
                    // It turns itself off, and says why.
                    self.sftp_state.set_use_sudo(&opening.alias, false);
                    self.save_sftp_state();
                    self.say_event(tr!("status.sudo-failed", "reason" => &reason));
                } else {
                    self.say_event(tr!("status.sudo-off-failed", "reason" => &reason));
                }
            }
        }
        self.request_redraw();
        true
    }
}

#[allow(dead_code)]
fn _store_is_object_safe(_: &dyn SecretStore, _: Arc<dyn SecretStore>) {}
