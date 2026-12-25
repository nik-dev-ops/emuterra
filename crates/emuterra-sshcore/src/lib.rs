//! `emuterra-sshcore` — SSH engine.
//!
//! This crate knows three things: how to agree with the server (kex, cipher,
//! MAC, host key), how to prove who we are (key from disk, agent, password), and
//! how to open a channel with a PTY. It knows nothing about `ssh_config`, the
//! secret store or the UI — all of that arrives through `ConnectConfig`,
//! `AuthPlanInput` and the `PasswordSource` seam, which the core fills in.
//!
//! Why that way: `emuterra-secrets` must not depend on `emuterra-session`, and
//! `emuterra-session` must not pull in `emuterra-sshconf`. The seams are that
//! boundary — each of them can be tested without a network and without another
//! crate.

mod agent;
mod auth;
pub mod authorized_keys;
mod config;
mod engine;
mod error;
pub mod kbdint;
pub mod keygen;
pub mod pause;
mod policy;
mod secret;
mod session;
#[cfg(any(test, feature = "test-support"))]
pub mod stall;
pub mod sync_session;
mod transport;

// The fixture server, agent and key helpers of this crate's own integration
// tests, reachable by other crates' tests too. It is **not** in any production
// closure: the feature is off unless somebody asks for it, and the only thing
// that asks is a `[dev-dependencies]` edge. `cfg(test)` is the second half of
// the condition — `cargo test --lib` compiles the unit tests inside this crate,
// where the feature was never turned on.
pub mod sudo_sftp;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;

pub use auth::{plan, AuthMethodKind, AuthPlan, AuthPlanInput, AuthStep, DEFAULT_AUTH_ORDER};
pub use config::{
    ConnectConfig, ConnectLimits, IdentitySource, Signal, TermMode, WindowSize, SSH_PACKET_MAX,
    SSH_PORT,
};
// `HostKeyEntry::public_key` is a `russh::keys::PublicKey` (see `transport.rs`), so the
// type is already in this crate's public API and every consumer has to be able to
// **name** it — to build a `HostKeyEntry`, to compare two keys, to parse one out of a
// `known_hosts` line. `KeyError` is named for the same reason: it is what
// `PublicKey::from_openssh` and `to_openssh` return, so a caller that has to report one
// cannot without it. `emuterra-core` would name a crate two edges below it.
//
// **The certificate types are named for the same reason.** A server may present an
// OpenSSH certificate instead of a plain key, and the certificate is what a
// `@cert-authority` line in `known_hosts` is about: the core decides on it, and it
// cannot decide without naming `Certificate`, `CertType`, `Fingerprint` and
// `HashAlg` — the four things `ssh_key::Certificate`'s own API is written in.
// `CertificateBuilder` is the fifth, and it is here for the **tests**: a certificate
// has to be *built* (by a CA, at test time) to be verified against one.
pub use agent::{
    add_key_to_agent, agent_keys, AddKeysPolicy, AgentAddDecider, AgentForwardDecider, AgentSource,
};
pub use engine::{
    connect, connect_over_stream, connect_with_attempts, AuthMethodUsed, ConnectRequest,
    Connection, ConnectionInfo, ForwardTable, ForwardedChannel, HopStream, SessionChannel,
    CLIENT_ID,
};
pub use error::{AlgorithmKind, HostKeyRejection, SshError};
pub use kbdint::{
    asks_for_reusable_password, kbdint_guard, looks_like_password, KbdIntExchange, KbdIntLimits,
    KbdIntPrompt, KbdIntRefusal, KbdIntState, ONE_TIME_PROMPT_STEMS, ONE_TIME_PROMPT_WORDS,
    PASSWORD_PROMPT_PHRASES, PASSWORD_PROMPT_WORDS,
};
pub use policy::{
    AlgorithmProfile, LegacyNotice, Offer, OfferNames, LEGACY_ALGORITHM_NAMES, LEGACY_CIPHER,
    LEGACY_HOST_KEY, LEGACY_KEX, LEGACY_MAC,
};
pub use russh::keys::{
    ssh_key::{
        certificate::{Builder as CertificateBuilder, CertType},
        Certificate, Error as KeyError, Fingerprint, HashAlg, PrivateKey,
    },
    PublicKey,
};
pub use secret::{
    BoxFuture, KbdIntRequest, KbdIntResponder, KbdIntResponse, NoKbdInt, NoPassphrase, NoPassword,
    PassphraseRequest, PassphraseResponse, PassphraseSource, Password, PasswordRequest,
    PasswordResponse, PasswordSource, Secret,
};
pub use session::{describe_exit_signal, exit_code_of_signal, ChannelEvent, ChannelId, PtyRequest};
pub use sync_session::{
    ByteStream, ChannelStream, ExecBytes, RunOutput, SFTP_EXEC_COMMAND, SFTP_SUBSYSTEM,
};
pub use transport::{
    AcceptAnyHostKey, HostKeyContext, HostKeyEntry, HostKeyVerifier, Negotiated, RejectAllHostKeys,
};
