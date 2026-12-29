//! Fetching a host key **without trusting it**.
//!
//! ## What this is for
//!
//! `emt known-hosts add <alias> --accept-fingerprint SHA256:…` has to know
//! the key the server offers before it can write it down — and it must write
//! **nothing** until the person has compared that key with the one they were
//! told to expect. The comparison is the whole point of the command, so the
//! program may not write the key first and ask afterwards.
//!
//! ## How it stops before the credentials
//!
//! The host key is offered during the key exchange, which is **before** any
//! authentication. A verifier that refuses every key therefore ends the connect
//! there: no password is asked for, no public key is offered, and the server
//! never sees an authentication request at all.
//!
//! That is not an assumption — it is what `tests/known_hosts_fetch.rs` measures:
//! the fixture server counts the authentication requests it receives and the
//! number is **zero**.
//!
//! ## Why the capture is in `emuterra-core`
//!
//! Because the rule "the key is offered before the credentials" is a property of
//! the **protocol**, and the window and the CLI both have to be able to ask the
//! question "what key does this host have?" without a window and without a
//! password. A second implementation in the CLI would be a second place where
//! "the connect ends at the key exchange" is true — and the day it is not, one
//! of the two would send a password to a host nobody checked.

use std::sync::{Arc, Mutex};

use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::{
    BoxFuture, HostKeyContext, HostKeyEntry, HostKeyRejection, HostKeyVerifier,
};

use crate::connect::{ConnectError, WindowSize};

/// A verifier that **remembers** the key it was offered and refuses it.
///
/// The refusal is what makes this safe to use for a connect: the connect ends
/// right after the key exchange, so no credential is ever sent to a host whose
/// key nobody has compared.
#[derive(Debug, Default)]
pub struct CaptureHostKey {
    seen: Mutex<Option<HostKeyEntry>>,
}

impl CaptureHostKey {
    /// A capture that has seen nothing yet.
    pub fn new() -> Self {
        Self {
            seen: Mutex::new(None),
        }
    }

    /// The key that was offered, if one was.
    pub fn captured(&self) -> Option<HostKeyEntry> {
        self.seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl HostKeyVerifier for CaptureHostKey {
    /// Stores the key and refuses it.
    ///
    /// The refusal is [`HostKeyRejection::Policy`]: "the verifier refused
    /// **without a reason that may be shown**" is exactly the situation, because
    /// the reason — the key itself — is the thing the caller came for and is
    /// handed over by [`CaptureHostKey::captured`].
    fn verify(
        &self,
        _context: HostKeyContext<'_>,
        key: &HostKeyEntry,
    ) -> BoxFuture<'_, Result<(), HostKeyRejection>> {
        *self
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(key.clone());
        Box::pin(async { Err(HostKeyRejection::Policy) })
    }
}

/// The host key of `resolved`, **without authenticating**.
///
/// The connect is expected to **fail** — the capture refuses every key — and the
/// error is the sign that the refusal happened at the right place. A different
/// error (a refused connection, a timeout) is reported as it is: the key was
/// never offered, and pretending otherwise would send a person looking in the
/// wrong place.
///
/// The identity files are **not** used: a key exchange needs no credential, and
/// a config that names a key file this machine does not have must not stop the
/// question "what key does this host have?" from being answered.
pub fn fetch_host_key(
    resolved: &ResolvedHost,
    legacy_algorithms: bool,
) -> Result<HostKeyEntry, ConnectError> {
    let capture = Arc::new(CaptureHostKey::new());

    let mut host = resolved.clone();
    host.identity_files.clear();

    let outcome = crate::connect(
        &host,
        WindowSize::default(),
        Box::new(emuterra_sshcore::NoPassword),
        Arc::clone(&capture) as Arc<dyn emuterra_sshcore::HostKeyVerifier>,
        // The key exchange needs no credential, and a keyboard-interactive
        // question is a credential: nobody is here to answer it.
        None,
        crate::connect::ConnectOptions {
            legacy_algorithms,
            ..Default::default()
        },
    );

    match outcome {
        // The capture refuses every key, so a session here would mean the
        // verifier was not asked at all.
        Ok(_) => Err(ConnectError::Transport(
            "the host key was not offered: the connection was established without a \
             key exchange"
                .to_string(),
        )),
        // The expected end: the refusal at the key exchange.
        Err(ConnectError::HostKey { .. }) => capture.captured().ok_or_else(|| {
            ConnectError::Transport("the host key was refused but never seen".to_string())
        }),
        // A real fault: the host was not reached, or the exchange failed.
        Err(other) => Err(other),
    }
}
