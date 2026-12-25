//! **The window's connect**, as one function a test can call.
//!
//! ## Why this is in the library and not in `main.rs`
//!
//! `main.rs::open` was the body; it moved here so `tests/host_key_window.rs` can
//! call the same three lines the window calls, and `main.rs` keeps only what is
//! genuinely the binary's: reading the settings, and handing the window its
//! connector.
//!
//!
//! ## What the function decides, and what it is handed
//!
//! It is handed `store_known_hosts`, the [`PasswordSetup`] and the
//! [`PromptBridge`](crate::prompt::PromptBridge) every worker already gets
//! ([`crate::Connector`]). The verifier is built from the **resolution the core
//! made**, because a library that hands a caller the *verifier* would be a
//! library whose policy is a parameter — which is `emuterra-core`'s job, and the
//! defect `AcceptAnyHostKey` was.
//!
//! ## The password half, and the order the two decisions happen in
//!
//! So the two are made together, and the closure the source is given answers the
//! verifier's own question.
//!
//! ## The outcome handle
//!
//! [`emuterra_core::password::KeyringPasswordSource`] is **moved into** the
//! connect, so it cannot be asked anything afterwards. The rule "a password is
//! stored only after the connection succeeded" therefore needs a handle that
//! outlives it — and that is what the source hands back. `connected()` writes the
//! password down, `failed()` throws it away.

use std::sync::Arc;

use emuterra_core::chain::Hop;
use emuterra_core::host_key::KnownHostsVerifier;
use emuterra_core::kbdint::{KbdIntAnswer, KbdIntAsker, KbdIntQuestion, KbdIntSource};
use emuterra_core::passphrase::{
    KeyringPassphraseSource, PassphraseAnswer, PassphraseAsker, PassphraseQuestion,
};
use emuterra_core::password::{
    KeyringPasswordSource, PasswordAnswer, PasswordAsker, PasswordPolicy, PasswordQuestion,
    SessionCache,
};
use emuterra_core::target::TargetProvider;
use emuterra_secrets::SecretStore;
use emuterra_sshconf::{ForwardPolicy, ParsedConfig, ResolveOpts, ResolvedHost};

use crate::prompt::{PromptBridge, PromptReply, PromptRequest};

/// What to connect to — **the core's** type.
///
/// It used to be the window's own, and the window's own was **a second answer**
/// to "what is a connect for": the CLI needs the same type, and two types with
/// the same four fields are two answers to one question. The type is
/// re-exported rather than wrapped, so a caller has **one** name for it —
/// `emuterra_ui::connect::ConnectTarget` and `emuterra_core::ConnectTarget` are
/// the same type.
pub use emuterra_core::target::ConnectTarget;

/// The target a **name** stands for — **the core's** function.
///
/// ## Why it is re-exported and not written again
///
/// Because a name is one thing with **three** meanings — a bookmark of the
/// person's own, an alias of `~/.ssh/config`, or an address written out
/// (`user@host[:port]`) — and the window and the shell must not each decide
/// which one it is. The decision is the core's ([`emuterra_core::target_for`]),
/// the core is below the window, and this is the window's **name** for it.
///
/// The three answers are [`TargetOrigin`]'s three values, and they are carried
/// with the target so that a refusal can say **which** of the three doors was
/// tried.
pub use emuterra_core::target::{target_for, TargetChoice, TargetOrigin};

/// What a connect produced: the session and the chain it went through.
///
/// **The core's** type — the window does not open a session its own way any
/// more, so it does not have a result of its own either.
pub use emuterra_core::target::Opened;

/// What a connect needs to ask for a password, and where it may store one.
///
/// ## Why it is a struct and not three parameters
///
/// Because the three of them are **one decision**: the store, the policy and the
/// session cache. A caller that passed a store from one place and a cache from
/// another could end up with a cache that is not the one the store writes to, and
/// the symptom would be "it asks me every time".
///
/// ## The cache is **one per process**
///
/// "Do not ask again in the same session". The session is the process, so the
/// cache is created once — in `main.rs` — and handed to every connect. A cache
/// per connect would be a cache that never remembers anything.
#[derive(Clone)]
pub struct PasswordSetup {
    /// The store: the OS keychain in the product, a `MemoryStore` in a test.
    pub store: Arc<dyn SecretStore>,
    /// `ssh.password_policy`, with `ssh.save_passwords = false` folded into it.
    pub policy: PasswordPolicy,
    /// The process's session cache.
    pub cache: Arc<SessionCache>,
}

impl std::fmt::Debug for PasswordSetup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordSetup")
            .field("store", &self.store.display_name())
            .field("policy", &self.policy)
            .finish()
    }
}

impl PasswordSetup {
    /// This setup with the **policy** replaced.
    ///
    /// The Connect dialog lets a person choose the policy for one session, and
    /// the policy is a **decision of that connect** — so it is carried by the
    /// target and applied here, and not by a second `PasswordSetup` the window
    /// holds.
    ///
    /// ## The product's **never** wins
    ///
    /// `ssh.save_passwords = false` means the password is **never** stored, and
    /// `ssh.password_policy = never` means it is never asked for. Either way the
    /// product's policy is `Never`, and a session's own mode cannot make the
    /// program store a password the product does not store: the switch is a
    /// decision about the **machine**, and a session is a decision about one
    /// host.
    ///
    /// The other direction is free: a session may ask for a password the
    /// product would have stored without being asked, and may refuse to store
    /// one the product would have.
    pub fn with_policy(&self, policy: Option<PasswordPolicy>) -> PasswordSetup {
        match policy {
            Some(requested) if self.policy.offers_remember() => PasswordSetup {
                store: Arc::clone(&self.store),
                policy: requested,
                cache: Arc::clone(&self.cache),
            },
            _ => self.clone(),
        }
    }
}

impl PasswordSetup {
    /// This setup with the store wrapped in a [`LazyVaultStore`]: the vault is
    /// asked for **when a secret is needed**, never before.
    pub fn lazy(&self) -> PasswordSetup {
        PasswordSetup {
            store: Arc::new(LazyVaultStore::new(Arc::clone(&self.store))),
            policy: self.policy,
            cache: Arc::clone(&self.cache),
        }
    }
}

/// A [`SecretStore`] that opens its vault **on first use**, and says why.
///
/// ## Why it exists
///
/// The connect used to call `prepare()` before anything else, so a machine
/// with no keychain asked for a master password on every connect - key auth,
/// agent auth, a refused port - and the panel gave no reason. The vault is
/// needed only when a saved secret is **read** (the vault has to exist: a
/// missing vault is not asked for) or **written** (the vault is created if
/// need be). This wrapper asks at exactly those two moments, from the connect
/// worker, with the reason in words.
///
/// ## A refusal is remembered for the connect
///
/// A person who cancelled the panel is not asked again by the next read of
/// the same connect: the connect carries on without the vault, and nothing is
/// saved.
pub struct LazyVaultStore {
    inner: Arc<dyn SecretStore>,
    declined: std::sync::atomic::AtomicBool,
}

impl LazyVaultStore {
    /// Wraps `inner`.
    pub fn new(inner: Arc<dyn SecretStore>) -> Self {
        Self {
            inner,
            declined: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn open(&self, key: &emuterra_secrets::SecretKey, write: bool) {
        use std::sync::atomic::Ordering;
        if self.declined.load(Ordering::Relaxed) {
            return;
        }
        let what = key.user.strip_prefix("v1/").unwrap_or(&key.user);
        let ssh = key.service == emuterra_secrets::SERVICE_SSH;
        let reason = match (ssh, write) {
            (true, true) => emuterra_session::tr!("vault-dialog.reason-save", "what" => what),
            (true, false) => emuterra_session::tr!("vault-dialog.reason-read", "what" => what),
            (false, true) => {
                emuterra_session::tr!("vault-dialog.reason-save-secret", "what" => what)
            }
            (false, false) => {
                emuterra_session::tr!("vault-dialog.reason-read-secret", "what" => what)
            }
        };
        let opened = if write {
            self.inner.prepare_for(&reason)
        } else {
            self.inner.prepare_existing_for(&reason)
        };
        if let Err(e) = opened {
            tracing::warn!(error = %e, "the credential store could not be prepared");
            self.declined.store(true, Ordering::Relaxed);
        }
    }
}

impl std::fmt::Debug for LazyVaultStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyVaultStore").finish_non_exhaustive()
    }
}

impl SecretStore for LazyVaultStore {
    fn get(
        &self,
        key: &emuterra_secrets::SecretKey,
    ) -> Result<Option<emuterra_secrets::Secret>, emuterra_secrets::SecretError> {
        self.open(key, false);
        self.inner.get(key)
    }

    fn set(
        &self,
        key: &emuterra_secrets::SecretKey,
        secret: &emuterra_secrets::Secret,
    ) -> Result<(), emuterra_secrets::SecretError> {
        self.open(key, true);
        self.inner.set(key, secret)
    }

    fn delete(
        &self,
        key: &emuterra_secrets::SecretKey,
    ) -> Result<(), emuterra_secrets::SecretError> {
        self.open(key, true);
        self.inner.delete(key)
    }

    fn list(&self) -> Result<Vec<emuterra_secrets::SecretKey>, emuterra_secrets::SecretError> {
        self.inner.list()
    }

    fn service(&self) -> &str {
        self.inner.service()
    }

    fn display_name(&self) -> &str {
        self.inner.display_name()
    }

    fn prepare(&self) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare()
    }

    fn prepare_existing(&self) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_existing()
    }

    fn prepare_for(&self, reason: &str) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_for(reason)
    }

    fn prepare_existing_for(&self, reason: &str) -> Result<(), emuterra_secrets::SecretError> {
        self.inner.prepare_existing_for(reason)
    }
}

/// The name a tab's credential is pinned under in the session cache: the
/// target the tab dialled (what Reconnect dials again).
pub fn credential_label(target: &ConnectTarget) -> String {
    format!(
        "{}|{}|{}",
        target.name,
        target.port.map(|p| p.to_string()).unwrap_or_default(),
        target.user.as_deref().unwrap_or_default()
    )
}

/// A [`PasswordAsker`] that asks through the window's prompt bridge.
///
/// The same shape as [`crate::prompt::BridgeDecider`], and for the same reason: the question is
/// asked **from the connect thread** and the answer has to arrive before the
/// authentication can finish, so the asker blocks and the window keeps drawing.
///
/// ## Anything but the matching answer is a refusal
///
/// A reply of the wrong variant, or [`PromptReply::Cancelled`], maps to
/// [`PasswordAnswer::Cancelled`]. That is not defensive programming for its own
/// sake: the answer comes from a **panel**, and a panel can be dismissed, rebuilt
/// or answered by a keyboard path nobody thought about. A refusal is the only
/// default that cannot connect.
#[derive(Clone)]
pub struct BridgeAsker(pub PromptBridge);

impl std::fmt::Debug for BridgeAsker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BridgeAsker").field(&self.0).finish()
    }
}

impl PasswordAsker for BridgeAsker {
    fn ask(&self, question: &PasswordQuestion) -> PasswordAnswer {
        match self.0.ask(PromptRequest::Password {
            host: question.host.clone(),
            port: question.port,
            user: question.user.clone(),
            attempts_left: question.attempts_left,
            remember_offered: question.remember_offered,
            remember_default: question.remember_default,
            stored_where: question.stored_where.clone(),
            last_error: question.last_error.clone(),
            host_key_just_accepted: question.host_key_just_accepted,
        }) {
            PromptReply::Password { password, remember } => {
                PasswordAnswer::Given { password, remember }
            }
            _ => PasswordAnswer::Cancelled,
        }
    }
}

/// A [`PassphraseAsker`] that asks through the window's prompt bridge.
///
/// The same shape as [`BridgeAsker`], and for the same reason: the question is
/// asked **from the connect thread** — the key cannot be opened without it —
/// and the answer has to arrive before the authentication can finish, so the
/// asker blocks and the window keeps drawing.
///
/// ## Anything but the matching answer is a refusal
///
/// A reply of the wrong variant, or [`PromptReply::Cancelled`], maps to
/// [`PassphraseAnswer::Cancelled`]. A refusal is the only default that cannot
/// open a key with the wrong secret.
#[derive(Clone)]
pub struct BridgePassphrase(pub PromptBridge);

impl std::fmt::Debug for BridgePassphrase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BridgePassphrase").field(&self.0).finish()
    }
}

impl PassphraseAsker for BridgePassphrase {
    fn ask(&self, question: &PassphraseQuestion) -> PassphraseAnswer {
        match self.0.ask(PromptRequest::Passphrase {
            path: question.path.clone(),
            fingerprint: question.fingerprint.clone(),
            attempts_left: question.attempts_left,
            remember_offered: question.remember_offered,
            remember_default: question.remember_default,
            stored_where: question.stored_where.clone(),
            last_error: question.last_error.clone(),
        }) {
            PromptReply::Passphrase {
                passphrase,
                remember,
            } => PassphraseAnswer::Given {
                passphrase,
                remember,
            },
            _ => PassphraseAnswer::Cancelled,
        }
    }
}

/// The settings a connect reads.
///
/// ## Why they are **one** struct
///
/// Because they are read **once** by the binary and handed over, and a list
/// of three settings that travel together is a struct. Each of them is a
/// number (or a word) out of the schema, and none of them is decided here.
#[derive(Clone, Debug)]
pub struct ConnectSettings {
    /// The design: whether a **new** key may be written to `known_hosts`.
    ///
    /// `false` is a profile, not a refusal — `emuterra-core`'s verifier
    /// connects, remembers nothing, and its dialog says so in words instead of
    /// drawing a "Trust and remember" button that could not act.
    pub store_known_hosts: bool,
    /// `ssh.host_key_changed` — what to do when a host's key **changed**.
    ///
    /// The default asks; `accept-and-log` accepts the new key, connects,
    /// and writes the change to the **audit log** and nothing else.
    pub changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    /// `ssh.accept_and_log_hosts` — the hosts `accept-and-log` is allowed for.
    pub changed_key_hosts: Vec<String>,
    /// The design's four limits and the switch that says the saved password
    /// may be offered.
    pub kbdint: KbdIntOptions,
    /// The design's agent switch.
    pub agent: AgentOptions,
    /// The design: the depth bound of a `ProxyJump` chain
    /// (`ssh.jump_max_depth`).
    pub max_depth: usize,
    /// The design / the design: the schema's `ssh.legacy_algorithms` —
    /// `auto`, `off` or `always`.
    pub legacy: emuterra_core::connect::LegacySetting,
    /// The design / the design: the schema's
    /// `ssh.allow_legacy_algorithms_per_host` — whether a host may ask for
    /// the weak algorithms on its own.
    pub legacy_per_host: bool,
    /// The **bookmarks file**, where a host's own `legacy_algorithms` lives.
    ///
    /// It is `None` when the caller has no bookmarks — and then no host can ask
    /// for the weak algorithms, which is the safe direction.
    pub bookmarks: Option<std::path::PathBuf>,
    /// `ssh.max_auth_attempts`, read by the caller with
    /// [`emuterra_core::connect::max_auth_attempts_from_settings`].
    pub max_auth_attempts: u8,
    /// `ssh.connect_timeout_ms`, read by the caller with
    /// [`emuterra_core::connect::connect_timeout_from_settings`].
    pub connect_timeout: std::time::Duration,
}

impl Default for ConnectSettings {
    fn default() -> Self {
        Self {
            store_known_hosts: true,
            changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
            changed_key_hosts: Vec::new(),
            kbdint: KbdIntOptions::from_defaults(),
            agent: AgentOptions::default(),
            max_depth: emuterra_core::chain::default_jump_max_depth(),
            legacy: emuterra_core::connect::LegacySetting::Auto,
            legacy_per_host: false,
            bookmarks: None,
            max_auth_attempts: emuterra_core::connect::default_max_auth_attempts(),
            connect_timeout: emuterra_core::connect::default_connect_timeout(),
        }
    }
}

/// The design's **agent** settings, read by the caller.
#[derive(Clone, Debug)]
pub struct AgentOptions {
    /// `ssh.forward_agent` — the program's own switch (`no`, `ask`, `yes`).
    pub forward_setting: ForwardPolicy,
}

impl Default for AgentOptions {
    /// The schema's own default is `ask`, and the default of a switch that
    /// hands out a signing oracle has to be the **closed** one.
    fn default() -> Self {
        Self {
            forward_setting: ForwardPolicy::Ask,
        }
    }
}

/// Who decides whether the agent is forwarded to the host.
///
/// ## The rule, and where it is applied
///
/// [`ForwardPolicy::decide`] is the whole rule — the host's `ForwardAgent` and
/// the setting `ssh.forward_agent` have to **agree** — and this decider only
/// asks the person in the one cell where the rule says *ask*. Every other cell
/// is decided without a question, and the "no" cell never reaches the window
/// at all: a program that cannot be forwarded is not something a person is
/// asked about.
#[derive(Clone)]
pub struct BridgeAgentForward {
    bridge: PromptBridge,
    host_policy: ForwardPolicy,
    setting: ForwardPolicy,
}

impl std::fmt::Debug for BridgeAgentForward {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgeAgentForward")
            .field("host_policy", &self.host_policy)
            .field("setting", &self.setting)
            .finish()
    }
}

impl BridgeAgentForward {
    /// The decider for one host.
    pub fn new(bridge: PromptBridge, host_policy: ForwardPolicy, setting: ForwardPolicy) -> Self {
        Self {
            bridge,
            host_policy,
            setting,
        }
    }
}

impl emuterra_sshcore::AgentForwardDecider for BridgeAgentForward {
    fn allow(&self, host: &str) -> bool {
        match ForwardPolicy::decide(self.host_policy, self.setting) {
            ForwardPolicy::No => false,
            ForwardPolicy::Yes => true,
            ForwardPolicy::Ask => match self.bridge.ask(PromptRequest::AgentForward {
                host: host.to_string(),
            }) {
                PromptReply::AgentForward { allow } => allow,
                _ => false,
            },
        }
    }
}

/// Who decides whether the key that was used is left in the agent.
#[derive(Clone)]
struct BridgeAgentAdd(pub PromptBridge);

impl emuterra_sshcore::AgentAddDecider for BridgeAgentAdd {
    fn allow(&self, path: &str) -> bool {
        match self.0.ask(PromptRequest::AddKeysToAgent {
            path: path.to_string(),
        }) {
            PromptReply::AddKeysToAgent { allow } => allow,
            _ => false,
        }
    }
}

/// A [`emuterra_secrets::VaultUnlocker`] that asks through the window's prompt bridge.
///
/// The same shape as [`BridgeAsker`] and [`crate::prompt::BridgeDecider`], and for the same
/// reason: the question is asked **from a worker** (the store is used from the
/// connect thread, and the vault is unlocked before the first connect), and the
/// answer has to arrive before the store can be used.
///
/// ## Anything but the matching answer is a refusal
///
/// A reply of the wrong variant, or [`PromptReply::Cancelled`], is an error
/// and not an empty password: a vault that was opened with an empty master
/// password would be a vault nobody can open again.
///
/// The panel's *Remember on this computer* box is kept from the **last**
/// answer, and the store reads it after that answer opened the vault
/// ([`emuterra_secrets::VaultUnlocker::remember_requested`]).
#[derive(Clone)]
pub struct BridgeUnlocker(
    pub PromptBridge,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

impl BridgeUnlocker {
    /// An unlocker that asks through `bridge`.
    pub fn new(bridge: PromptBridge) -> Self {
        Self(bridge, Default::default())
    }
}

impl std::fmt::Debug for BridgeUnlocker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BridgeUnlocker").field(&self.0).finish()
    }
}

impl emuterra_secrets::VaultUnlocker for BridgeUnlocker {
    fn ask(
        &self,
        path: &std::path::Path,
        what: emuterra_secrets::Ask,
        last_error: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        self.ask_for(path, what, last_error, None)
    }

    fn ask_for(
        &self,
        path: &std::path::Path,
        what: emuterra_secrets::Ask,
        last_error: Option<&str>,
        reason: Option<&str>,
    ) -> Result<emuterra_secrets::UnlockAnswer, String> {
        let create = matches!(what, emuterra_secrets::Ask::Create);
        match self.0.ask(PromptRequest::VaultUnlock {
            path: path.display().to_string(),
            create,
            last_error: last_error.map(str::to_string),
            reason: reason.map(str::to_string),
        }) {
            PromptReply::VaultUnlock {
                master,
                repeat,
                remember,
            } => {
                self.1.store(remember, std::sync::atomic::Ordering::Release);
                Ok(emuterra_secrets::UnlockAnswer { master, repeat })
            }
            _ => Err(emuterra_session::tr!("connect.vault-not-unlocked")),
        }
    }

    fn remember_requested(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
}

/// Open `target` from the config at `ssh_config`, checking its host key against
/// `known_hosts` and **asking the window** when the file cannot answer.
///
/// ## The window does not open a session its own way
///
/// The window's own contribution is the **seams**.
///
/// ## One resolution, two halves
///
/// The core resolves the target **once** and hands that one resolution to both
/// the verifier and the connect. That is the whole reason the core's call
/// exists in this shape: `KnownHostsVerifier::new` reads the policy, the
/// `UserKnownHostsFile` list and `HashKnownHosts` out of a `ResolvedHost`, so
/// resolving twice would be two reads of a file a person can edit, and the
/// trust decision would depend on which read happened first.
///
/// ## The target's own overrides
///
/// A port and a user the Connect dialog collected **replace** the config's
/// values, and the target's policy replaces the product's for this connect
/// only. See [`resolve_target`].
///
/// ## `store_known_hosts` is `ssh.store_known_hosts`
///
/// `false` means "connect, remember nothing" — a **profile**, not a refusal, and
/// `host_key.rs` makes it one: the dialog then says so in words and offers no
/// "Trust and remember".
///
/// ## The error is the core's own `TargetError`
///
/// The **typed** error and not a `String`, because the window shows it in the
/// status strip and a refusal has to name the host, the reason and — for a
/// changed key — the `file:line`. `ConnectError::HostKey` carries the verifier's
/// sentence for exactly that (`host_key.rs`), and dropping it here would put
/// "connection refused" on screen for a host whose key *changed*. The `Display`
/// of the typed error is that same sentence, and the window's own boundary
/// turns it into text.
pub fn open_with_known_hosts(
    target: &ConnectTarget,
    ssh_config: &std::path::Path,
    passwords: &PasswordSetup,
    bridge: &PromptBridge,
    settings: ConnectSettings,
) -> Result<Opened, emuterra_core::TargetError> {
    open_with_known_hosts_size(
        target,
        ssh_config,
        passwords,
        bridge,
        settings,
        emuterra_core::WindowSize::default(),
    )
}

/// Open a session using the pane's live grid and pixel dimensions for `pty-req`.
pub fn open_with_known_hosts_size(
    target: &ConnectTarget,
    ssh_config: &std::path::Path,
    passwords: &PasswordSetup,
    bridge: &PromptBridge,
    settings: ConnectSettings,
    window: emuterra_core::WindowSize,
) -> Result<Opened, emuterra_core::TargetError> {
    let ConnectSettings {
        store_known_hosts,
        changed_key_policy,
        changed_key_hosts,
        kbdint,
        agent,
        max_depth,
        legacy,
        legacy_per_host,
        bookmarks,
        max_auth_attempts,
        connect_timeout,
    } = settings;
    // The question is asked **here**, on the connect worker: the panel is
    // drawn by the event loop, and a question asked from the thread that draws
    // the panels would wait for an answer only that thread can produce. The
    // store is unlocked **once per process** — a second call is answered at
    // once — and the master password is kept in memory only.
    //
    // A store that cannot be unlocked is **not** a refusal to connect: the
    // password can still be typed into the panel. So the fault is reported and
    // the connect carries on; the store answers "the vault is locked" and the
    // password is simply not remembered.
    //
    // **The vault is not unlocked up front.** An eager
    // `prepare()` would ask for the master password on every connect - key auth,
    // agent auth and a refused port included - with no reason. The store is
    // wrapped in a [`LazyVaultStore`] instead: the vault is asked for only
    // when a secret is actually read or written, and the panel says why.
    let passwords = passwords.lazy();
    let provider = Arc::new(UiTargetProvider {
        store_known_hosts,
        changed_key_policy,
        changed_key_hosts,
        passwords: passwords.clone(),
        bridge: bridge.clone(),
        kbdint,
        agent,
        legacy,
        legacy_per_host,
        bookmarks,
        max_auth_attempts,
        connect_timeout,
    });
    let resolver = emuterra_core::ConfigTargetResolver::new(ssh_config);
    // The **forwards** of the host's own configuration are **started with the
    // session**: the window says so with `ConfigForwards::Start`, and the
    // directives travel back with the session so the window can run them in
    // the *Tools* tab's tunnel panel.
    //
    // It used to be `Refuse` — the window refused a host whose config named a
    // forward, because the window started none. Now the window starts them,
    // and a host is no longer refused for a directive this build honours.
    emuterra_core::open_target_with_forwards(
        target,
        &resolver,
        provider,
        window,
        max_depth,
        emuterra_core::ConfigForwards::Start,
    )
}

/// Opens a session through the window's shared connection pool.
///
/// This blocking adapter is called on the existing connect worker, never on the UI thread.
pub fn open_with_shared_connections(
    connections: &emuterra_core::HostConnections,
    target: &ConnectTarget,
    window: emuterra_core::WindowSize,
) -> Result<Opened, SharedOpenError> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(SharedOpenError::WorkerStart)?;
    runtime
        .block_on(connections.open_terminal_target(target, window))
        .map_err(|failure| SharedOpenError::Refused(failure.reason().to_string()))
}

/// Why [`open_with_shared_connections`] gave no session.
#[derive(Debug)]
pub enum SharedOpenError {
    /// The worker runtime could not be built.
    WorkerStart(std::io::Error),
    /// The connection was refused; holds the reason sentence.
    Refused(String),
}

impl std::fmt::Display for SharedOpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WorkerStart(error) => {
                write!(f, "the shared SSH worker could not start: {error}")
            }
            Self::Refused(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for SharedOpenError {}

impl From<SharedOpenError> for String {
    fn from(error: SharedOpenError) -> Self {
        error.to_string()
    }
}

/// The **provider** the window's own connections use.
///
/// It is the **same** provider the terminal's session uses — the same trust
/// decision, the same password source and the same seams — so a **tunnel's**
/// host is trusted and asked for exactly like the session's host and the two
/// cannot disagree about a password.
///
/// It is `pub` because the **tunnels' driver** needs one: the driver opens its
/// own connections, and those connections have to be made by the window's own
/// rules and not by a second set of them.
pub fn ui_target_provider(
    passwords: &PasswordSetup,
    bridge: &PromptBridge,
    settings: &ConnectSettings,
) -> Arc<dyn emuterra_core::target::TargetProvider> {
    Arc::new(UiTargetProvider {
        store_known_hosts: settings.store_known_hosts,
        changed_key_policy: settings.changed_key_policy,
        changed_key_hosts: settings.changed_key_hosts.clone(),
        passwords: passwords.lazy(),
        bridge: bridge.clone(),
        kbdint: settings.kbdint,
        agent: settings.agent.clone(),
        legacy: settings.legacy,
        legacy_per_host: settings.legacy_per_host,
        bookmarks: settings.bookmarks.clone(),
        max_auth_attempts: settings.max_auth_attempts,
        connect_timeout: settings.connect_timeout,
    })
}

/// Whether the **legacy (weak) algorithms** are offered for one host.
///
/// ## The three inputs
///
/// * `name` — the host the connect is for.
/// * `setting` — the schema's `ssh.legacy_algorithms`.
/// * `per_host_allowed` — the schema's `ssh.allow_legacy_algorithms_per_host`.
/// * `bookmarks` — the bookmarks file, where the host's own answer lives.
///
/// ## Why the **bookmark** is where the host's answer is
///
/// A host that needs SHA-1 says so once, in the session that is saved for it,
/// and every later session for that host reads the answer back.
///
/// ## Why a file that cannot be read is **not** an error
///
/// Because a connect must not fail over a setting it did not even need: the
/// answer is "no host may ask", which is the safe direction, and the connect
/// carries on.
pub fn legacy_algorithms_for(
    name: &str,
    setting: emuterra_core::connect::LegacySetting,
    per_host_allowed: bool,
    bookmarks: Option<&std::path::Path>,
) -> bool {
    // The two settings that do not need the file are answered first: with
    // `off` there is nothing to read, and with `always` there is nothing to
    // decide.
    let per_host_flag = match setting {
        emuterra_core::connect::LegacySetting::Off => false,
        emuterra_core::connect::LegacySetting::Always => true,
        emuterra_core::connect::LegacySetting::Auto => {
            if !per_host_allowed {
                false
            } else {
                host_asks_for_legacy(name, bookmarks)
            }
        }
    };
    // The **rule** is the core's, so the window and the CLI cannot disagree
    // about what `auto` means.
    emuterra_core::connect::legacy_allowed(setting, per_host_allowed, per_host_flag)
}

/// Whether the host's own bookmark asks for the weak algorithms.
///
/// A file that cannot be read is **not** an error: the answer is "no host may
/// ask", which is the safe direction, and the connect carries on.
fn host_asks_for_legacy(name: &str, bookmarks: Option<&std::path::Path>) -> bool {
    let Some(path) = bookmarks else {
        return false;
    };
    let store = emuterra_session::bookmarks::BookmarkStore::new(path.to_path_buf());
    let Ok(all) = store.load() else {
        tracing::warn!(
            path = %path.display(),
            "the bookmarks could not be read, so no host may ask for the legacy algorithms"
        );
        return false;
    };
    all.iter()
        .find(|bookmark| bookmark.name == name)
        .map(|bookmark| bookmark.legacy_algorithms)
        .unwrap_or(false)
}

/// A [`KbdIntAsker`] that asks through the window's prompt bridge.
///
/// The same shape as [`BridgeAsker`], and for the same reason: the question is
/// asked **from the connect thread** and the answer has to arrive before the
/// authentication can finish, so the asker blocks and the window keeps drawing.
///
/// ## Anything but the matching answer is a refusal
///
/// A reply of the wrong variant, or [`PromptReply::Cancelled`], maps to
/// [`KbdIntAnswer::Cancelled`]. A refusal is the only default that cannot
/// connect.
#[derive(Clone)]
pub struct BridgeKbdInt(pub PromptBridge);

impl std::fmt::Debug for BridgeKbdInt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("BridgeKbdInt").field(&self.0).finish()
    }
}

impl KbdIntAsker for BridgeKbdInt {
    fn ask(&self, question: &KbdIntQuestion) -> KbdIntAnswer {
        match self.0.ask(PromptRequest::KeyboardInteractive {
            host: question.host.clone(),
            port: question.port,
            user: question.user.clone(),
            name: question.name.clone(),
            instruction: question.instruction.clone(),
            prompts: question.prompts.clone(),
            saved_password_offered: question.saved_password_offered,
            remember_offered: question.remember_offered,
            remember_default: question.remember_default,
            stored_where: question.stored_where.clone(),
            host_key_just_accepted: question.host_key_just_accepted,
        }) {
            PromptReply::KeyboardInteractive {
                answers,
                use_saved,
                remember,
            } => KbdIntAnswer::Given {
                answers,
                use_saved,
                remember,
            },
            _ => KbdIntAnswer::Cancelled,
        }
    }
}

/// The design's settings, read by the caller.
pub use emuterra_core::kbdint::KbdIntOptions;

/// The trust decision, the password source and the outcome handle of **one**
/// host.
///
/// A function that handed the verifier and the source out separately could
/// hand out two verifiers, and the rule would be decided by a flag nobody
/// reads.
fn hop_parts(
    resolved: &ResolvedHost,
    store_known_hosts: bool,
    changed_key: (
        emuterra_session::host_key_audit::ChangedKeyPolicy,
        &[String],
    ),
    passwords: &PasswordSetup,
    bridge: &PromptBridge,
    kbdint: KbdIntOptions,
    agent: &AgentOptions,
) -> Hop {
    let (changed_key_policy, changed_key_hosts) = changed_key;
    let verifier = Arc::new(KnownHostsVerifier::new(
        resolved,
        store_known_hosts,
        Arc::new(
            crate::prompt::UiHostKeyDecider::with_policy(bridge.clone(), changed_key_policy)
                .with_opt_in_hosts(changed_key_hosts.to_vec()),
        ),
    ));
    let key_just_accepted = {
        let verifier = Arc::clone(&verifier);
        move || verifier.accepted_new_key()
    };
    let (source, outcome) = KeyringPasswordSource::new(
        passwords.store.clone(),
        passwords.policy,
        passwords.cache.clone(),
        Arc::new(BridgeAsker(bridge.clone())),
        Arc::new(key_just_accepted),
    );
    let outcome = outcome.with_key_confirmed({
        let verifier = Arc::clone(&verifier);
        Arc::new(move || verifier.confirmed_new_key())
    });
    let source = source.with_given_for(&resolved.alias, &outcome);
    // One pending slot, one "only after the hop connected", one host-key rule and
    // one session cache — because "may this answer be remembered" is one question
    // per connect, and a responder with a copy of those rules of its own is a second
    // answer to it.
    let responder = KbdIntSource::new(
        passwords.store.clone(),
        passwords.cache.clone(),
        Arc::new(BridgeKbdInt(bridge.clone())),
        kbdint,
        emuterra_core::kbdint::KbdIntPersistence {
            policy: passwords.policy,
            outcome: Some(outcome.clone()),
        },
        &resolved.hostname,
        resolved.port,
        &resolved.user,
    )
    .with_given_for(&resolved.alias);
    let passphrases = KeyringPassphraseSource::new(
        passwords.store.clone(),
        passwords.policy,
        Arc::new(BridgePassphrase(bridge.clone())),
    );
    let agent_forward = Arc::new(BridgeAgentForward {
        bridge: bridge.clone(),
        host_policy: resolved.forward_agent,
        setting: agent.forward_setting,
    });
    let agent_add = Arc::new(BridgeAgentAdd(bridge.clone()));
    let add_keys = match resolved.add_keys_to_agent.as_deref() {
        Some(value) => emuterra_sshcore::AddKeysPolicy::parse(value),
        None => emuterra_sshcore::AddKeysPolicy::No,
    };
    Hop {
        host_key: verifier,
        passwords: Box::new(source),
        kbdint: Some(Box::new(responder)),
        passphrases: Some(Box::new(passphrases)),
        agent_forward: Some(agent_forward),
        agent_add: Some(agent_add),
        add_keys,
        outcome: Some(outcome),
    }
}

/// The provider of the parts of one host — the **window's** own.
///
/// Every hop gets its own trust decision and its own password, made
/// together, and the **target's** policy belongs to the connect: the policy is
/// applied to the setup the provider hands to every hop, so a chain of three
/// hops asks for the password the same way the single host does.
struct UiTargetProvider {
    store_known_hosts: bool,
    /// `ssh.host_key_changed` — what to do when a host's key **changed**.
    changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    changed_key_hosts: Vec<String>,
    passwords: PasswordSetup,
    bridge: PromptBridge,
    kbdint: KbdIntOptions,
    agent: AgentOptions,
    /// The design / the design: the schema's `ssh.legacy_algorithms`.
    legacy: emuterra_core::connect::LegacySetting,
    /// The design / the design: whether a host may ask for the weak algorithms
    /// on its own.
    legacy_per_host: bool,
    /// The bookmarks file, where the host's own answer lives.
    bookmarks: Option<std::path::PathBuf>,
    /// `ssh.max_auth_attempts`.
    max_auth_attempts: u8,
    /// `ssh.connect_timeout_ms`.
    connect_timeout: std::time::Duration,
}

impl TargetProvider for UiTargetProvider {
    fn hop(&self, target: &ConnectTarget, resolved: &ResolvedHost) -> Hop {
        // The target's own policy, applied to the setup — the same one the
        // single-host path used to apply by hand.
        let passwords = self.passwords.with_policy(target.policy);
        hop_parts(
            resolved,
            self.store_known_hosts,
            (self.changed_key_policy, &self.changed_key_hosts),
            &passwords,
            &self.bridge,
            self.kbdint,
            &self.agent,
        )
    }

    /// The design's "a Legacy toggle", read back from the host's own
    /// bookmark: the weak algorithms are the **host's** fact, and the
    /// design's Connect dialog writes it there when the session is saved.
    fn legacy_algorithms(&self, target: &ConnectTarget, _resolved: &ResolvedHost) -> bool {
        legacy_algorithms_for(
            &target.name,
            self.legacy,
            self.legacy_per_host,
            self.bookmarks.as_deref(),
        )
    }

    /// **The window's rule** about an identity file that is not there.
    ///
    /// A bookmark's key path comes from the host's SSH config (or a default the
    /// resolution carries), and OpenSSH treats a config `IdentityFile` that does
    /// not exist as a warning: the connection continues and the password or
    /// keyboard-interactive method may still work.
    ///
    /// The CLI's `-i PATH` is the other half of OpenSSH's rule and keeps the
    /// strict default: its provider does not override this method.
    fn missing_identity_is_fatal(&self) -> bool {
        false
    }

    fn max_auth_attempts(&self) -> u8 {
        self.max_auth_attempts
    }

    fn connect_timeout(&self) -> std::time::Duration {
        self.connect_timeout
    }
}

/// The resolution of `target` against the config at `ssh_config`.
///
/// ## Why the overrides are applied **there**
///
/// Because the core's resolution is the **one** place a connect's target
/// becomes a resolution: the verifier is built from the result and the connect
/// uses the result, so a port the person gave is the port the host key is
/// checked against and the port the session is opened on. The overrides go
/// through the resolver's **command-line layer**, so they **win** over the
/// config's values — OpenSSH's "the first obtained value for each parameter is
/// used" — and the resolution that comes out already carries them.
///
/// ## What is **not** overridden
///
/// The known-hosts files and the identity files are the config's, and a
/// connect form has no host-key field. A **bookmark** may carry its own
/// `StrictHostKeyChecking`: the bookmark's target puts it on the same
/// command-line layer, so it wins here like the bookmark's host name does, and
/// a `no` shows the sidebar's ⚑ badge.
pub fn resolve_target(
    target: &ConnectTarget,
    ssh_config: &std::path::Path,
) -> emuterra_sshconf::resolve::ResolvedHost {
    emuterra_core::resolve_target(target, ssh_config)
}

/// The resolution of the target **and the config's own pieces**.
///
/// The chain builder needs the resolver, and the resolver needs the parsed
/// config — so the file is read **once** and the pieces are handed over
/// together. Two reads of a file a person can edit are two answers, and the
/// chain could disagree with the resolution it was built from.
pub fn resolve_target_with_config(
    target: &ConnectTarget,
    ssh_config: &std::path::Path,
) -> (ResolvedHost, ParsedConfig, ResolveOpts) {
    emuterra_core::resolve_target_with_config(target, ssh_config)
}

/// What a failed connect names: the **real** `user@host:port`, and the
/// bookmark's name apart when it differs.
///
/// A bookmark's target carries the bookmark's *name* in `name` and the real
/// host in its `Hostname` directive, so printing `name` told a person the dead
/// tab was dialling `user@<bookmark name>:2294`. The returned pair is the
/// address and the name to put beside it (`None` when they are the same).
/// An alias of the SSH config stays the alias: the config is not read here.
pub fn failure_target(target: Option<&ConnectTarget>, name: &str) -> (String, Option<String>) {
    let Some(target) = target else {
        return (name.to_string(), None);
    };
    let host = target
        .command_line
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("hostname"))
        .map_or(target.name.as_str(), |(_, value)| value.as_str());
    let user = target
        .user
        .as_deref()
        .map(|u| format!("{u}@"))
        .unwrap_or_default();
    let port = target.port.map(|p| format!(":{p}")).unwrap_or_default();
    let named = (host != target.name).then(|| target.name.clone());
    (format!("{user}{host}{port}"), named)
}
