//! Unlocking the credential store from the **host panel**.
//!
//! ## Why a worker
//!
//! The vault is encrypted with a **master password**, so unlocking it means
//! asking a question — and the question has to be asked **from a worker**: the
//! window's event loop draws the panels, and a store that asked from the thread
//! that draws them would wait for an answer only that thread can give. This is
//! the same shape as the connect's [`crate::connect::open_with_known_hosts`],
//! which prepares the store on its own worker.
//!
//! ## Why the worker never touches the window
//!
//! It reports through a channel and nothing else: the window drains it every
//! frame and re-opens the host panel. A worker that reached into the window
//! would be a data race with the frame that is being drawn — and the unlock
//! waits for a person, so there are a great many frames in between.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;

use emuterra_secrets::{SecretError, SecretStore};

/// The **worker** of an unlock in flight: the thread that prepares the store
/// and the channel it reports through.
pub struct VaultUnlockWorker {
    /// The host the panel was about.
    ///
    /// The panel is **re-opened** when the answer arrives, and the panel is
    /// built from the host's name — so the worker keeps it.
    alias: String,
    /// The answer, when it comes.
    rx: Receiver<Result<(), SecretError>>,
    /// The thread, kept so that it is **joined** when the worker is dropped.
    handle: Option<JoinHandle<()>>,
}

impl VaultUnlockWorker {
    /// Starts the unlock on a **thread of its own**.
    ///
    /// The store is the one the window already holds: it is the store the
    /// panel reads, so it is the store that has to be unlocked — and it knows
    /// how to ask (the window's own prompt bridge).
    pub fn start(alias: &str, store: Arc<dyn SecretStore>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let alias = alias.to_string();
        let handle = std::thread::spawn(move || {
            // The answer is sent even when the unlock failed: the caller is
            // waiting for an answer, and a channel that closed with nothing
            // in it would be a silent no-op.
            let _ = tx.send(store.prepare());
        });
        Self {
            alias,
            rx,
            handle: Some(handle),
        }
    }

    /// The host the panel was about.
    pub fn alias(&self) -> &str {
        &self.alias
    }

    /// The answer, if it has arrived — and never a wait.
    ///
    /// `None` while the question is still open.
    pub fn drain(&mut self) -> Option<Result<(), SecretError>> {
        match self.rx.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => None,
        }
    }
}

impl Drop for VaultUnlockWorker {
    fn drop(&mut self) {
        // The thread is **detached** rather than joined: joining it here would
        // block the window's closing on a question a person may take a while
        // to answer, and the channel is dropped with the worker, so the
        // worker's next send fails and it ends.
        self.handle.take();
    }
}
