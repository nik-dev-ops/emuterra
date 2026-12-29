//! The `ProxyJump` chain — the **connect** half of it.
//!
//! ## What is here and what is in `emuterra-sshconf`
//!
//! The **validation** — which hosts, in which order, is there a cycle, is it
//! deeper than the bound — is a question about the **config**, and it is in
//! `emuterra-sshconf::chain`:
//!
//! * it is re-exported here, so the API
//!   (`emuterra_core::chain::validate_chain`) exists;
//! * it is there because the **CLI** has to answer it in the fast build, and
//!   `emuterra-core` is behind the CLI's `trust` feature (the SSH stack and
//!   the credential store). An `emt connect --dry-run` that validates a
//!   chain must not drag `russh` and the keyring into a build measured at
//!   **47** packages against a bound of **58**.
//!
//! What is **here** is the part that needs the SSH stack: opening the hops
//! one after another, each one over a `direct-tcpip` channel on the one
//! before it, each with **its own** trust decision and **its own** password
//! source.

use std::sync::Arc;

use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::{HostKeyVerifier, KbdIntResponder, PasswordSource};

pub use emuterra_sshconf::chain::{
    chain_text, validate_chain, ChainError, ConfigResolver, HostResolver,
};

/// What a hop of a chain needs to be connected.
///
/// A provider that handed the verifier and the password source out separately
/// could hand out two different verifiers, and the rule would be decided by a
/// flag nobody reads.
pub struct Hop {
    /// The host-key verifier — the design's decision about **this** host.
    pub host_key: Arc<dyn HostKeyVerifier>,
    /// The password source — the design's flow for **this** host.
    pub passwords: Box<dyn PasswordSource>,
    /// The design: the keyboard-interactive responder for **this** host.
    ///
    /// `None` means the method is not offered on this hop: a jump host that
    /// authenticates with a key has nobody to ask a one-time code.
    pub kbdint: Option<Box<dyn KbdIntResponder>>,
    /// The design: the passphrase source for **this** hop.
    ///
    /// `None` means there is nobody to ask: an encrypted key on this hop then
    /// fails with a named error. **Every hop has its own** — a jump host and
    /// the host behind it are two different machines with two different keys,
    /// and a passphrase asked for one of them is not the other's.
    pub passphrases: Option<Box<dyn emuterra_sshcore::PassphraseSource>>,
    /// The design: who decides whether the agent is forwarded to **this**
    /// hop.
    pub agent_forward: Option<Arc<dyn emuterra_sshcore::AgentForwardDecider>>,
    /// The design: who decides whether the key used on **this** hop is left
    /// in the agent.
    pub agent_add: Option<Arc<dyn emuterra_sshcore::AgentAddDecider>>,
    /// The design: what happens to the key that was used on **this** hop.
    pub add_keys: emuterra_sshcore::AddKeysPolicy,
    /// Told that the hop connected, or that it did not.
    ///
    /// The handle has to outlive the connect, and the connect moves the
    /// source into itself — so the handle is what is left.
    pub outcome: Option<crate::password::PasswordOutcome>,
}

/// What a hop of a chain needs to be connected.
///
/// ## Why a provider and not two parameters
///
/// Every hop needs **its own** host-key verifier and **its own** password
/// source. Two parallel vectors would have to be the same length as the chain
/// and would have to be indexed in step with it — and a chain that is one
/// shorter than the vectors would be a panic at the worst possible moment. A
/// provider is asked **by the hop**, so the two cannot come apart.
pub trait HopProvider: Send + Sync {
    /// The trust decision, the password source and the outcome handle of this
    /// hop — **made together**.
    fn hop(&self, hop: &ResolvedHost) -> Hop;

    /// Whether this hop is offered the legacy algorithms. `is_target` marks the
    /// last one, the host the chain is for.
    fn legacy_algorithms(&self, _hop: &ResolvedHost, _is_target: bool) -> bool {
        false
    }

    /// Whether a hop's missing identity file is fatal.
    ///
    /// The same decision as
    /// [`ConnectOptions::missing_identity_is_fatal`](crate::connect::ConnectOptions::missing_identity_is_fatal),
    /// carried by the chain's provider so a chain opened from the window gets
    /// the window's rule and a chain opened by a script keeps the script's.
    /// The default is the strict one: a provider written before this existed is
    /// not silently made permissive.
    fn missing_identity_is_fatal(&self) -> bool {
        true
    }

    /// `ssh.max_auth_attempts`, as the caller read it. The default is the
    /// schema's own.
    fn max_auth_attempts(&self) -> u8 {
        crate::connect::default_max_auth_attempts()
    }

    /// `ssh.connect_timeout_ms`, as the caller read it. The default is the
    /// schema's own.
    fn connect_timeout(&self) -> std::time::Duration {
        crate::connect::default_connect_timeout()
    }
}

/// The depth bound, read out of the **settings schema**.
///
/// The number is not written out here — a copy of it would be right on the
/// day it is written and wrong the day somebody changes the key.
pub fn default_jump_max_depth() -> usize {
    emuterra_session::defaults::default_i64("ssh.jump_max_depth") as usize
}

/// The hops of a chain, as the words the status bar shows.
///
/// The **aliases**, because that is what the person wrote in the config. A
/// hop that names no alias shows its host name — the alias of a literal hop
/// **is** its host name.
pub fn chain_names(chain: &[ResolvedHost]) -> Vec<String> {
    chain.iter().map(|hop| hop.alias.clone()).collect()
}
